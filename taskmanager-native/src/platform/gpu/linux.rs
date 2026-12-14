//! DRM drivers exposing gpu_busy_percent, including amdgpu. Do not infer
//! utilization from a clock or an allocation, or count each connector as a GPU.
use std::path::{Path, PathBuf};
use taskmanager_core::{
    platform::parse::sysfs::{card_index, gpu_busy},
    telemetry::{GpuInfo, GpuSample},
    Reading,
};

#[derive(Default)]
pub struct Sampler(Vec<(String, PathBuf)>);

fn text(dir: &Path, file: &str) -> Option<String> {
    let s = std::fs::read_to_string(dir.join(file)).ok()?;
    let value = s.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

impl Sampler {
    #[cfg(target_os = "linux")]
    pub fn discover(&mut self) -> Vec<GpuInfo> {
        self.discover_at(Path::new("/sys/class/drm"))
    }

    fn discover_at(&mut self, root: &Path) -> Vec<GpuInfo> {
        self.0.clear();
        let Ok(entries) = root.read_dir() else {
            return vec![];
        };
        let mut cards: Vec<_> = entries
            .flatten()
            .filter_map(|e| Some((card_index(e.file_name().to_str()?)?, e.path())))
            .collect();
        cards.sort_by_key(|c| c.0);
        let mut info = vec![];
        for (index, card) in cards {
            let Ok(device) = card.join("device").canonicalize() else {
                continue;
            };
            if !device.join("gpu_busy_percent").is_file()
                || self.0.iter().any(|(_, d)| d == &device)
            {
                continue;
            }
            let slot = device
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("device");
            let id = format!(
                "drm-{}",
                device
                    .strip_prefix("/sys/devices/")
                    .unwrap_or(&device)
                    .to_string_lossy()
            );
            let name = text(&device, "product_name")
                .or_else(|| {
                    device
                        .join("driver")
                        .read_link()
                        .ok()?
                        .file_name()?
                        .to_str()
                        .map(|d| format!("{d} · {slot}"))
                })
                .unwrap_or_else(|| format!("DRM card{index}"));
            info.push(GpuInfo {
                id: id.clone(),
                name,
                cores: Reading::Unsupported,
            });
            self.0.push((id, device));
        }
        info
    }

    pub fn sample(&self) -> Vec<GpuSample> {
        self.0
            .iter()
            .map(|(id, device)| {
                let bytes = |file| match std::fs::read_to_string(device.join(file)) {
                    Ok(s) => s.trim().parse::<u64>().ok().into(),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => Reading::Unsupported,
                    Err(_) => Reading::Unavailable,
                };
                let total = bytes("mem_info_vram_total");
                let used = bytes("mem_info_vram_used");
                GpuSample {
                    queues: Default::default(),
                    shared_used: None,
                    shared_limit: None,
                    id: id.clone(),
                    engines: None,
                    util_pct: text(device, "gpu_busy_percent")
                        .and_then(|s| gpu_busy(&s))
                        .into(),
                    memory_total: if total == Reading::Value(0) {
                        Reading::Unsupported
                    } else {
                        total
                    },
                    memory_used: match (used, total) {
                        (_, Reading::Value(0)) => Reading::Unsupported,
                        (Reading::Value(u), Reading::Value(t)) if u > t => Reading::Unavailable,
                        _ => used,
                    },
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn drm_refresh_keeps_identity_and_missing_samples_are_gaps() {
        let root = tempfile::tempdir().expect("fixture");
        let dir = root.path().join("card2/device");
        fs::create_dir_all(&dir).unwrap();
        let write = |file: &str, value: &str| fs::write(dir.join(file), value).unwrap();
        write("product_name", "Example GPU\n");
        write("gpu_busy_percent", "0\n");
        write("mem_info_vram_total", "8192");
        write("mem_info_vram_used", "1024");
        let mut g = Sampler::default();
        let info = g.discover_at(root.path());
        assert_eq!(info.len(), 1);
        assert_eq!(info[0].name, "Example GPU");
        let s = &g.sample()[0];
        assert_eq!(s.id, info[0].id);
        assert_eq!(s.util_pct, Reading::Value(0.));
        assert_eq!(s.memory_used, Reading::Value(1024));
        assert_eq!(s.memory_total, Reading::Value(8192));
        write("mem_info_vram_used", "9000");
        write("gpu_busy_percent", "102");
        assert_eq!(g.sample()[0].util_pct, Reading::Unavailable);
        assert_eq!(g.sample()[0].memory_used, Reading::Unavailable);
        write("gpu_busy_percent", "27");
        assert_eq!(g.sample()[0].util_pct, Reading::Value(27.));
        drop(root);
        assert_eq!(g.sample()[0].util_pct, Reading::Unavailable);
        assert!(g.discover_at(&dir).is_empty());
        assert!(g.sample().is_empty());
    }
}
