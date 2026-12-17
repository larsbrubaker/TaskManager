//! Read the actual history column under the pointer, even if a trace was
//! clipped at its ceiling. Timestamp both ends of compressed columns using
//! the recorded sample times, independent of the current sampling preference.
use super::*;
use crate::{
    format::{format_bytes, format_percent, format_rate, format_temperature},
    language::Language,
    telemetry::state::Timeline,
    Fonts,
};
use agg_gui::{
    widget::{
        current_mouse_world, logical_root_transform, under_mouse_state_of, UnderMouseState,
        WidgetId,
    },
    Point,
};

mod linked;
pub(in crate::ui) use linked::LinkedCursor;

pub(super) struct Inspection {
    link: Option<linked::Link>,
    markers_only: bool,
    readout: Option<Box<dyn Fn(Reading<f32>) -> String>>,
    count_labels: Vec<&'static str>,
    latest_counts: Vec<Reading<u64>>,
    labels: Vec<&'static str>,
    format_value: fn(f32) -> String,
    owner: Option<WidgetId>,
    fonts: Fonts,
    ages: Vec<(u64, u64)>,
    timeline: Timeline,
}

fn count_text(exact: Option<u64>, reading: Reading<f32>, lang: Language) -> String {
    use crate::format::format_count;
    if let Some(n) = exact {
        return format_count(n);
    }
    match reading {
        Reading::Value(n) if n.is_finite() && n.fract() != 0. => format!("{n:.2}"),
        Reading::Value(n) if n >= 16_777_216. && n.is_finite() => {
            format!("≈{}", format_count(n as u64))
        }
        Reading::Value(n) if n.is_finite() && n >= 0. => format_count(n as u64),
        _ => lang.text("Unavailable").to_owned(),
    }
}

impl TraceGraph {
    // A dashboard card claims the whole pointer for click-through. Its
    // persistent parent stays on the hover chain when a sample rebuilds it.
    pub(crate) fn inside_dashboard(mut self, id: WidgetId) -> Self {
        if let Some(probe) = self.inspection.as_mut() {
            probe.owner = Some(id);
        }
        self
    }

    pub(crate) fn latest_counts<const N: usize>(mut self, counts: [Reading<u64>; N]) -> Self {
        if let Some(probe) = &mut self.inspection {
            probe.latest_counts = counts.into();
        }
        self
    }

    pub(crate) fn byte_labels(mut self, names: Vec<&'static str>) -> Self {
        if let Some(probe) = &mut self.inspection {
            probe.labels = names;
            probe.format_value = |v| format_bytes(v.round() as u64);
        }
        self
    }

