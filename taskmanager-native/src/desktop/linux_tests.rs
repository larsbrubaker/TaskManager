//! Exercise the real StatusNotifierItem on a private session bus.
//! The test watcher delays registration to model a slow desktop login.
use super::*;
use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};
use zbus::{
    blocking::{Connection, Proxy},
    zvariant::{OwnedValue, Value},
};

const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const TIMEOUT: Duration = Duration::from_secs(5);

struct Watcher {
    registration: mpsc::Sender<String>,
    resume: Mutex<mpsc::Receiver<()>>,
}

#[zbus::interface(name = "org.kde.StatusNotifierWatcher")]
impl Watcher {
    fn register_status_notifier_item(&self, name: &str) -> zbus::fdo::Result<()> {
        self.registration
            .send(name.to_owned())
            .map_err(|e| zbus::fdo::Error::Failed(e.to_string()))?;
        self.resume
            .lock()
            .unwrap()
            .recv_timeout(TIMEOUT)
            .map_err(|e| zbus::fdo::Error::Failed(e.to_string()))
    }
    #[zbus(property)]
    fn is_status_notifier_host_registered(&self) -> bool {
        true
    }
}

fn wait_until(reason: &str, mut condition: impl FnMut() -> bool) {
    let start = Instant::now();
    while !condition() {
        assert!(start.elapsed() < TIMEOUT, "tray did not settle: {reason}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn watcher() -> (Connection, mpsc::Receiver<String>, mpsc::Sender<()>) {
    let (registration, registered) = mpsc::channel();
    let (resume, gate) = mpsc::channel();
    let bus = Connection::session().unwrap();
    bus.object_server()
        .at(
            "/StatusNotifierWatcher",
            Watcher {
                registration,
                resume: Mutex::new(gate),
            },
        )
        .unwrap();
    bus.request_name(WATCHER).unwrap();
    (bus, registered, resume)
}

#[path = "linux_window.rs"]
mod window;

#[test]
fn linux_tray_registration_updates_actions_and_watcher_loss() {
    if std::env::var_os("TASKMANAGER_CHECK_TRAY").is_none() {
        return;
    }
    let (bus, registered, resume) = watcher();
    let (tx, actions) = mpsc::channel();
    listen(Sender {
        tx,
        wake: Arc::new(|| {}),
    });
    let mut tray = Tray::new(MeterIcon::Cpu, Readings::default(), Language::English).unwrap();
    let name = registered.recv_timeout(TIMEOUT).unwrap();
    assert!(!tray.ready());
    assert_eq!(closing(true, tray.ready()), Close::Minimize);
    let reading = |n| Readings {
        cpu: Some(n),
        gpu: Some(76),
        memory: Some(43),
    };
    for n in 0..=89 {
        tray.update(MeterIcon::All, reading(n), Language::Spanish)
            .unwrap();
    }
    resume.send(()).unwrap();
    // StatusNotifierItem uses NewTitle and NewIcon, not the generic
    // PropertiesChanged signal. Ask the service for the current pixels.
    let item: Proxy<'_> = zbus::blocking::proxy::Builder::new(&bus)
        .destination(name.as_str())
        .unwrap()
        .path("/StatusNotifierItem")
        .unwrap()
        .interface("org.kde.StatusNotifierItem")
        .unwrap()
        .cache_properties(zbus::proxy::CacheProperties::No)
        .build()
        .unwrap();
    wait_until("last queued update", || {
        item.get_property::<String>("Title").unwrap()
            == "TaskManager · CPU 89% · GPU 76% · Memoria 43%"
    });
    assert!(tray.ready());
    let icons: Vec<(i32, i32, Vec<u8>)> = item.get_property("IconPixmap").unwrap();
    let mut argb = reading(89).pixels(MeterIcon::All, 32);
    for pixel in argb.as_chunks_mut::<4>().0.iter_mut() {
        pixel.rotate_right(1);
    }
    assert_eq!(icons, vec![(32, 32, argb)]);
    item.call::<_, _, ()>("Activate", &(0i32, 0i32)).unwrap();
    assert_eq!(actions.recv_timeout(TIMEOUT).unwrap(), Command::Show);
    let menu = Proxy::new(&bus, name.as_str(), "/MenuBar", "com.canonical.dbusmenu").unwrap();
    let entries: Vec<(i32, HashMap<String, OwnedValue>)> = menu
        .call("GetGroupProperties", &(Vec::<i32>::new(), vec!["label"]))
        .unwrap();
    for (label, action) in menu_labels(Language::Spanish).into_iter().zip([
        Command::Show,
        Command::Summary,
        Command::Settings,
        Command::Quit,
    ]) {
        let (id, _) = entries
            .iter()
            .find(|(_, props)| {
                props.get("label").and_then(|v| <&str>::try_from(v).ok()) == Some(label)
            })
            .expect("localized tray action");
        menu.call::<_, _, ()>("Event", &(*id, "clicked", Value::from(0i32), 0u32))
            .unwrap();
        assert_eq!(actions.recv_timeout(TIMEOUT).unwrap(), action);
    }
    tray.update(MeterIcon::Gpu, Readings::default(), Language::English)
        .unwrap();
    wait_until("post-registration update", || {
        item.get_property::<String>("Title").unwrap() == "TaskManager · GPU —"
    });
    bus.release_name(WATCHER).unwrap();
    wait_until("watcher exit", || tray.failure().is_some());
    assert!(!tray.ready());
    assert_eq!(closing(true, tray.ready()), Close::Minimize);
    let absent = Tray::new(MeterIcon::Cpu, reading(7), Language::English).unwrap();
    wait_until("missing watcher", || absent.failure().is_some());
    assert!(!absent.ready());
}
