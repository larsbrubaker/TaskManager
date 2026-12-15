//! The two Properties cells and the ranking card share one choice and
//! fade. Keep the recorded counter's identity even on a different host.
use super::*;
use crate::process::FaultKind;

pub(super) fn title(kind: FaultKind) -> &'static str {
    match kind {
        FaultKind::CopyOnWrite => "Copy-on-write faults",
        FaultKind::Major => "Major faults",
    }
}

pub(super) fn rate_title(kind: FaultKind) -> &'static str {
    match kind {
        FaultKind::CopyOnWrite => "Copy-on-write faults/sec",
        FaultKind::Major => "Major faults/sec",
    }
}

pub(super) fn short_rate(kind: FaultKind) -> &'static str {
    match kind {
        FaultKind::CopyOnWrite => "COW/s",
        FaultKind::Major => "Major/s",
    }
}

pub(super) fn toggle_hint(kind: FaultKind, subset: bool) -> &'static str {
    if subset {
        "Page faults/sec"
    } else {
        rate_title(kind)
    }
}

impl Browser {
    pub(super) fn toggle_faults(&self) {
        self.motion.subset.toggle(self.state.settings().motion);
        self.change();
    }
}

pub(super) fn cell(b: &Rc<Browser>, f: &Fonts, kind: FaultKind, id: &str, child: View) -> View {
    let owner = b.clone();
    let faded =
        agg_gui::widgets::Opacity::from_fn(move || owner.motion.subset.level().abs(), child)
            .with_h_anchor(HAnchor::STRETCH);
    let click = b.clone();
    Box::new(
        Clickable::new(Box::new(faded))
            .with_v_anchor(VAnchor::STRETCH)
            .with_h_anchor(HAnchor::STRETCH)
            .with_name(if id == "faults" {
                "property-fault-toggle"
            } else {
                "property-fault-rate-toggle"
            })
            .with_tooltip(f.tr(toggle_hint(kind, b.motion.subset.shown.get())))
            .on_click(move || click.toggle_faults()),
    )
}
