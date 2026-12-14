//! A group of plots shares a history column, not a pixel coordinate.
//! Each panel has its own axis gutters, pitch, units and vertical scale.
use super::*;
use std::{cell::Cell, rc::Rc};

#[derive(Clone, Copy)]
pub(super) struct Hit {
    widget: WidgetId,
    pub panel: usize,
    pub slot: usize,
}
#[derive(Clone, Default)]
pub(in crate::ui) struct LinkedCursor(Rc<Cell<Option<Hit>>>);

impl LinkedCursor {
    pub(super) fn hit(&self) -> Option<Hit> {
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
    pub(in crate::ui) fn link_cursor(
        mut self,
        cursor: &LinkedCursor,
        panel: usize,
        format: Option<Box<dyn Fn(Reading<f32>) -> String>>,
        seek: Option<Box<dyn Fn(u64)>>,
    ) -> Self {
        if let Some(probe) = &mut self.inspection {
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
            column(graph.style, area.width, pos.x - area.x, ages.len()).map(|(i, _)| i)
        };
        match event {
            Event::MouseMove { pos } => self.cursor.0.set(slot(*pos).map(|slot| Hit {
                widget: WidgetId::of(graph),
                panel: self.panel,
                slot,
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
        self.hit().map(|hit| (hit.panel, hit.slot))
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
