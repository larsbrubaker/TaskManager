//! On-demand platform reports. Each request owns its reply channel so
//! changing pages can never deliver an old report to a new view.
pub mod apps;
pub mod sockets;
use std::sync::mpsc::Sender;

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Eq, PartialEq)]
pub enum Request {
    Startup,
    Services,
    Connections,
    Applications,
    Drivers,
    Volumes,
    Downloads,
    Sessions,
}

/// Optional driver facts in report row order. Missing readings stay unknown.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct DriverInfo {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub module: Option<LoadedModule>,
    pub wired: Option<u64>,
    pub vendor: String,
    pub third_party: Option<bool>,
    pub extension: bool,
    pub path: Option<String>,
}

/// Snapshot-local metadata. Indices have no meaning across refreshes.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct LoadedModule {
    pub index: u32,
    pub references: Option<u32>,
    pub image_size: Option<u64>,
    pub uuid: Option<String>,
    /// None means unreported. An empty list means no linked modules.
    pub linked: Option<Vec<u32>>,
}

pub type Row = [String; 4];
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct StartupItem {
    pub enabled: bool,
    pub editable: bool,
    /// Native confirmation token. Never write this to a trace.
    #[serde(skip)]
    pub revision: [u8; 32],
}

/// Recheck the entire displayed definition and previous state before writing.
pub struct StartupChange {
    pub revision: [u8; 32],
    pub row: Row,
    pub enabled: bool,
}
impl StartupChange {
    pub fn matches(&self, report: &Report) -> bool {
        report.rows.contains(&self.row)
            && report.startup.get(&self.row[3]).is_some_and(|s| {
                s.editable && s.enabled != self.enabled && s.revision == self.revision
            })
    }
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct ServiceInfo {
    pub description: String,
    /// Only a live, controllable service has an identity token.
    #[serde(skip)]
    pub revision: Option<[u8; 32]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServiceAction {
    Start,
    Stop,
    Restart,
}
impl ServiceAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Start => "Start",
            Self::Stop => "Stop",
            Self::Restart => "Restart",
        }
    }
    pub fn available(state: &str) -> &'static [Self] {
        match state {
            "Running" => &[Self::Stop, Self::Restart],
            "Idle" | "Stopped" | "dead" | "failed" => &[Self::Start],
            _ => &[],
        }
    }
}

#[derive(Clone)]
pub struct ServiceChange {
    pub row: Row,
    pub action: ServiceAction,
    pub revision: [u8; 32],
}
impl ServiceChange {
    /// A PID, state or definition change invalidates the confirmation.
    pub fn verified_index(&self, report: &Report) -> Option<usize> {
        let mut matches = report
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| same_service(r, &self.row));
        let (i, row) = matches.next()?;
        (matches.next().is_none()
            && row == &self.row
            && ServiceAction::available(&row[1]).contains(&self.action)
            && report.services.get(i)?.revision == Some(self.revision))
        .then_some(i)
    }
}
pub fn same_service(a: &Row, b: &Row) -> bool {
    a[0] == b[0] && a[3] == b[3]
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartupSource {
    Registry,
    Folder,
    Other,
    LogonTask,
    PackagedApp,
}

impl StartupSource {
    pub const ALL: [Self; 5] = [
        Self::Registry,
        Self::Folder,
        Self::Other,
        Self::LogonTask,
        Self::PackagedApp,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Registry => "Registry",
            Self::Folder => "Startup folder",
            Self::LogonTask => "Logon tasks",
            Self::PackagedApp => "MSIX / AppX",
            Self::Other => "Other",
        }
    }
}

pub type Reply = Sender<Result<Report, String>>;
#[derive(serde::Serialize, serde::Deserialize, Clone, Default)]
pub struct Report {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sockets: Vec<sockets::Info>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub drivers: Vec<DriverInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_utc: Option<u64>,
    #[serde(default)]
    pub scan: Option<super::disk::Summary>,
    pub rows: Vec<Row>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub apps: Vec<apps::Application>,
    /// Optional metadata in report row order. Older traces have no descriptions.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub services: Vec<ServiceInfo>,
    #[serde(default, skip_serializing_if = "std::collections::HashMap::is_empty")]
    pub startup: std::collections::HashMap<String, StartupItem>,
    /// Windows registrations may lack enablement data. Preserve their source
    /// categories in replay even when opened on a different platform.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub startup_sources: Option<Vec<StartupSource>>,
    /// Startup folder paths matched to a Windows command by registration
    /// name. Keys are original report indices, before filtering or sorting.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub startup_files: std::collections::BTreeMap<usize, String>,
    /// Trigger counts for read-only Windows logon tasks with additional
    /// triggers. Keys refer to the original report, before sort or filter.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub startup_triggers: std::collections::BTreeMap<usize, u32>,
    /// Counts for these sources are lower bounds. Keep this separate from
    /// the transient status message, which refresh and replay can replace.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub incomplete_startup_sources: Vec<StartupSource>,
    pub note: String,
    pub file_sizes: Vec<u64>,
    /// Used and total bytes for capacity bars, keyed by the mount point.
    pub capacity: std::collections::HashMap<String, (u64, u64)>,
}

