//! Summary transfer, accelerator and pressure cards. At narrow widths
//! both transfer directions still fit, one per line.
use super::*;

struct Tile {
    id: SeriesId,
    name: String,
    value: String,
    detail: String,
    color: Channel,
    level: Reading<f32>,
    scale: String,
}

impl Tile {
    fn view(
        self,
        state: &AppState,
        fonts: &Fonts,
        key: &str,
        data: &TelemetryState,
        previous: Reading<f32>,
        compact: bool,
    ) -> View {
        let v = current_visuals();
        let color = ink(self.color);
        let stacked = compact && matches!(key, "disk" | "network");
        let title = row()
            .with_gap(3.)
            .add_flex(
                Box::new(
                    label(fonts, &self.name, if stacked { 12. } else { 14. })
                        .with_strong(true)
                        .with_tooltip(self.name)
                        .with_ellipsis_if_clipped(true),
                ),
                1.,
            )
            .add(Box::new(
                readout(
                    fonts,
                    state.settings(),
                    self.value,
                    if stacked { 11.5 } else { 13. },
                )
                .with_color(color)
                .with_name(format!("summary-{key}-value")),
            ));
        let sub = |text: &str| {
            label(fonts, text, if stacked { 11. } else { 11.5 })
                .with_h_anchor(HAnchor::STRETCH)
                .with_ellipsis_if_clipped(true)
                .with_tooltip(self.detail.clone())
        };
        let mut bar = Display::meter(self.color, self.level, false)
            .with_sample_transition(previous, state.settings().motion, data.sampled_at)
            .with_tooltip(self.scale);
        if key == "pressure" {
            bar = bar.ramp();
        }
        let mut body = column()
            .with_gap(if stacked { 1. } else { 5. })
            .add(Box::new(title));
        if let Some((first, second)) = self.detail.split_once("  ·  ").filter(|_| stacked) {
            body = body.add(Box::new(sub(first))).add(Box::new(
                sub(second).with_name(format!("summary-{key}-secondary")),
            ));
        } else {
            body = body.add(Box::new(sub(&self.detail)));
        }
        let body = body.add(Box::new(bar.with_resource_colors(state.settings().colored)));
        let tile = Container::new()
            .with_h_anchor(HAnchor::STRETCH)
            .with_v_anchor(VAnchor::STRETCH)
            .with_background(v.window_fill.lerp(color, 0.045))
            .with_border(color.with_alpha(0.42), 1.)
            .with_corner_radius(9.)
            .with_padding(if stacked { 8. } else { 10. })
            .add(Box::new(body));
        link(state, self.id, Box::new(tile), &format!("summary-{key}"))
    }
}

pub(in crate::ui::pages) fn transfer_devices<'a>(
    data: &TelemetryState,
    all: &'a [Device],
) -> (Option<&'a Device>, Option<&'a Device>) {
    let network = all.iter().find(|d| matches!(d.id, SeriesId::NetRx(_)));
    let disk = data
        .machine()
        .system_disk()
        .and_then(|d| {
            all.iter()
                .find(|a| a.id == SeriesId::DiskRead(d.id.clone()))
        })
        .or_else(|| all.iter().find(|d| matches!(d.id, SeriesId::DiskRead(_))));
    (network, disk)
}

