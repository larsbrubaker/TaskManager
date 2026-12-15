//! A small segmented meter shared by the system tray, Dock and taskbar.
//! Rendering only depends on rounded live measurements and the chosen channels.
use crate::{
    language::Language,
    settings::MeterIcon,
    theme::{Channel, ChannelPalette},
    Reading, Snapshot, APP_TITLE,
};
use agg_gui::{framebuffer::unpremultiply_rgba_inplace, Color, Framebuffer, GfxCtx};

/// Native menus and both previews share the same language and action order.
pub fn menu_labels(language: Language) -> [&'static str; 4] {
    [
        "Show TaskManager",
        "Summary",
        "Settings…",
        "Quit TaskManager",
    ]
    .map(|s| language.text(s))
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Readings {
    pub cpu: Option<u8>,
    pub memory: Option<u8>,
    pub gpu: Option<u8>,
}
impl MeterIcon {
    fn channels(self) -> &'static [Channel] {
        use Channel::{Cpu, Gpu, Memory};
        match self {
            Self::Off => &[],
            Self::Cpu => &[Cpu],
            Self::Memory => &[Memory],
            Self::Both => &[Cpu, Memory],
            Self::Gpu => &[Gpu],
            Self::CpuGpu => &[Cpu, Gpu],
            Self::GpuMemory => &[Gpu, Memory],
            Self::All => &[Cpu, Gpu, Memory],
        }
    }
}

impl Readings {
    pub(crate) fn from_sample(s: &Snapshot) -> Self {
        let percent = |v: Reading<f32>| {
            v.into_value()
                .filter(|v| (0.0..=100.).contains(v))
                .map(|n| n.round() as u8)
        };
        let cpu = percent(s.cpu.total_pct);
        let gpu = s.gpus.iter().filter_map(|g| percent(g.util_pct)).max();
        let memory = match (s.memory.used, s.memory.total) {
            (Reading::Value(n), Reading::Value(total)) if total > 0 && n <= total => {
                Some((100. * n as f64 / total as f64).round() as u8)
            }
            _ => None,
        };
        Self { cpu, gpu, memory }
    }

    /// Unselected readings cannot trigger a native image upload or preview redraw.
    pub fn selected(self, mode: MeterIcon) -> Self {
        let channels = mode.channels();
        Self {
            cpu: self.cpu.filter(|_| channels.contains(&Channel::Cpu)),
            gpu: self.gpu.filter(|_| channels.contains(&Channel::Gpu)),
            memory: self.memory.filter(|_| channels.contains(&Channel::Memory)),
        }
    }
    pub fn tooltip(self, mode: MeterIcon, language: Language) -> String {
        let value = |v: Option<u8>| v.map_or_else(|| "—".to_owned(), |n| format!("{n}%"));
        let mut text = APP_TITLE.to_owned();
        for channel in mode.channels() {
            let (name, reading) = match channel {
                Channel::Cpu => ("CPU", self.cpu),
                Channel::Gpu => ("GPU", self.gpu),
                Channel::Memory => (language.text("Memory"), self.memory),
                _ => continue,
            };
            text.push_str(&format!(" · {name} {}", value(reading)));
        }
        text
    }

    /// Straight-alpha RGBA, top row first. A dash means no sample. An empty
    /// track is a measured zero. Green is CPU, blue is GPU and magenta is memory.
    pub fn pixels(self, mode: MeterIcon, size: u32) -> Vec<u8> {
        render(layout(mode), size, self.levels())
    }

    pub(in crate::ui) fn levels(self) -> [Option<f32>; 3] {
        [self.cpu, self.gpu, self.memory].map(|level| level.map(f32::from))
    }
}

/// Left edge and width for CPU, GPU and memory in the 44-unit icon.
/// Absent channels collapse beside their neighbours so the tracks stay
/// ordered and never cross as a second or third channel slides into view.
pub(in crate::ui) type Layout = [(f64, f64); 3];
const ORDER: [Channel; 3] = [Channel::Cpu, Channel::Gpu, Channel::Memory];

pub(in crate::ui) fn layout(mode: MeterIcon) -> Layout {
    let channels = mode.channels();
    let (left, width, pitch) = match channels.len() {
        1 => (7., 30., 0.),
        2 => (6., 14., 18.),
        _ => (5., 10., 12.),
    };
    let mut index = 0;
    ORDER.map(|channel| {
        if channels.contains(&channel) {
            let x = left + index as f64 * pitch;
            index += 1;
            (x, width)
        } else {
            let x = if index == 0 {
                5.
            } else if index == channels.len() {
                39.
            } else {
                22.
            };
            (x, 0.)
        }
    })
}