impl Report {
    pub fn startup_incomplete(&self, source: StartupSource) -> bool {
        // Older recordings only had a status line, prefixed on playback.
        self.incomplete_startup_sources.contains(&source)
            || match source {
                StartupSource::PackagedApp => self
                    .note
                    .ends_with("Some packaged startup entries could not be read."),
                StartupSource::LogonTask => self
                    .note
                    .ends_with("Logon tasks unavailable. Other entries use Windows Settings."),
                _ => false,
            }
    }

    /// Match the display-only fields of a saved trace at capture time.
    /// Retaining every refresh's native icons would otherwise pin 56 KiB
    /// per application until the recording is discarded.
    pub(crate) fn for_recording(&self) -> Self {
        let mut copy = self.clone();
        for app in &mut copy.apps {
            app.icon = None;
            app.windows_installer = false;
            app.revision = None;
            for item in app.related.iter_mut().flatten() {
                item.revision = [0; 32];
            }
        }
        for service in &mut copy.services {
            service.revision = None;
        }
        for item in copy.startup.values_mut() {
            item.revision = [0; 32];
        }
        copy
    }
}

impl Request {
    pub fn columns(self) -> [&'static str; 4] {
        match self {
            Self::Startup => ["State", "Name", "Source", "Command"],
            Self::Services => ["Service", "State", "Description", "Manager"],
            Self::Connections => ["Application", "Protocol", "State", "Endpoints"],
            Self::Applications => ["Application", "Version", "Source", "Location"],
            Self::Drivers => ["Driver", "State", "Version", "Identifier"],
            Self::Volumes => ["Volume", "Used", "Free", "Mount point"],
            Self::Sessions => ["User", "Status", "Terminal", "Sign-in"],
            Self::Downloads => ["Largest files", "Size", "Type", "Location"],
        }
    }
}