pub(super) fn build(
    state: &AppState,
    fonts: &Fonts,
    data: &TelemetryState,
    s: &Snapshot,
    all: &[Device],
    compact: bool,
) -> View {
    let mut tiles = row().with_v_anchor(VAnchor::STRETCH);
    let (network, disk) = transfer_devices(data, all);
    let npu = all
        .iter()
        .find(|d| matches!(d.id, SeriesId::NpuActive(_)) && !d.traces.is_empty());
    for (key, device) in [("network", network), ("disk", disk), ("npu", npu)] {
        let Some(d) = device else { continue };
        let (name, detail) = if key == "npu" {
            (d.name.clone(), d.subtitle.clone())
        } else {
            let name = if key == "network" {
                fonts.tr("Network").into()
            } else {
                d.name.clone()
            };
            let detail = d
                .stats
                .iter()
                .take(2)
                .map(|(label, value)| {
                    format!(
                        "{} {}",
                        match *label {
                            "Receive" => fonts.tr("In"),
                            "Send" => fonts.tr("Out"),
                            "Read" =>
                                if fonts.language == crate::language::Language::Spanish {
                                    "L"
                                } else {
                                    "R"
                                },
                            "Write" =>
                                if fonts.language == crate::language::Language::Spanish {
                                    "E"
                                } else {
                                    "W"
                                },
                            _ => label,
                        },
                        value.replace("/sec", "/s")
                    )
                })
                .collect::<Vec<_>>()
                .join("  ·  ");
            (name, detail)
        };
        let mut t = Tile {
            id: d.id.clone(),
            name,
            value: fonts.tr(&d.value).into(),
            detail,
            color: d.channel,
            level: d.level,
            scale: d.meter_scale(fonts),
        };
        let previous = if let Some([rx, tx]) = d.link {
            use crate::format::format_link_speed;
            let busy = |a: Reading<f32>, b: Reading<f32>| a.and_then(|a| b.map(|b| a.max(b)));
            t.level = busy(rx.level, tx.level);
            let usage = devices::link_percent(t.level);
            let speed = format_link_speed(rx.speed);
            t.value = if !compact && rx.speed == tx.speed && t.level.is_value() {
                format!("{speed} · {usage}")
            } else {
                fonts.tr(&usage).to_string()
            };
            t.scale = format!(
                "{} · {} {speed} · {} {}",
                d.name,
                fonts.tr("Receive"),
                fonts.tr("Send"),
                format_link_speed(tx.speed)
            );
            busy(rx.previous, tx.previous)
        } else {
            d.previous_level(data)
        };
        tiles = tiles.add_flex(t.view(state, fonts, key, data, previous, compact), 1.);
    }
    let last = pressure::tile(state, fonts, data, s).unwrap_or_else(|| {
        let m = &s.memory;
        let (key, tile) = if m.pressure_level.is_value() || m.pressure_pct.is_value() {
            (
                "pressure",
                Tile {
                    id: SeriesId::MemoryUsed,
                    name: fonts.tr("RAM pressure").into(),
                    value: fonts.tr(&devices::pressure(m)).into(),
                    detail: format!("{}  {}", fonts.tr("Pressure load"), percent(m.pressure_pct)),
                    color: m
                        .pressure_level
                        .into_value()
                        .map_or(Channel::Cpu, |level| pressure::status(level).1),
                    level: m.pressure_pct,
                    scale: "0–100%".into(),
                },
            )
        } else {
            (
                "ram",
                Tile {
                    id: SeriesId::MemoryUsed,
                    name: fonts.tr("Memory").into(),
                    value: percent(memory_pct(m)),
                    detail: format!(
                        "{}  {}",
                        fonts.tr("Available"),
                        display(m.available, format_bytes)
                    ),
                    color: Channel::Memory,
                    level: memory_pct(m),
                    scale: "0–100%".into(),
                },
            )
        };
        let previous = if key == "pressure" {
            data.history()
                .get(&SeriesId::MemoryPressure)
                .and_then(|h| h.iter().rev().nth(1))
                .unwrap_or_default()
        } else {
            all.iter()
                .find(|d| d.id == SeriesId::MemoryUsed)
                .map(|d| d.previous_level(data))
                .unwrap_or_default()
        };
        tile.view(state, fonts, key, data, previous, compact)
    });
    tiles = tiles.add_flex(last, 1.);
    Box::new(
        SizedBox::new()
            .with_height(83.)
            .with_h_anchor(HAnchor::STRETCH)
            .with_child(Box::new(tiles)),
    )
}
