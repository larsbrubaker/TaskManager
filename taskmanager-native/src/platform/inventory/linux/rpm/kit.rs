//! PackageKit 1.x system service. Subscribe before starting each transaction.
//! Resolve installed IDs and simulate only. Never start a modifying transaction.
use super::{Events, Request, DECLINED};
use futures_lite::{future, StreamExt};
use std::time::Duration;
use zbus::{zvariant::OwnedObjectPath, Connection, Proxy};

const SERVICE: &str = "org.freedesktop.PackageKit";
const PATH: &str = "/org/freedesktop/PackageKit";
const INTERFACE: &str = "org.freedesktop.PackageKit.Transaction";
const UNKNOWN: &str = "Package removal could not be verified";

async fn manager(connection: &Connection) -> Result<Proxy<'_>, String> {
    let pk = Proxy::new(connection, SERVICE, PATH, SERVICE)
        .await
        .map_err(|_| DECLINED)?;
    let major: u32 = pk
        .get_property("VersionMajor")
        .await
        .map_err(|_| DECLINED)?;
    let backend: String = pk.get_property("BackendName").await.map_err(|_| DECLINED)?;
    if major != 1 || !matches!(backend.as_str(), "dnf" | "dnf5" | "zypp") {
        return Err(DECLINED.into());
    }
    Ok(pk)
}

pub(super) fn available() -> bool {
    future::block_on(future::or(
        async {
            let Ok(bus) = Connection::system().await else {
                return false;
            };
            let supported = manager(&bus).await.is_ok();
            supported
        },
        async {
            async_io::Timer::after(Duration::from_secs(4)).await;
            false
        },
    ))
}

pub(super) fn transaction(request: Request<'_>) -> Result<Events, String> {
    future::block_on(future::or(run(request), async {
        async_io::Timer::after(Duration::from_secs(180)).await;
        Err(UNKNOWN.into())
    }))
}

async fn run(request: Request<'_>) -> Result<Events, String> {
    let conn = Connection::system().await.map_err(|_| DECLINED)?;
    let pk = manager(&conn).await?;
    let path: OwnedObjectPath = pk
        .call("CreateTransaction", &())
        .await
        .map_err(|_| DECLINED)?;
    let tx = Proxy::new(&conn, SERVICE, path, INTERFACE)
        .await
        .map_err(|_| DECLINED)?;
    let mut signals = tx.receive_all_signals().await.map_err(|_| DECLINED)?;
    // PackageKit 1.x FilterEnum::Installed and TransactionFlagEnum::Simulate
    // are bit indices. DNF requires allow_deps for simulations. Inspect
    // every returned action before considering a single-package RPM erase.
    let started: zbus::Result<()> = match request {
        Request::Resolve(name) => tx.call("Resolve", &(1u64 << 2, vec![name])).await,
        Request::Simulate(id) => {
            tx.call("RemovePackages", &(1u64 << 2, vec![id], true, false))
                .await
        }
        Request::Remove(..) => return Err(DECLINED.into()),
    };
    started.map_err(|_| DECLINED)?;
    let mut events = Vec::new();
    let mut failed = false;
    while let Some(message) = signals.next().await {
        let body = message.body();
        match message.header().member().map(|m| m.as_str()) {
            Some("Package") => {
                let (info, id, _): (u32, String, String) =
                    body.deserialize().map_err(|_| UNKNOWN)?;
                events.push((info, id));
            }
            Some("Packages") => {
                let (rows,): (Vec<(u32, String, String)>,) =
                    body.deserialize().map_err(|_| UNKNOWN)?;
                events.extend(rows.into_iter().map(|(info, id, _)| (info, id)));
            }
            Some("ErrorCode") => failed = true,
            Some("Finished") => {
                let (exit, _): (u32, u32) = body.deserialize().map_err(|_| UNKNOWN)?;
                return match exit {
                    1 if !failed => Ok(events),
                    3 => Err("Uninstall cancelled".into()),
                    _ => Err(DECLINED.into()),
                };
            }
            Some("Destroy") => break,
            _ => {}
        }
    }
    Err(UNKNOWN.into())
}

#[cfg(test)]
mod tests;
