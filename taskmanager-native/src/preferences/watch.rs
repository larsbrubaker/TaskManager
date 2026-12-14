//! Track accessibility changes while Animation rate is set to Match System.
//! Reuse the host idle pass so no timer asks the renderer for extra frames.
use std::time::{Duration, Instant};
use taskmanager_core::AppState;

#[cfg(target_os = "linux")]
type Subscription = std::pin::Pin<Box<dyn std::future::Future<Output = zbus::Result<()>>>>;

#[derive(Default)]
pub struct MotionWatch {
    next: Option<Instant>,
    #[cfg(target_os = "linux")]
    portal: Option<Subscription>,
}

impl MotionWatch {
    pub fn sync(&mut self, state: &AppState) {
        if !state.settings().follow_system_motion {
            *self = Self::default();
            return;
        }
        let now = Instant::now();
        if self.next.is_some_and(|deadline| deadline > now) {
            return;
        }
        #[cfg(not(target_os = "linux"))]
        {
            self.next = Some(now + Duration::from_secs(1));
            if let Some(reduced) = super::motion::system_reduced() {
                state.set_reduced_motion(reduced);
            }
        }
        #[cfg(target_os = "linux")]
        {
            // Poll the subscription once per idle pass. Never wait for D-Bus
            // on the UI thread, and drop the stream on an explicit override.
            use futures_lite::future;
            let watch = self
                .portal
                .get_or_insert_with(|| Box::pin(subscribe(state.clone())));
            if future::block_on(future::poll_once(watch)).is_some() {
                self.portal = None;
                self.next = Some(now + Duration::from_secs(30));
            }
        }
    }
}

#[cfg(target_os = "linux")]
async fn subscribe(state: AppState) -> zbus::Result<()> {
    use futures_lite::StreamExt;
    use zbus::{zvariant::OwnedValue, Connection, Proxy};
    let bus = Connection::session().await?;
    let proxy = Proxy::new(
        &bus,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Settings",
    )
    .await?;
    const GROUP: &str = "org.freedesktop.appearance";
    const KEY: &str = "reduced-motion";
    let apply = |value: OwnedValue| {
        if let Some(reduced) = u32::try_from(value)
            .ok()
            .and_then(super::motion::portal_reduced)
        {
            state.set_reduced_motion(reduced);
        }
    };
    // Subscribe before reading so a change during setup cannot be missed.
    let mut signals = proxy.receive_signal("SettingChanged").await?;
    let value: OwnedValue = proxy.call("ReadOne", &(GROUP, KEY)).await?;
    apply(value);
    while let Some(signal) = signals.next().await {
        let body = signal.body();
        if let Ok((GROUP, KEY, value)) = body.deserialize::<(&str, &str, OwnedValue)>() {
            apply(value);
        }
    }
    Ok(())
}