pub(super) fn sample(request: Request) -> Report {
    use Request::*;
    let entries = match request {
        Startup => vec![
            [
                "Cloud Sync",
                "User",
                "/Applications/Cloud Sync.app/Contents/MacOS/Cloud Sync",
                "~/Library/LaunchAgents/cloud.sync.plist",
            ],
            [
                "Audio Helper",
                "System",
                "/Library/Audio/Audio Helper",
                "/Library/LaunchDaemons/audio.plist",
            ],
            [
                "Calendar",
                "User",
                "/Applications/Calendar.app/Contents/MacOS/Calendar",
                "~/Library/LaunchAgents/calendar.plist",
            ],
        ],
        Services => vec![
            ["Calendar Agent", "Running", "424", "launchd"],
            ["Cloud Sync", "Running", "810", "launchd"],
            ["Print Monitor", "Idle", "—", "launchd"],
            ["Update Agent", "Idle", "—", "launchd"],
        ],
        Connections => vec![
            [
                "Web Browser · 27105",
                "TCP",
                "Established",
                "192.168.1.42:52190 -> 192.0.2.15:443",
            ],
            [
                "Chat · 189",
                "TCP",
                "Established",
                "192.168.1.42:52311 -> 198.51.100.3:443",
            ],
            ["Audio Helper · 804", "TCP", "Listen", "127.0.0.1:5080"],
            ["Discovery · 325", "UDP", "Bound", "*:5353"],
            [
                "Web Browser · 27105",
                "TCP",
                "Established",
                "[fd00::42]:52312 -> [2606:4700:4700::1111]:443",
            ],
            [
                "Media Server · 413",
                "UNIX",
                "Stream",
                "/tmp/example-media.sock",
            ],
        ],
        Applications => vec![
            [
                "Calendar",
                "3.2",
                "System",
                "/System/Applications/Calendar.app",
            ],
            [
                "Code Editor",
                "1.86",
                "Shared",
                "/Applications/Code Editor.app",
            ],
            [
                "Web Browser",
                "121.4",
                "Shared",
                "/Applications/Web Browser.app",
            ],
            ["Chat", "7.1", "User", "~/Applications/Chat.app"],
        ],
        Drivers => vec![
            ["Audio Controller", "Loaded", "2.1", "demo.audio"],
            ["Graphics Accelerator", "Loaded", "4.3", "demo.graphics"],
            ["Wireless Network", "Loaded", "3.0", "demo.wireless"],
            ["USB Storage", "Loaded", "2.7", "demo.usb"],
            ["Pen Tablet", "Not loaded", "5.2", "demo.tablet"],
            ["Virtual Display", "Not loaded", "1.9", "demo.display"],
        ],
        Volumes => vec![
            ["Macintosh HD", "", "", "/"],
            ["Archive", "", "", "/Volumes/Archive"],
        ],
        Sessions => vec![
            ["demo", "Signed in", "console", "09:12"],
            ["demo", "Signed in", "ttys001", "09:26"],
        ],
        Downloads => vec![
            ["Studio.mov", "4.8 GB", "mov", "~/Downloads/Studio.mov"],
            ["Archive.zip", "1.2 GB", "zip", "~/Downloads/Archive.zip"],
            [
                "Panorama.tiff",
                "282 MB",
                "tiff",
                "~/Downloads/Panorama.tiff",
            ],
            ["Manual.pdf", "14 MB", "pdf", "~/Downloads/Manual.pdf"],
        ],
    };
    let mut report = Report {
        apps: if request == Applications {
            apps::demo()
        } else {
            vec![]
        },
        sockets: vec![],
        drivers: Vec::new(),
        updated_utc: None,
        services: Vec::new(),
        startup: Default::default(),
        startup_sources: None,
        startup_files: Default::default(),
        startup_triggers: Default::default(),
        incomplete_startup_sources: Vec::new(),
        scan: None,
        file_sizes: if request == Downloads {
            vec![4_800_000_000, 1_200_000_000, 282_000_000, 14_000_000]
        } else {
            vec![]
        },
        rows: entries.into_iter().map(|r| r.map(String::from)).collect(),
        note: "Simulated inventory".into(),
        capacity: if request == Volumes {
            [
                ("/".into(), (342_000_000_000, 1_000_555_581_440)),
                (
                    "/Volumes/Archive".into(),
                    (120_000_000_000, 1_000_000_000_000),
                ),
            ]
            .into()
        } else {
            Default::default()
        },
    };
    if request == Connections {
        report.updated_utc = Some(1797100800);
        report.sockets = ["IPv4", "IPv4", "IPv4", "IPv4", "IPv6", "Unix"]
            .into_iter()
            .enumerate()
            .map(|(i, family)| sockets::Info {
                family: family.into(),
                user: if i == 3 { "system" } else { "demo" }.into(),
                descriptor: (i + 4).to_string(),
            })
            .collect();
    }
    if request == Drivers {
        report.updated_utc = Some(1797100800);
        report.drivers = [
            "Sonora",
            "System",
            "System",
            "System",
            "Ink Studio",
            "System",
        ]
        .into_iter()
        .enumerate()
        .map(|(i, vendor)| DriverInfo {
            module: [7, 9, 12, 3].get(i).map(|&index| LoadedModule {
                index,
                references: Some(u32::from(index == 3)),
                image_size: Some([768, 5632, 1024, 384][i] * 1024),
                linked: Some(if index == 7 { vec![3] } else { vec![] }),
                uuid: None,
            }),
            wired: [512, 4096, 768, 256].get(i).map(|n| n * 1024u64),
            vendor: vendor.into(),
            third_party: Some(vendor != "System"),
            extension: matches!(i, 0 | 1 | 2 | 4),
            path: None,
        })
        .collect();
    }
    if request == Services {
        report.services = [
            "Calendar notifications",
            "Synchronize files",
            "Print queue monitor",
            "Check for software updates",
        ]
        .into_iter()
        .enumerate()
        .map(|(i, name)| ServiceInfo {
            description: name.into(),
            revision: Some([i as u8; 32]),
        })
        .collect();
    }
    if request == Startup {
        for row in &report.rows {
            report.startup.insert(
                row[3].clone(),
                StartupItem {
                    enabled: row[0] != "Calendar",
                    editable: true,
                    revision: [0; 32],
                },
            );
        }
    }
    for (i, row) in report.rows.iter_mut().enumerate() {
        if let Some(&size) = report.file_sizes.get(i) {
            row[1] = crate::format::format_bytes(size);
        }
        if let Some(&(used, total)) = report.capacity.get(&row[3]) {
            row[1] = crate::format::format_bytes(used);
            row[2] = crate::format::format_bytes(total - used);
        }
    }
    if request == Downloads {
        let mut summary = super::disk::Summary {
            root: "~/Downloads".into(),
            ..Default::default()
        };
        for (row, size) in report.rows.iter().zip(&report.file_sizes) {
            summary.add(&row[2], *size);
        }
        summary.direct = summary.bytes;
        report.scan = Some(summary);
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn demo_capacity_matches_machine_and_formatted_values() {
        let disk = sample(Request::Volumes);
        let (used, total) = disk.capacity["/"];
        assert_eq!(total, 1_000_555_581_440);
        assert_eq!(disk.rows[0][1], crate::format::format_bytes(used));
        assert_eq!(disk.rows[0][2], crate::format::format_bytes(total - used));
    }
}