    pub(crate) fn packet_labels(mut self, names: [&'static str; 2]) -> Self {
        if let Some(probe) = &mut self.inspection {
            probe.labels = names.into();
            probe.format_value = |v| crate::format::whole_bytes(v.round() as u64);
        }
        self
    }

    pub(crate) fn load_labels(mut self, names: [&'static str; 3]) -> Self {
        if let Some(probe) = &mut self.inspection {
            probe.labels = names.into();
            probe.format_value = |v| format!("{v:.2}");
        }
        self
    }

    pub(crate) fn percent_labels(mut self, names: Vec<&'static str>) -> Self {
        if let Some(probe) = &mut self.inspection {
            probe.labels = names;
            probe.format_value = |v| format_percent(v.into());
        }
        self
    }
    pub(crate) fn count_labels<const N: usize>(mut self, labels: [&'static str; N]) -> Self {
        if let Some(probe) = &mut self.inspection {
            probe.count_labels = labels.into();
        }
        self
    }

    /// A standalone instrument can supply its own units without joining a
    /// cursor group. This also keeps the cursor local on a resource change.
    pub(crate) fn with_readout(
        mut self,
        format: impl Fn(Reading<f32>) -> String + 'static,
    ) -> Self {
        if let Some(probe) = &mut self.inspection {
            probe.readout = Some(Box::new(format));
        }
        self
    }

    pub(crate) fn inspect(
        mut self,
        fonts: &Fonts,
        timeline: &Timeline,
        history: Option<&History>,
    ) -> Self {
        self.inspection = history.map(|history| Inspection {
            link: None,
            timeline: timeline.clone(),
            markers_only: false,
            readout: None,
            count_labels: Vec::new(),
            latest_counts: Vec::new(),
            labels: Vec::new(),
            format_value: |v| format_percent(v.into()),
            owner: None,
            fonts: fonts.clone(),
            ages: history.column_ages(self.style.columns(), self.style.regions()),
        });
        self
    }
}

// The toolkit publishes the hit chain at pointer events. A sample may
// rebuild the whole graph between events. Keep the last graph hit only
// while the toolkit still reports that hit as the topmost pointer target.
thread_local! {
    static LAST_HIT: std::cell::Cell<Option<WidgetId>> = const {std::cell::Cell::new(None)};
}

pub(super) fn pointer(graph: &TraceGraph, ctx: &dyn DrawCtx) -> Option<Point> {
    let id = WidgetId::of(graph);
    let hit = |id| under_mouse_state_of(id) == UnderMouseState::FirstUnderMouse;
    if let Some(owner) = graph.inspection.as_ref()?.owner {
        if under_mouse_state_of(owner) == UnderMouseState::NotUnderMouse {
            return None;
        }
    } else if hit(id) {
        LAST_HIT.set(Some(id));
    } else if !LAST_HIT.get().is_some_and(hit) {
        return None;
    }
    let mut pos = current_mouse_world()?;
    logical_root_transform(ctx).inverse_transform(&mut pos.x, &mut pos.y);
    if !(0.0..graph.bounds.width).contains(&pos.x)
        || !(0.0..graph.bounds.height).contains(&pos.y)
        || !agg_gui::widget::is_local_rect_in_paint_clip(ctx, pos.x, pos.y, 1., 1.)
    {
        return None;
    }
    Some(pos)
}

impl TraceGraph {
    fn moving_columns(&self) -> usize {
        self.traces
            .first()
            .map_or(self.style.columns(), |trace| trace.moving)
    }
}

fn column(
    style: Settings,
    width: f64,
    x: f64,
    count: usize,
    moving: usize,
    progress: f64,
) -> Option<(usize, f64)> {
    if !(0.0..=width).contains(&x) || width <= 0. {
        return None;
    }
    let axis = TimeAxis::new(style, width);
    let mut slot = axis.nearest(x, progress);
    // The first partial bucket stays put while its newer neighbour merges
    // into it. Snap across that wider interval at its visible midpoint.
    if moving < count && slot >= moving {
        let boundary =
            (axis.position(moving, 1.) + axis.position(moving.saturating_sub(1), progress)) * 0.5;
        slot = if moving > 0 && x > boundary {
            moving - 1
        } else {
            axis.nearest(x, 1.).max(moving)
        };
    }
    // The outgoing point is no longer available to the legend.
    if count == style.columns() && style.spacing.pixels().is_none() {
        slot = slot.min(count - 1);
    }
    let at = axis.position(slot, if slot < moving { progress } else { 1. });
    (slot < count && at >= -1e-6).then_some((slot, at.max(0.)))
}

fn time_caption(timeline: &Timeline, range: (u64, u64), lang: Language) -> Option<String> {
    let (first, last) = range;
    let a = timeline.time(first)?;
    let b = timeline.time(last)?;
    let average = lang.text("Average");
    if timeline.replaying() {
        let stamp = crate::format::trace_stamp;
        return Some(if first == last {
            stamp(a)
        } else {
            if b > a {
                return None;
            }
            let start = stamp(b);
            let end = stamp(a);
            match (start.strip_prefix("00:"), end.strip_prefix("00:")) {
                (Some(from), Some(to)) => format!("{average} · {from}–{to}"),
                _ => format!("{average} · {start}–{end}"),
            }
        });
    }
    // Without a positive, ordered elapsed time retain the sample indices.
    if a.is_zero() || b < a {
        return None;
    }
    let seconds = |d: std::time::Duration| {
        let value = format!("{:.2}", d.as_secs_f64());
        let value = value.trim_end_matches('0').trim_end_matches('.');
        if lang == Language::Spanish {
            value.replace('.', ",")
        } else {
            value.to_owned()
        }
    };
    let mut time = seconds(a);
    if time == "0" {
        return None;
    }
    let prefix = if first == last {
        String::new()
    } else {
        let end = seconds(b);
        if time == end {
            return None;
        }
        time = format!("{time}–{end}");
        format!("{average} · ")
    };
    Some(if lang == Language::Spanish {
        if first == last {
            format!("Hace {time} s")
        } else {
            format!("{prefix}hace {time} s")
        }
    } else {
        format!("{prefix}{time} s ago")
    })
}

fn age_text((first, last): (u64, u64), lang: Language) -> String {
    match (lang, first, last) {
        (Language::Spanish, 0, 0) => "Última muestra".into(),
        (Language::Spanish, 1, 1) => "Hace 1 muestra".into(),
        (Language::Spanish, a, b) if a == b => format!("Hace {a} muestras"),
        (Language::Spanish, a, b) => format!("Promedio · hace {a}–{b} muestras"),
        (_, 0, 0) => "Latest sample".into(),
        (_, 1, 1) => "1 sample ago".into(),
        (_, a, b) if a == b => format!("{a} samples ago"),
        (_, a, b) => format!("Average · {a}–{b} samples ago"),
    }
}

fn value(plot: Channel, trace: &Trace, slot: usize) -> Option<(&'static str, String)> {
    let name = match (plot, trace.channel) {
        (Channel::Cpu, Channel::Cpu) => "CPU",
        (Channel::Cpu, Channel::Kernel) => "Kernel",
        (Channel::Cpu, Channel::Thermals) => "Temperature",
        (Channel::Memory, _) => "Memory",
        (Channel::Disk, Channel::Disk) => "Read",
        (Channel::Disk, _) => "Write",
        (Channel::Network, Channel::Network) => "Receive",
        (Channel::Network, _) => "Send",
        _ => return None,
    };
    let reading = trace.readings.iter().rev().nth(slot)?;
    let text = match reading {
        Reading::Unsupported => return None,
        Reading::Value(v) if v.is_finite() => match plot {
            Channel::Memory => format_bytes(v.round() as u64),
            Channel::Disk | Channel::Network => format_rate((*v).into()),
            Channel::Cpu if trace.channel == Channel::Thermals => {
                format_temperature((*v).into(), trace.style.temperature)
            }
            _ => format_percent((*v).into()),
        },
        _ => "Unavailable".into(),
    };
    Some((name, text))
}

// Choose the roomier side from the continuous pointer position. Neither
// the snapped sample nor a changing digit count should flip the card.
// Leave the marker clear when a wide sample interval takes it past the gap.
fn readout_left(w: f64, width: f64, pitch: f64, pointer: f64) -> f64 {
    let gap = (pitch * 0.5 + 5.).max(10.);
    if pointer <= w / 2. {
        (pointer + gap).min((w - width).max(0.))
    } else {
        (pointer - gap - width).max(0.)
    }
}

pub(super) enum Target {
    Local(Point),
    Linked {
        slot: usize,
        source: bool,
        pointer: f64,
    },
}

impl Inspection {
    pub fn pointer(&self, graph: &TraceGraph, ctx: &dyn DrawCtx) -> Option<Target> {
        match &self.link {
            Some(link) => {
                link.cursor
                    .probe(graph.plot_area().width)
                    .map(|(panel, slot, pointer)| Target::Linked {
                        pointer,
                        slot,
                        source: panel == link.panel,
                    })
            }
            None => pointer(graph, ctx).map(Target::Local),
        }
    }

    pub fn event(&self, graph: &TraceGraph, event: &Event) -> EventResult {
        if matches!(
            event,
            Event::MouseMove { .. } | Event::MouseLeave | Event::MouseEnter
        ) {
            agg_gui::animation::request_draw();
        }
        if let Some(link) = &self.link {
            return link.event(graph, event, &self.ages);
        }
        EventResult::Ignored
    }

    pub fn paint(
        &self,
        graph: &TraceGraph,
        ctx: &mut dyn DrawCtx,
        pointer: Option<Target>,
        rect: Rect,
        progress: f64,
    ) {
        let (w, h) = (rect.width, rect.height);
        let Some(target) = pointer else { return };
        let (slot, x, source, pointer) = match target {
            Target::Linked {
                slot,
                source,
                pointer,
            } => {
                let x = TimeAxis::new(graph.style, w).position(
                    slot,
                    if slot < graph.moving_columns() {
                        progress
                    } else {
                        1.
                    },
                );
                if slot >= self.ages.len() || x < -1e-6 || h < 22. {
                    return;
                }
                (slot, x, source, pointer)
            }
            Target::Local(pos) => {
                if !(0.0..=h).contains(&(pos.y - rect.y)) || w < 190. || h < 42. {
                    return;
                }
                let Some((slot, x)) = column(
                    graph.style,
                    w,
                    pos.x - rect.x,
                    self.ages.len(),
                    graph.moving_columns(),
                    progress,
                ) else {
                    return;
                };
                (slot, x, true, pos.x - rect.x)
            }
        };
        let v = if graph.dark_panel {
            crate::theme::visuals(true)
        } else {
            ctx.visuals()
        };
        let palette = ChannelPalette::for_look(v.is_dark());
        let f = &self.fonts;
        let mut lines = Vec::new();
        if !self.markers_only && source && h >= 42. {
            let range = self.ages[slot];
            let caption = TraceGraph::age_label(&self.timeline, range, graph.style.language);
            lines.push((caption, v.text_color));
        }
        let x = 3. + x;
        ctx.begin_path();
        ctx.move_to(x, 3.);
        ctx.line_to(x, h + 3.);
        ctx.set_line_width(1.);
        ctx.set_stroke_color(v.text_color.with_alpha(0.58));
        ctx.stroke();
        for (index, trace) in graph.traces.iter().enumerate() {
            let color = if graph.style.colored {
                palette.color(trace.channel)
            } else {
                v.text_color
            };
            if let Some(Some(level)) = trace.points.get(slot) {
                let before = trace
                    .previous
                    .as_deref()
                    .unwrap_or_else(|| trace.points.get(1..).unwrap_or_default());
                let start = before
                    .get(if slot < trace.moving {
                        slot.saturating_sub(1)
                    } else {
                        slot
                    })
                    .copied()
                    .flatten()
                    .unwrap_or(*level);
                let y = start + (*level - start) * progress;
                ctx.begin_path();
                ctx.circle(x, 3. + h * y, 3.3);
                ctx.set_fill_color(color);
                ctx.fill();
                ctx.set_stroke_color(v.window_fill);
                ctx.set_line_width(1.);
                ctx.stroke();
            }
            if self.markers_only {
                continue;
            }
            let text = if let Some(format) = self
                .readout
                .as_ref()
                .or_else(|| self.link.as_ref().and_then(|l| l.format.as_ref()))
            {
                let reading = trace
                    .readings
                    .iter()
                    .rev()
                    .nth(slot)
                    .copied()
                    .unwrap_or_default();
                let text = format(reading);
                let text = f.tr(&text);
                if (!source || h < 42.) && self.ages[slot].0 != self.ages[slot].1 {
                    format!("{}  {text}", f.tr("Average"))
                } else {
                    text.to_owned()
                }
            } else if let Some(name) = self.labels.get(index) {
                let value = trace
                    .readings
                    .iter()
                    .rev()
                    .nth(slot)
                    .and_then(|v| v.value())
                    .map_or_else(
                        || f.tr("Unavailable").to_owned(),
                        |v| (self.format_value)(*v),
                    );
                format!("{}  {value}", f.tr(name))
            } else if let Some(name) = self.count_labels.get(index) {
                let reading = trace
                    .readings
                    .iter()
                    .rev()
                    .nth(slot)
                    .copied()
                    .unwrap_or_default();
                let exact = self
                    .latest_counts
                    .get(index)
                    .filter(|_| self.ages[slot] == (0, 0))
                    .and_then(|value| value.into_value());
                let number = count_text(exact, reading, f.language);
                format!("{}  {number}", f.tr(name))
            } else if let Some((label, number)) = value(graph.channel, trace, slot) {
                format!("{}  {}", f.tr(label), f.tr(&number))
            } else {
                continue;
            };
            let ink = if v.is_dark() {
                color
            } else {
                color.lerp(v.text_color, 0.48)
            };
            lines.push((text, ink));
        }
        if lines.is_empty() {
            return;
        }
        ctx.set_font(f.ui.clone());
        let step = ((h - 6.) / lines.len() as f64).min(16.);
        ctx.set_font_size((step - 1.).min(12.));
        let width = lines
            .iter()
            .filter_map(|(s, _)| ctx.measure_text(s))
            .map(|m| m.width)
            .fold(0., f64::max)
            + 18.;
        let height = step * lines.len() as f64 + 6.;
        // Reserve half the widest interval, even during its reveal.
        let pitch = w - TimeAxis::new(graph.style, w).x(1.);
        let left = 3. + readout_left(w, width, pitch, pointer);
        let bottom = 3. + (h - height) / 2.;
        ctx.begin_path();
        ctx.rounded_rect(left, bottom, width, height, 5.);
        ctx.set_fill_color(v.window_fill.with_alpha(0.97));
        ctx.fill();
        ctx.set_stroke_color(v.text_dim.with_alpha(0.55));
        ctx.stroke();
        for (i, (text, color)) in lines.iter().enumerate() {
            let y = bottom + height - 3. - step * (i + 1) as f64;
            ctx.set_fill_color(*color);
            if let Some(m) = ctx.measure_text(text) {
                ctx.fill_text(text, left + 9., y + m.centered_baseline_y(step));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compressed_cursor_uses_the_gap_between_moving_and_fixed_columns() {
        let style = Settings {
            compress: true,
            ..Settings::default()
        };
        let hit = |x| column(style, 590., x, 60, 15, 0.5);
        // Column 14 is halfway from 460 to 450. Column 15 stays at 440.
        assert_eq!(hit(448.), Some((14, 455.)));
        assert_eq!(hit(447.), Some((15, 440.)));
        assert_eq!(hit(430.), Some((16, 430.)));
    }

    #[test]
    fn slow_paint_keeps_linked_graphs_on_the_same_sample_and_pixel() {
        use agg_gui::clock;
        use std::time::Duration;

        let style = Settings::default();
        let mut start = clock::now();
        let marker = |time| {
            let progress = Transition::history(style.motion, time, style.interval.duration())
                .tick_for_widget(style.motion);
            // Just beside the midpoint between the two newest distinct positions.
            column(style, 330., 323.9, 60, 60, progress)
        };
        let mut first = None;
        crate::paint_frame(|| {
            start = clock::now();
            first = marker(start.into());
            assert!(first.is_some());
            // A slow renderer crosses a 60 Hz deadline between the two plots.
            std::thread::sleep(Duration::from_millis(35));
            assert_eq!(marker(start.into()), first);
        });
        assert!(!clock::is_virtual());
        crate::paint_frame(|| assert_ne!(marker(start.into()), first));
    }

    #[test]
    fn resting_pointer_keeps_the_readout_on_one_side_while_samples_slide() {
        for pitch in [2., 8., 10.] {
            for width in [105., 115., 130.] {
                let left = readout_left(294., width, pitch, 170.);
                assert_eq!(left + width, 160.);
                assert_eq!(readout_left(294., width, pitch, 124.), 134.);
            }
        }
        assert_eq!(readout_left(800., 120., 30., 600.), 460.);
        // Wide labels in a compact plot stay inside its clip.
        assert_eq!(readout_left(170., 140., 8., 90.), 0.);
        assert_eq!(readout_left(170., 140., 8., 80.), 30.);
    }

    #[test]
    fn time_ranges_survive_ring_wrap_and_keep_the_inspected_snapshot() {
        use crate::{SeriesId, Snapshot, TelemetryState};
        use std::time::Duration;
        let start = agg_gui::clock::now();
        let mut data = TelemetryState::new(Default::default(), 5);
        for (i, ms) in [0, 500, 1000, 4000, 4500, 5000, 5500]
            .into_iter()
            .enumerate()
        {
            let mut s = Snapshot::new(start + Duration::from_millis(ms));
            s.generation = i as u64 + 1;
            data.ingest(s.into());
        }
        let ages = data
            .history()
            .get(&SeriesId::CpuTotal)
            .unwrap()
            .column_ages(4, 2);
        let old = data.timeline.clone();
        assert_eq!(old.time(5), None);
        assert_eq!(ages[3], (3, 4));
        assert_eq!(
            time_caption(&old, ages[3], Language::Spanish).as_deref(),
            Some("Promedio · hace 1,5–4,5 s")
        );
        assert_eq!(
            time_caption(&old, ages[2], Language::Spanish).as_deref(),
            Some("Hace 1 s")
        );
        let mut next = Snapshot::new(start + Duration::from_secs(7));
        next.generation = 8;
        data.ingest(next.into());
        assert_eq!(old.time(4), Some(Duration::from_millis(4500)));
        assert_eq!(data.timeline.time(4), Some(Duration::from_secs(3)));
    }

    #[test]
    fn count_probe_distinguishes_exact_counts_from_rounded_history() {
        let large = Reading::Value(16_777_216.);
        assert_eq!(
            count_text(Some(16_777_217), large, Language::English),
            "16 777 217"
        );
        assert_eq!(count_text(None, large, Language::English), "≈16 777 216");
        assert_eq!(
            count_text(None, Reading::Value(2.5), Language::English),
            "2.50"
        );
    }

    #[test]
    fn columns_match_the_chart_even_with_unused_space_or_clipped_history() {
        let column = |s, w, x, n| column(s, w, x, n, n, 1.);
        let mut s = Settings::default();
        assert_eq!(column(s, 590., 590., 60), Some((0, 590.)));
        assert_eq!(column(s, 590., 0., 60), Some((59, 0.)));
        assert_eq!(column(s, 590., 510., 3), None);
        s.spacing = crate::settings::Spacing::Uniform;
        assert_eq!(column(s, 590., 560., 3), None);
        s.spacing = crate::settings::Spacing::Px16;
        assert_eq!(column(s, 320., 1., 60), Some((20, 0.)));
        assert_eq!(column(s, 320., 305., 60), Some((1, 304.)));
        s.spacing = crate::settings::Spacing::Px2;
        assert_eq!(column(s, 320., 180., 60), None);
        assert_eq!(column(s, 320., 202., 60), Some((59, 202.)));
    }

    #[test]
    fn partial_buckets_describe_the_samples_actually_held_after_wraparound() {
        let mut h = History::new(89);
        for n in 0..180 {
            h.push(Reading::Value(n as f32));
        }
        let s = Settings {
            compress: true,
            ..Default::default()
        };
        let t = Trace::new(Channel::Cpu, &h, 100., 100., s);
        let ages = h.column_ages(s.columns(), s.regions());
        assert_eq!(ages.len(), t.readings.len());
        assert_eq!(ages[15], (15, 15));
        assert_eq!(ages[16], (16, 17));
        assert_eq!(ages.last().unwrap().1, 88);
        for (slot, (a, b)) in ages.into_iter().enumerate() {
            let expected = 179. - (a + b) as f64 / 2.;
            assert_eq!(
                value(Channel::Cpu, &t, slot).unwrap().1,
                format_percent(expected)
            );
        }
    }

    #[test]
    fn missing_readings_do_not_turn_into_a_zero_or_a_clipped_value() {
        let t = Trace::from_samples(
            Channel::Cpu,
            vec![
                Reading::Unsupported,
                Reading::Unavailable,
                Reading::Value(0.),
                Reading::Value(127.5),
            ],
            (0., 100.),
            Settings::default(),
        );
        assert_eq!(value(Channel::Cpu, &t, 0).unwrap().1, "127.5%");
        assert_eq!(value(Channel::Cpu, &t, 1).unwrap().1, "0.0%");
        assert_eq!(value(Channel::Cpu, &t, 2).unwrap().1, "Unavailable");
        assert!(value(Channel::Cpu, &t, 3).is_none());
        assert!(value(Channel::Cpu, &t, 4).is_none());
    }
}
