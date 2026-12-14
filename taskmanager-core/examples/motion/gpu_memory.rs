//! The normal simulated GPU has unified memory. For the split allocation
//! capture, give it independent dedicated and shared workloads and limits.
use std::sync::Arc;
use taskmanager_core::{
    platform::demo::{demo_platform, DEFAULT_DEMO_SEED},
    telemetry::EngineClass,
    AppState, Reading, SampleProducer,
};

pub(super) fn start<'a>(state: &'a AppState, scene: &str) -> impl FnMut() + 'a {
    let mut source = (scene == "gpu-memory").then(|| {
        let (provider, services) = demo_platform(DEFAULT_DEMO_SEED);
        state.set_services(Arc::new(services));
        let mut producer = SampleProducer::new(Box::new(provider));
        let mut machine = producer.machine_info();
        let gpu = &mut Arc::make_mut(&mut machine).gpus[0];
        gpu.name = "Simulated discrete adapter".into();
        gpu.cores = Reading::Unsupported;
        state.start_native(machine);
        producer
    });
    let split = source.is_some();
    if !split {
        state.start_demo();
    }
    let mut tick = move || {
        let Some(producer) = &mut source else {
            state.tick_demo();
            return;
        };
        let Some(mut sample) = producer.tick(agg_gui::clock::now()) else {
            return;
        };
        let snapshot = Arc::make_mut(&mut sample);
        let t = snapshot.generation as f64;
        let gpu = &mut snapshot.gpus[0];
        if let Some(engines) = gpu.engines.take() {
            for (class, value) in [
                (EngineClass::Graphics, engines.renderer_pct),
                (EngineClass::Compute, engines.tiler_pct),
            ] {
                if let Reading::Value(value) = value {
                    gpu.queues.insert(class, value);
                }
            }
            gpu.util_pct = gpu.queues.values().copied().reduce(f32::max).into();
        }
        let bytes = |gib: f64| Reading::Value((gib * (1u64 << 30) as f64).round() as u64);
        gpu.memory_total = Reading::Value(8 << 30);
        gpu.memory_used = bytes(4. + 1.4 * (t * 0.38).cos() + 0.7 * (t * 1.19).sin());
        gpu.shared_limit = Some(16 << 30);
        gpu.shared_used = Some(bytes(1.6 + 2.4 * (t * 0.52).cos().powi(4)));
        state.ingest(sample);
    };
    if split {
        tick();
    }
    tick
}
