//! Read SMC power, temperature and cooling channels on the sampling worker.
//! PSTR is independent of charging, CPU energy estimates and battery capacity.
//! This optional interface may be absent or denied on a particular Mac.
use super::registry::Object;
use objc2_io_kit::{io_connect_t, IOConnectCallStructMethod, IOServiceClose, IOServiceOpen};
use std::time::{Duration, Instant};
use taskmanager_core::{
    platform::parse::power::{die_celsius, fan_rpm, system_watts},
    telemetry::{SensorInfo, SensorKind, SensorSample},
    Snapshot,
};

// AppleSMC user client selector 2. All reserved fields and ABI padding
// are explicit so no uninitialized bytes cross the interface.
#[repr(C)]
#[derive(Default)]
struct Message {
    key: u32,
    version_and_limits: [u8; 24],
    size: u32,
    kind: u32,
    attributes: [u8; 4],
    result: u8,
    status: u8,
    command: u8,
    reserved: u8,
    index: u32,
    bytes: [u8; 32],
}
const _: () = assert!(size_of::<Message>() == 80);
struct Connection(io_connect_t);
impl Drop for Connection {
    fn drop(&mut self) {
        IOServiceClose(self.0);
    }
}
impl Object {
    fn open_smc(&self) -> Option<Connection> {
        let mut handle = 0;
        // SAFETY: the matched service remains live and handle is writable.
        let status = unsafe { IOServiceOpen(self.service(), super::task_port(), 0, &mut handle) };
        (status == 0 && handle != 0).then(|| Connection(handle))
    }
}
impl Connection {
    fn call(&self, request: Message) -> Option<Message> {
        let mut reply = Message::default();
        let mut len = size_of::<Message>();
        // SAFETY: a live connection and two disjoint, initialized fixed-size
        // buffers. The synchronous call cannot retain either pointer.
        let status = unsafe {
            IOConnectCallStructMethod(
                self.0,
                2,
                (&raw const request).cast(),
                size_of::<Message>(),
                (&raw mut reply).cast(),
                &mut len,
            )
        };
        (status == 0 && len == size_of::<Message>() && reply.result == 0 && reply.status == 0)
            .then_some(reply)
    }
}

type Key = [u8; 4];
struct Channel {
    key: Key,
    kind: Key,
    size: u32,
}
impl Connection {
    fn channel(&self, key: Key) -> Option<Channel> {
        const READ_INFO: u8 = 9;
        let info = self.call(Message {
            key: u32::from_be_bytes(key),
            command: READ_INFO,
            ..Default::default()
        })?;
        (1..=32).contains(&info.size).then_some(Channel {
            key,
            kind: info.kind.to_be_bytes(),
            size: info.size,
        })
    }
    fn read(&self, ch: &Channel) -> Option<Message> {
        const READ_BYTES: u8 = 5;
        self.call(Message {
            key: u32::from_be_bytes(ch.key),
            command: READ_BYTES,
            size: ch.size,
            ..Default::default()
        })
    }
    // Enumerate once at discovery. Only request sensor metadata for die
    // temperature keys. No per-core numbering is assumed across chip models.
    fn dies(&self) -> [Vec<Channel>; 2] {
        const READ_INDEX: u8 = 8;
        let mut groups = [Vec::new(), Vec::new()];
        let count = self
            .channel(*b"#KEY")
            .filter(|ch| ch.size == 4)
            .and_then(|ch| self.read(&ch))
            .and_then(|m| m.bytes[..4].try_into().ok())
            .map(u32::from_be_bytes)
            .unwrap_or(0);
        for index in 0..count.min(16384) {
            let Some(row) = self.call(Message {
                command: READ_INDEX,
                index,
                ..Default::default()
            }) else {
                continue;
            };
            let key = row.key.to_be_bytes();
            let group = match &key[..2] {
                b"Tp" => 0,
                b"Tg" => 1,
                _ => continue,
            };
            if let Some(ch) = self.channel(key) {
                if matches!((&ch.kind, ch.size), (b"flt ", 4) | (b"sp78", 2)) {
                    groups[group].push(ch);
                }
            }
        }
        groups
    }
}

