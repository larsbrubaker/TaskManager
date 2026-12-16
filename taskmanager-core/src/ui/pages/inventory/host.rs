//! Launch a fixed system settings page. The reply only confirms that the
//! host accepted the request. Changes are visible after a separate refresh.
use super::*;

#[derive(Default)]
pub(super) struct Control {
    opening: RefCell<Option<Receiver<bool>>>,
    pub result: Cell<Option<Outcome>>,
}

impl Control {
    pub(super) fn clear_copy(&self) {
        if matches!(self.result.get(), Some(Outcome::Copied(_))) {
            self.result.set(None);
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Outcome {
    Opened,
    Failed,
    Copied(usize),
}

pub(super) fn notice(b: &Browser) -> Option<&'static str> {
    if b.state.replaying() {
        return None;
    }
    if b.host.opening.borrow().is_some() {
        return Some("Opening Windows Settings…");
    }
    match (b.request.get(), b.host.result.get()) {
        (Request::Startup, Some(Outcome::Failed)) => {
            Some("Could not open Windows Settings. Open Settings → Apps → Startup.")
        }
        (Request::Applications, Some(Outcome::Failed)) => {
            Some("Open Settings → Apps → Installed apps manually.")
        }
        (_, Some(Outcome::Copied(i))) if b.data.borrow().selected == Some(i) => {
            Some(if b.request.get() == Request::Startup {
                "Path copied."
            } else {
                "App name copied."
            })
        }
        (_, Some(Outcome::Opened)) => {
            Some("Choose Refresh after making changes in Windows Settings.")
        }
        _ => None,
    }
}

pub(super) fn button(b: &Rc<Browser>, f: &Fonts) -> Option<View> {
    use crate::ui::SecondaryButton as _;
    let service = b.state.services()?;
    if b.state.replaying()
        || service.is_demo()
        || !service.supports_inventory_settings(b.request.get())
    {
        return None;
    }
    let page = b.request.get();
    let (id, hint) = match page {
        Request::Startup => (
            "startup-settings",
            "Manage startup switches in Windows Settings.",
        ),
        Request::Applications => ("apps-settings", "Manage this app in Windows Settings."),
        _ => return None,
    };
    let owner = b.clone();
    Some(Box::new(
        Button::new(
            f.tr(if page == Request::Applications {
                "Open Settings"
            } else {
                "Windows Settings"
            }),
            f.ui.clone(),
        )
        .secondary()
        .with_v_anchor(VAnchor::CENTER)
        .with_name(id)
        .with_tooltip(f.tr(hint))
        .on_click(move || {
            if owner.state.replaying() || owner.host.opening.borrow().is_some() {
                return;
            }
            let (send, recv) = mpsc::channel();
            owner.host.opening.replace(Some(recv));
            owner.host.result.set(None);
            service.open_inventory_settings(page, send);
            owner.change();
        }),
    ))
}

pub(super) fn poll(b: &Browser) {
    let response = b.host.opening.borrow().as_ref().map(Receiver::try_recv);
    match response {
        None => {}
        Some(Err(TryRecvError::Empty)) => {
            agg_gui::animation::request_draw_after(std::time::Duration::from_millis(80))
        }
        Some(value) => {
            b.host.opening.take();
            b.host.result.set(Some(if value == Ok(true) {
                Outcome::Opened
            } else {
                Outcome::Failed
            }));
            b.change();
        }
    }
}