pub(in crate::ui) fn render(tracks: Layout, size: u32, levels: [Option<f32>; 3]) -> Vec<u8> {
    let mut fb = Framebuffer::new(size, size);
    let mut ctx = GfxCtx::new(&mut fb);
    let scale = f64::from(size) / 44.;
    let mut cell = |x: f64, y: f64, w: f64, h: f64, r: f64, color: Color| {
        ctx.begin_path();
        ctx.rounded_rect(x * scale, y * scale, w * scale, h * scale, r * scale);
        ctx.set_fill_color(color);
        ctx.fill();
    };
    if tracks.iter().any(|&(_, width)| width > 0.) {
        cell(1., 1., 42., 42., 9., Color::rgb(0.075, 0.085, 0.12));
        let palette = ChannelPalette::dark();
        for ((x, w), (v, channel)) in tracks.into_iter().zip(levels.into_iter().zip(ORDER)) {
            if w <= 0. {
                continue;
            }
            let radius = (w * 0.5).min(1.);
            let color = palette.color(channel);
            if let Some(v) = v {
                // Keep the channel identifiable at idle. Every empty track
                // stays dim, including when three tracks share a 16 px icon.
                let idle = Color::rgb(0.14, 0.15, 0.19).lerp(color, 0.26);
                for i in 0..7 {
                    // Fade the boundary cell in proportion to its coverage.
                    let fill = (v * 0.07 - i as f32).clamp(0., 1.);
                    cell(x, 5. + 5. * i as f64, w, 4., radius, idle.lerp(color, fill));
                }
            } else {
                cell(x, 20., w, 4., radius, Color::rgb(0.8, 0.8, 0.82));
            }
        }
    }
    let mut pixels = fb.pixels_flipped();
    unpremultiply_rgba_inplace(&mut pixels);
    pixels
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn idle_meters_keep_channel_identity_without_lighting_any_segment() {
        let idle = Readings {
            cpu: Some(0),
            gpu: Some(0),
            memory: Some(0),
        };
        for size in [16, 24, 32, 56, 64, 128] {
            let mut icons = std::collections::HashSet::new();
            for mode in [
                MeterIcon::Cpu,
                MeterIcon::Gpu,
                MeterIcon::Memory,
                MeterIcon::Both,
                MeterIcon::CpuGpu,
                MeterIcon::GpuMemory,
                MeterIcon::All,
            ] {
                let pixels = idle.pixels(mode, size);
                assert!(pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .filter(|p| p[3] == 255)
                    .all(|p| p[..3].iter().all(|&c| c < 110)));
                assert!(
                    icons.insert(pixels),
                    "{mode:?} indistinguishable at {size}px"
                );
            }
        }
    }

    #[test]
    fn only_visible_channels_change_the_pixels_and_native_cache_key() {
        let first = Readings {
            cpu: Some(43),
            gpu: Some(0),
            memory: Some(87),
        };
        let busy = Readings {
            gpu: Some(100),
            ..first
        };
        for (mode, has_gpu) in [
            (MeterIcon::Off, false),
            (MeterIcon::Cpu, false),
            (MeterIcon::Memory, false),
            (MeterIcon::Both, false),
            (MeterIcon::Gpu, true),
            (MeterIcon::CpuGpu, true),
            (MeterIcon::GpuMemory, true),
            (MeterIcon::All, true),
        ] {
            assert_eq!(first.selected(mode) != busy.selected(mode), has_gpu);
            for size in [16, 44, 56, 128] {
                assert_eq!(first.pixels(mode, size) != busy.pixels(mode, size), has_gpu);
            }
        }
        assert_eq!(
            busy.tooltip(MeterIcon::All, Language::Spanish),
            "TaskManager · CPU 43% · GPU 100% · Memoria 87%"
        );
    }

    #[test]
    fn localized_menu_and_missing_measurements() {
        assert_eq!(
            menu_labels(Language::Spanish),
            [
                "Mostrar TaskManager",
                "Resumen",
                "Ajustes…",
                "Salir de TaskManager"
            ]
        );
        assert_eq!(
            Readings {
                cpu: Some(0),
                gpu: None,
                memory: None
            }
            .tooltip(MeterIcon::Both, Language::Spanish),
            "TaskManager · CPU 0% · Memoria —"
        );
    }
    #[test]
    fn partial_segments_distinguish_low_load_and_near_saturation() {
        for size in [16, 32, 44, 56, 128] {
            let icon = |n| {
                Readings {
                    cpu: Some(n),
                    gpu: None,
                    memory: None,
                }
                .pixels(MeterIcon::Cpu, size)
            };
            for (a, b) in [(0, 1), (1, 14), (86, 99), (99, 100)] {
                assert!(
                    icon(a) != icon(b),
                    "cannot distinguish {a} and {b} at {size}px"
                );
            }
        }
    }
    #[test]
    fn absent_empty_and_full_are_visually_distinct() {
        let blank = Readings::default();
        let empty = Readings {
            cpu: Some(0),
            gpu: None,
            memory: None,
        };
        let full = Readings {
            cpu: Some(100),
            gpu: None,
            memory: Some(50),
        };
        assert_eq!(
            blank.tooltip(MeterIcon::Cpu, Language::English),
            "TaskManager · CPU —"
        );
        assert_eq!(
            full.tooltip(MeterIcon::Both, Language::English),
            "TaskManager · CPU 100% · Memory 50%"
        );
        for size in [16, 44, 128] {
            let icon = |r: Readings| r.pixels(MeterIcon::Cpu, size);
            assert_ne!(icon(blank), icon(empty));
            assert_ne!(icon(full), icon(empty));
            assert_eq!(icon(full).len(), (size * size * 4) as usize);
            assert_eq!(icon(full)[3], 0);
            assert_ne!(icon(full), full.pixels(MeterIcon::Memory, size));
        }
    }
}
