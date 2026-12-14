//! Drive the PackageKit client on a private bus, including signals sent
//! before the method returns. The opt-in Fedora test uses a real backend and stops before authorization.
use super::*;
use zbus::object_server::SignalEmitter;

const TX: &str = "/org/freedesktop/PackageKit/transactions/fixture";
const ID: &str = "fixture;2:1.2-3;noarch;installed:fixture";

struct Manager;
#[zbus::interface(name = "org.freedesktop.PackageKit")]
impl Manager {
    #[zbus(property)]
    fn version_major(&self) -> u32 {
        1
    }
    #[zbus(property)]
    fn backend_name(&self) -> &str {
        "dnf"
    }
    fn create_transaction(&self) -> OwnedObjectPath {
        OwnedObjectPath::try_from(TX).unwrap()
    }
}

struct Transaction;
#[zbus::interface(name = "org.freedesktop.PackageKit.Transaction")]
impl Transaction {
    async fn resolve(
        &self,
        filter: u64,
        names: Vec<String>,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> zbus::fdo::Result<()> {
        if filter != 4 || names.len() != 1 {
            return Err(zbus::fdo::Error::InvalidArgs(
                "expected installed filter".into(),
            ));
        }
        let mut exit = 1_u32;
        match names[0].as_str() {
            "fixture" => {
                emitter
                    .emit(INTERFACE, "Package", &(1u32, ID, "App"))
                    .await?
            }
            "failed" => {
                emitter
                    .emit(INTERFACE, "ErrorCode", &(1u32, "failed"))
                    .await?
            }
            "cancel" => exit = 3,
            "missing" => (),
            _ => return Err(zbus::fdo::Error::InvalidArgs("unexpected package".into())),
        }
        emitter.emit(INTERFACE, "Finished", &(exit, 0u32)).await?;
        Ok(())
    }

    async fn remove_packages(
        &self,
        flags: u64,
        ids: Vec<String>,
        allow_deps: bool,
        autoremove: bool,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> zbus::fdo::Result<()> {
        if flags != 4 || ids != [ID] || !allow_deps || autoremove {
            return Err(zbus::fdo::Error::InvalidArgs(
                "expected simulation only".into(),
            ));
        }
        let plan = vec![
            (13u32, ID, "App"),
            (13u32, "client;1-1;noarch;installed:fixture", "Client"),
        ];
        emitter.emit(INTERFACE, "Packages", &(plan,)).await?;
        emitter.emit(INTERFACE, "Finished", &(1u32, 0u32)).await?;
        Ok(())
    }
}

#[test]
fn packagekit_private_bus_reports_all_simulated_actions() {
    if std::env::var_os("TASKMANAGER_CHECK_KIT").is_none() {
        return;
    }
    let address = std::env::var("DBUS_SESSION_BUS_ADDRESS").unwrap();
    assert!(!address.is_empty());
    assert_eq!(std::env::var("DBUS_SYSTEM_BUS_ADDRESS").unwrap(), address);
    let bus = zbus::blocking::Connection::session().unwrap();
    bus.object_server().at(PATH, Manager).unwrap();
    bus.object_server().at(TX, Transaction).unwrap();
    bus.request_name(SERVICE).unwrap();
    assert!(available());
    assert_eq!(
        transaction(Request::Resolve("fixture")).unwrap(),
        [(1, ID.into())]
    );
    let plan = transaction(Request::Simulate(ID)).unwrap();
    assert_eq!(
        plan,
        [
            (13, ID.into()),
            (13, "client;1-1;noarch;installed:fixture".into())
        ]
    );
    assert!(transaction(Request::Resolve("missing")).unwrap().is_empty());
    assert_eq!(
        transaction(Request::Resolve("failed")).unwrap_err(),
        DECLINED
    );
    assert_eq!(
        transaction(Request::Resolve("cancel")).unwrap_err(),
        "Uninstall cancelled"
    );
}

/// Exercise the installed backend with the two launchers from the Fedora
/// fixture. Intercept the final request, before the authorization helper.
/// Resolve both owners again afterwards to prove neither package changed.
#[test]
fn packagekit_live_simulation_checks_dependents_without_erasing() {
    use super::super::{remove, Removal};
    use crate::platform::inventory::linux;
    if std::env::var("TASKMANAGER_CHECK_KIT_LIVE").as_deref() != Ok("1") {
        return;
    }
    let list = || linux::local(linux::Request::Applications);
    let report = list().unwrap();
    let choice = |name: &str| {
        let path = format!("/usr/share/applications/{name}.desktop");
        let i = report
            .rows
            .iter()
            .position(|row| row[3] == path)
            .expect("fixture launcher");
        assert_eq!(
            report.apps[i].package.as_deref(),
            Some(format!("{name}.noarch").as_str())
        );
        Removal {
            row: report.rows[i].clone(),
            revision: report.apps[i]
                .revision
                .expect("eligible RPM with live backend"),
            related: Vec::new(),
        }
    };
    let client = "tm-preview-client";
    let base = "tm-preview-base";
    for (name, expected) in [(client, vec![client]), (base, vec![base, client])] {
        let mut planned = Vec::new();
        let mut ready = false;
        let result = remove(choice(name), list, |request| {
            if let Request::Remove(package, version) = request {
                assert_eq!(package, "tm-preview-client.noarch");
                assert_eq!(version, "1.0-1");
                ready = true;
                return Err("Simulation complete".into());
            }
            let events = transaction(request)?;
            eprintln!("{request:?}: {events:?}");
            if matches!(request, Request::Simulate(_)) {
                for (info, id) in &events {
                    assert_eq!(info & 0xffff, 13);
                    planned.push(id.split(';').next().unwrap().to_string());
                }
            }
            Ok(events)
        });
        planned.sort();
        assert_eq!(planned, expected, "{name}: {:?}", result.as_ref().err());
        assert_eq!(ready, name == client);
        assert_eq!(
            result.err().as_deref(),
            Some(if ready {
                "Simulation complete"
            } else {
                super::super::DEPENDENTS
            })
        );
        let fresh = list().unwrap();
        for package in [base, client] {
            choice(package).verify(&fresh).unwrap();
        }
    }
}
