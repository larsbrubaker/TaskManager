//! A group of plots shares a history column, not a pixel coordinate.
//! Each panel has its own axis gutters, pitch, units and vertical scale.
use super::*;
use std::{cell::Cell, rc::Rc};

#[derive(Clone, Copy)]
struct Hit {
    widget: WidgetId,
    panel: usize,
    style: Settings,
    width: f64,
    x: f64,
    count: usize,
    moving: usize,
    sampled_at: Option<crate::telemetry::state::SampleTime>,
}
#[derive(Clone, Default)]
pub(in crate::ui) struct LinkedCursor(Rc<Cell<Option<Hit>>>);

impl LinkedCursor {
    fn hit(&self) -> Option<Hit> {
        self.0
            .get()
            .filter(|hit| under_mouse_state_of(hit.widget) == UnderMouseState::FirstUnderMouse)
    }
}

pub(super) struct Link {
    pub cursor: LinkedCursor,
    pub panel: usize,
    pub format: Option<Box<dyn Fn(Reading<f32>) -> String>>,
    seek: Option<Box<dyn Fn(u64)>>,
}

impl TraceGraph {
    fn cursor_clock(&self) -> Option<crate::telemetry::state::SampleTime> {
        self.sampled_at.filter(|_| !self.still)
    }

    pub(in crate::ui) fn link_cursor(
        mut self,
        cursor: &LinkedCursor,
        panel: usize,
        format: Option<Box<dyn Fn(Reading<f32>) -> String>>,
        seek: Option<Box<dyn Fn(u64)>>,
    ) -> Self {
        let sampled_at = self.cursor_clock();
        let moving = self.moving_columns();
        if let Some(probe) = &mut self.inspection {
            // A newly sampled chart can replace the hovered widget before
            // another mouse event. Preserve its coordinate and hit owner.
            if let Some(mut hit) = cursor.0.get().filter(|hit| hit.panel == panel) {
                hit.sampled_at = sampled_at;
                hit.style = self.style;
                hit.count = probe.ages.len();
                hit.moving = moving;
                cursor.0.set(Some(hit));
            }
            probe.link = Some(Link {
                cursor: cursor.clone(),
                panel,
                format,
                seek,
            });
        }
        self
    }
}

impl Link {
    pub(super) fn event(
        &self,
        graph: &TraceGraph,
        event: &Event,
        ages: &[(u64, u64)],
    ) -> EventResult {
        let area = graph.plot_area();
        let slot = |pos: Point| {
            if !(area.y..=area.y + area.height).contains(&pos.y) {
                return None;
            }
            // Use the visible marker even if input arrives after a missed
            // frame. Before the first paint, seek against the loaded sample.
            let progress = graph.slide.as_ref().map_or(1., Transition::last_value);
            column(
                graph.style,
                area.width,
                pos.x - area.x,
                ages.len(),
                graph.moving_columns(),
                progress,
            )
            .map(|(i, _)| i)
        };
        match event {
            Event::MouseMove { pos } => self.cursor.0.set(area.contains(*pos).then_some(Hit {
                widget: WidgetId::of(graph),
                panel: self.panel,
                style: graph.style,
                width: area.width,
                x: pos.x - area.x,
                count: ages.len(),
                moving: graph.moving_columns(),
                sampled_at: graph.cursor_clock(),
            })),
            Event::MouseLeave
                if self
                    .cursor
                    .0
                    .get()
                    .is_some_and(|hit| hit.panel == self.panel) =>
            {
                self.cursor.0.set(None)
            }
            Event::MouseDown {
                button: agg_gui::MouseButton::Left,
                pos,
                ..
            } => {
                if let (Some(seek), Some(i)) = (&self.seek, slot(*pos)) {
                    self.cursor.0.set(None);
                    seek(ages[i].0);
                    return EventResult::Consumed;
                }
            }
            _ => {}
        }
        EventResult::Ignored
    }
}

impl LinkedCursor {
    /// Index from the newest column, shared across differently sized charts.
    pub(in crate::ui) fn selection(&self) -> Option<(usize, usize)> {
        self.selected_hit().map(|(hit, slot)| (hit.panel, slot))
    }

    // A fixed pitch preserves distance from the right edge. The fitted
    // axes (including recent detail) preserve the fraction of the plot.
    pub(super) fn probe(&self, width: f64) -> Option<(usize, usize, f64)> {
        let (hit, slot) = self.selected_hit()?;
        let pointer = if hit.style.spacing.pixels().is_some() {
            width - (hit.width - hit.x)
        } else {
            width * (hit.x / hit.width)
        };
        Some((hit.panel, slot, pointer))
    }

    fn selected_hit(&self) -> Option<(Hit, usize)> {
        let hit = self.hit()?;
        // Resolve the source coordinate on every frame, even while the
        // pointer rests. Titles and plots can paint in either order.
        let progress = hit.sampled_at.map_or(1., |at| {
            Transition::history(hit.style.motion, at, hit.style.interval.duration())
                .tick_for_widget(hit.style.motion)
        });
        column(hit.style, hit.width, hit.x, hit.count, hit.moving, progress)
            .map(|(slot, _)| (hit, slot))
    }
}

impl TraceGraph {
    /// Small multiples use one external legend. Keep the graph free of text.
    pub(in crate::ui) fn grid_cursor(mut self, cursor: &LinkedCursor, panel: usize) -> Self {
        if let Some(probe) = &mut self.inspection {
            probe.markers_only = true;
        }
        self.link_cursor(cursor, panel, None, None)
    }

    /// Share the exact compressed values the graph renders with external labels.
    pub(in crate::ui) fn readings(&self, channel: Channel) -> Rc<Vec<Reading<f32>>> {
        self.traces
            .iter()
            .find(|t| t.channel == channel)
            .map(|t| t.readings.clone())
            .unwrap_or_default()
    }
    pub(in crate::ui) fn age_label(
        timeline: &Timeline,
        range: (u64, u64),
        language: Language,
    ) -> String {
        time_caption(timeline, range, language).unwrap_or_else(|| age_text(range, language))
    }
}
