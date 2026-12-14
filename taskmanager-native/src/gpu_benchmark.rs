//! GPU throughput measured from queue submission through readback, excluding
//! setup, command encoding and verification. The UI never waits for the GPU.
use std::{
    sync::{mpsc, Arc},
    time::{Duration, Instant},
};
use taskmanager_core::platform::benchmark::{BenchmarkJob, Progress, STEPS};
use wgpu::{BufferUsages as Usage, DeviceType};

const LANES: u32 = 262_144;
const ROUNDS: u32 = 256;
const TIMEOUT: Duration = Duration::from_secs(5);
const SHADER: &str = r#"
@group(0) @binding(0) var<storage,read_write> values: array<u32>;
override rounds: u32;
@compute @workgroup_size(128)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    var x = values[id.x] + id.x + 1u;
    for (var i = 0u; i < rounds; i++) {
        x = (x ^ (x >> 16u)) * 0x7feb352du + 0x9e3779b9u;
    }
    values[id.x] = x;
}
"#;

pub fn start() -> Result<BenchmarkJob, String> {
    let (tx, rx) = mpsc::channel();
    let queue = agg_gui::ui_thread::current_queue();
    std::thread::Builder::new()
        .name("taskmanager-gpu".into())
        .spawn(move || {
            let result = measure(|sample| {
                let keep = tx.send(Ok(sample)).is_ok();
                queue.signal_async_state_change();
                keep
            });
            if let Err(e) = result {
                let _ = tx.send(Err(e));
                queue.signal_async_state_change();
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(rx)
}

fn hardware(kind: DeviceType) -> bool {
    matches!(kind, DeviceType::DiscreteGpu | DeviceType::IntegratedGpu)
}

fn reference(mut x: u32, lane: u32, passes: u32) -> u32 {
    for _ in 0..passes {
        x = x.wrapping_add(lane + 1);
        for _ in 0..ROUNDS {
            x = (x ^ (x >> 16))
                .wrapping_mul(0x7feb352d)
                .wrapping_add(0x9e3779b9);
        }
    }
    x
}

struct Compute {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::ComputePipeline,
    group: wgpu::BindGroup,
    values: wgpu::Buffer,
    staging: wgpu::Buffer,
    errors: mpsc::Receiver<String>,
    expected: [u32; 2],
    name: String,
}
impl Compute {
    fn new() -> Result<Self, String> {
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::PRIMARY))
            .into_iter()
            .filter(|a| {
                hardware(a.get_info().device_type)
                    && a.get_downlevel_capabilities()
                        .flags
                        .contains(wgpu::DownlevelFlags::COMPUTE_SHADERS)
            })
            .max_by_key(|a| a.get_info().device_type == DeviceType::DiscreteGpu)
            .ok_or("No hardware compute GPU available")?;
        let info = adapter.get_info();
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
                .map_err(|e| format!("GPU unavailable · {e}"))?;
        let (send, errors) = mpsc::channel();
        let lost = send.clone();
        device.set_device_lost_callback(move |_, msg| {
            let _ = lost.send(format!("GPU lost · {msg}"));
        });
        device.on_uncaptured_error(Arc::new(move |e: wgpu::Error| {
            let _ = send.send(e.to_string());
        }));
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Integer mix"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("TaskManager GPU benchmark"),
            layout: None,
            module: &module,
            entry_point: Some("main"),
            compilation_options: wgpu::PipelineCompilationOptions {
                constants: &[("rounds", ROUNDS.into())],
                ..Default::default()
            },
            cache: None,
        });
        if let Ok(err) = errors.try_recv() {
            return Err(err);
        }
        let values = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(LANES) * 4,
            usage: Usage::STORAGE | Usage::COPY_SRC,
            mapped_at_creation: false,
        });
        let staging = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 8,
            usage: Usage::COPY_DST | Usage::MAP_READ,
            mapped_at_creation: false,
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: values.as_entire_binding(),
            }],
        });
        Ok(Self {
            device,
            queue,
            pipeline,
            group,
            values,
            staging,
            errors,
            expected: [0; 2],
            name: format!("{} · {:?}", info.name, info.backend),
        })
    }

    fn batch(&mut self, passes: u32) -> Result<Duration, String> {
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.group, &[]);
            for _ in 0..passes {
                pass.dispatch_workgroups(LANES / 128, 1, 1);
            }
        }
        for (i, lane) in [0, LANES - 1].into_iter().enumerate() {
            encoder.copy_buffer_to_buffer(
                &self.values,
                u64::from(lane) * 4,
                &self.staging,
                i as u64 * 4,
                4,
            );
        }
        let commands = encoder.finish();
        if let Ok(e) = self.errors.try_recv() {
            return Err(e);
        }
        let (tx, rx) = mpsc::channel();
        let start = Instant::now();
        let index = self.queue.submit([commands]);
        let slice = self.staging.slice(..);
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
        self.device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(index),
                timeout: Some(TIMEOUT),
            })
            .map_err(|e| format!("GPU wait failed · {e}"))?;
        rx.recv_timeout(TIMEOUT)
            .map_err(|_| "GPU readback timed out")?
            .map_err(|e| e.to_string())?;
        let elapsed = start.elapsed();
        if let Ok(e) = self.errors.try_recv() {
            return Err(e);
        }
        let bytes = slice.get_mapped_range();
        for (i, lane) in [0, LANES - 1].into_iter().enumerate() {
            self.expected[i] = reference(self.expected[i], lane, passes);
            if bytes[i * 4..i * 4 + 4] != self.expected[i].to_le_bytes() {
                return Err("GPU result failed verification".into());
            }
        }
        drop(bytes);
        self.staging.unmap();
        Ok(elapsed)
    }
}

fn measure(mut report: impl FnMut(Progress) -> bool) -> Result<(), String> {
    let mut gpu = Compute::new()?;
    gpu.batch(1)?;
    let calibration = gpu.batch(1)?;
    let passes = (0.012 / calibration.as_secs_f64()).round().clamp(1., 32.) as u32;
    let work = f64::from(LANES) * f64::from(ROUNDS) * f64::from(passes) / 1e9;
    let mut total = Duration::ZERO;
    let mut peak = 0_f64;
    for completed in 1..=STEPS {
        let elapsed = gpu.batch(passes)?;
        total += elapsed;
        peak = peak.max(work / elapsed.as_secs_f64());
        if !report(Progress {
            adapter: Some(gpu.name.clone()),
            completed,
            workers: 0,
            first: work * completed as f64 / total.as_secs_f64(),
            second: Some(peak),
        }) {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refuses_software_and_unknown_adapters() {
        for kind in [DeviceType::Other, DeviceType::Cpu, DeviceType::VirtualGpu] {
            assert!(!hardware(kind));
        }
        assert!(hardware(DeviceType::DiscreteGpu) && hardware(DeviceType::IntegratedGpu));
    }
    #[test]
    fn reference_tracks_every_dispatch() {
        for lane in [0, LANES - 1] {
            assert_ne!(reference(0, lane, 1), 0);
            assert_eq!(
                reference(0, lane, 5),
                reference(reference(0, lane, 2), lane, 3)
            );
        }
    }
}