struct Probe {
    info: SensorInfo,
    channels: Vec<Channel>,
}

struct Meter {
    connection: Connection,
    power: Option<Channel>,
    probes: Vec<Probe>,
}
impl Meter {
    fn open() -> Option<Self> {
        let connection = Object::services(c"AppleSMC").next()?.open_smc()?;
        let power = connection.channel(*b"PSTR");
        let mut probes = Vec::new();
        for ((id, name), channels) in [
            ("cpu/smc-hotspot", "CPU hotspot"),
            ("gpu/smc-hotspot", "GPU hotspot"),
        ]
        .into_iter()
        .zip(connection.dies())
        {
            if !channels.is_empty() {
                probes.push(Probe {
                    info: SensorInfo {
                        id: id.into(),
                        name: name.into(),
                        kind: SensorKind::Temperature,
                    },
                    channels,
                });
            }
        }
        let fans = connection
            .channel(*b"FNum")
            .filter(|ch| ch.size == 1 && ch.kind == *b"ui8 ")
            .and_then(|ch| connection.read(&ch))
            .map_or(0, |m| m.bytes[0]);
        for n in 0..fans.min(10) {
            let Some(ch) = connection.channel([b'F', b'0' + n, b'A', b'c']) else {
                continue;
            };
            if matches!((&ch.kind, ch.size), (b"flt ", 4) | (b"fpe2", 2)) {
                probes.push(Probe {
                    info: SensorInfo {
                        id: format!("system/fan-{n}"),
                        name: format!("Fan {}", n + 1),
                        kind: SensorKind::Fan,
                    },
                    channels: vec![ch],
                });
            }
        }
        (power.is_some() || !probes.is_empty()).then_some(Self {
            connection,
            power,
            probes,
        })
    }
    fn sample(&self, snapshot: &mut Snapshot) -> bool {
        let mut connected = false;
        let mut read = |ch: &Channel, decode: fn(Key, &[u8]) -> Option<f32>| {
            let reply = self.connection.read(ch)?;
            connected = true;
            decode(ch.kind, &reply.bytes[..ch.size as usize])
        };
        snapshot.power.system_w = self
            .power
            .as_ref()
            .and_then(|ch| read(ch, system_watts))
            .into();
        for probe in &self.probes {
            let kind = probe.info.kind;
            let value = probe
                .channels
                .iter()
                .filter_map(|ch| {
                    read(
                        ch,
                        if kind == SensorKind::Fan {
                            fan_rpm
                        } else {
                            die_celsius
                        },
                    )
                })
                .reduce(f32::max)
                .into();
            if probe.info.id == "cpu/smc-hotspot" {
                snapshot.cpu.temperature_c = value;
            }
            snapshot.sensors.push(SensorSample {
                id: probe.info.id.clone(),
                kind,
                value,
            });
        }
        connected
    }
}

#[derive(Default)]
pub(crate) struct Sampler {
    meter: Option<Meter>,
    retry: Option<Instant>,
}
impl Sampler {
    pub(crate) fn discover(&mut self, sensors: &mut Vec<SensorInfo>) {
        self.meter = Meter::open();
        self.retry = None;
        if let Some(m) = &self.meter {
            sensors.splice(0..0, m.probes.iter().map(|p| p.info.clone()));
        } else {
            self.retry = Some(Instant::now() + Duration::from_secs(60));
        }
    }
    pub(crate) fn sample(&mut self, now: Instant, snapshot: &mut Snapshot) {
        if self.retry.is_some_and(|at| now < at) {
            return;
        }
        if self.meter.is_none() {
            self.meter = Meter::open();
        }
        if self.meter.as_ref().is_some_and(|m| m.sample(snapshot)) {
            return;
        }
        // Retry a disconnected handle after sleep without polling restricted
        // or unsupported hosts at the sampling rate.
        self.meter = None;
        self.retry = Some(now + Duration::from_secs(60));
    }
}
