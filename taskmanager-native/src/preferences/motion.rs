//! Seed following profiles from desktop accessibility preferences. Fixed rates
//! take precedence and never need to query the desktop.

#[cfg(any(test, windows))]
fn windows_reduced(success: i32, animations_enabled: i32) -> Option<bool> {
    (success != 0).then_some(animations_enabled == 0)
}

#[cfg(windows)]
pub(super) fn system_reduced() -> Option<bool> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION,
    };
    let mut enabled = 0i32;
    // SAFETY: This read-only action writes one BOOL to the supplied pointer.
    // The buffer lives through the synchronous call. Ignore it on failure.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            std::ptr::addr_of_mut!(enabled).cast(),
            0,
        )
    };
    windows_reduced(ok, enabled)
}

#[cfg(target_os = "macos")]
pub(super) fn system_reduced() -> Option<bool> {
    Some(objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion())
}

#[cfg(any(test, target_os = "linux"))]
pub(super) fn portal_reduced(value: u32) -> Option<bool> {
    match value {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

#[cfg(target_os = "linux")]
pub(super) fn system_reduced() -> Option<bool> {
    use futures_lite::future;
    use zbus::{zvariant::OwnedValue, Connection};

    // Bound both the bus handshake and the reply. A desktop without a
    // settings portal must still be able to show its first frame promptly.
    future::block_on(future::or(
        async {
            let bus = Connection::session().await.ok()?;
            let reply = bus
                .call_method(
                    Some("org.freedesktop.portal.Desktop"),
                    "/org/freedesktop/portal/desktop",
                    Some("org.freedesktop.portal.Settings"),
                    "ReadOne",
                    &("org.freedesktop.appearance", "reduced-motion"),
                )
                .await
                .ok()?;
            let setting: OwnedValue = reply.body().deserialize().ok()?;
            portal_reduced(u32::try_from(setting).ok()?)
        },
        async {
            async_io::Timer::after(std::time::Duration::from_millis(120)).await;
            None
        },
    ))
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
pub(super) fn system_reduced() -> Option<bool> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preferences::FileStore;
    use taskmanager_core::{settings::Motion, AppState};

    #[test]
    fn animation_flags_follow_their_platform_conventions() {
        assert_eq!(windows_reduced(1, 0), Some(true));
        assert_eq!(windows_reduced(1, 1), Some(false));
        assert_eq!(windows_reduced(1, -1), Some(false));
        assert_eq!(windows_reduced(0, 0), None);
        assert_eq!(portal_reduced(0), Some(false));
        assert_eq!(portal_reduced(1), Some(true));
        assert_eq!(portal_reduced(2), None);
    }

    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn fresh_desktop_profile_follows_host_until_the_user_selects_a_rate() {
        let reduced = system_reduced().expect("desktop motion preference");
        eprintln!("System reduced motion: {reduced}");
        let tmp = tempfile::tempdir().unwrap();
        let start = || {
            let state = AppState::new();
            state.load_settings(Box::new(FileStore(tmp.path().to_owned())), None);
            state
        };
        let state = start();
        assert_eq!(
            state.settings().motion,
            if reduced { Motion::Off } else { Motion::Fps60 }
        );
        // Simulate a stale cached value, then resync from the actual OS.
        // The test never writes the desktop accessibility preference.
        let mut watch = crate::preferences::MotionWatch::default();
        let system = state.settings().motion;
        state.set_reduced_motion(!reduced);
        assert_ne!(state.settings().motion, system);
        watch.sync(&state);
        assert_eq!(state.settings().motion, system);
        assert!(!tmp.path().join("settings.json").exists());
        state.edit_settings(|prefs| prefs.motion = Motion::Fps30);
        watch.sync(&state);
        assert_eq!(start().settings().motion, Motion::Fps30);
        state.edit_settings(|prefs| prefs.follow_system_motion = true);
        watch.sync(&state);
        assert_eq!(state.settings().motion, system);
        assert_eq!(start().settings().motion, system);
    }

    #[cfg(target_os = "linux")]
    mod linux {
        use super::*;
        use std::sync::{
            atomic::{AtomicU32, AtomicUsize, Ordering::SeqCst},
            Arc,
        };
        use zbus::zvariant::OwnedValue;

        #[derive(Clone, Default)]
        struct Portal {
            value: Arc<AtomicU32>,
            reads: Arc<AtomicUsize>,
        }

        #[zbus::interface(name = "org.freedesktop.portal.Settings")]
        impl Portal {
            async fn read_one(&self, namespace: &str, key: &str) -> zbus::fdo::Result<OwnedValue> {
                if namespace != "org.freedesktop.appearance" || key != "reduced-motion" {
                    return Err(zbus::fdo::Error::InvalidArgs(key.into()));
                }
                self.reads.fetch_add(1, SeqCst);
                Ok(match self.value.load(SeqCst) {
                    8 => OwnedValue::from(true),
                    9 => {
                        async_io::Timer::after(std::time::Duration::from_secs(2)).await;
                        OwnedValue::from(1u32)
                    }
                    value => OwnedValue::from(value),
                })
            }
        }

        #[test]
        fn linux_private_motion_portal() {
            if std::env::var_os("TASKMANAGER_CHECK_MOTION_PORTAL").is_none() {
                return;
            }
            let portal = Portal::default();
            let service = futures_lite::future::block_on(
                zbus::connection::Builder::session()
                    .unwrap()
                    .name("org.freedesktop.portal.Desktop")
                    .unwrap()
                    .serve_at("/org/freedesktop/portal/desktop", portal.clone())
                    .unwrap()
                    .build(),
            )
            .unwrap();
            let tmp = tempfile::tempdir().unwrap();
            let start = |profile: &str| {
                let state = AppState::new();
                state.load_settings(Box::new(FileStore(tmp.path().join(profile))), None);
                state
            };
            portal.value.store(1, SeqCst);
            let state = start("first");
            assert_eq!(state.settings().motion, Motion::Off);
            assert!(!tmp.path().join("first/settings.json").exists());
            state.edit_settings(|prefs| prefs.motion = Motion::Fps120);
            portal.value.store(0, SeqCst);
            assert_eq!(start("first").settings().motion, Motion::Fps120);
            assert_eq!(portal.reads.load(SeqCst), 1);
            assert_eq!(system_reduced(), Some(false));
            for value in [2, 8, 9] {
                portal.value.store(value, SeqCst);
                let now = std::time::Instant::now();
                assert_eq!(start("fresh").settings().motion, Motion::Fps60);
                assert!(now.elapsed() < std::time::Duration::from_secs(1));
            }
            assert_eq!(portal.reads.load(SeqCst), 5);

            // Use the real subscription on the private bus. No desktop
            // values or user files are changed.
            portal.value.store(0, SeqCst);
            let live = start("live");
            let mut watch = crate::preferences::MotionWatch::default();
            let wait = |watch: &mut crate::preferences::MotionWatch, ready: &dyn Fn() -> bool| {
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
                while !ready() {
                    assert!(
                        std::time::Instant::now() < deadline,
                        "motion update timed out"
                    );
                    watch.sync(&live);
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
            };
            wait(&mut watch, &|| portal.reads.load(SeqCst) >= 7);
            let signal = |value: u32| {
                futures_lite::future::block_on(service.emit_signal(
                    None::<&str>,
                    "/org/freedesktop/portal/desktop",
                    "org.freedesktop.portal.Settings",
                    "SettingChanged",
                    &(
                        "org.freedesktop.appearance",
                        "reduced-motion",
                        OwnedValue::from(value),
                    ),
                ))
                .unwrap();
            };
            signal(1);
            wait(&mut watch, &|| live.settings().motion == Motion::Off);
            signal(0);
            wait(&mut watch, &|| live.settings().motion == Motion::Fps60);
            assert!(!tmp.path().join("live/settings.json").exists());
            live.edit_settings(|p| p.motion = Motion::Fps30);
            watch.sync(&live);
            signal(1);
            watch.sync(&live);
            assert_eq!(live.settings().motion, Motion::Fps30);
        }
    }
}
