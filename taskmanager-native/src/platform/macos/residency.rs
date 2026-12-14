//! Optional IOReport CPU-complex and media voltage residency. Resolve only the API we use,
//! from the system library. Other Macs and restricted sessions can run
//! without the library, a matching channel or subscription permission.
use libloading::Library;
use objc2_core_foundation::{
    CFArray, CFDictionary, CFMutableDictionary, CFRetained, CFString, CFType,
};
use std::{
    collections::BTreeMap,
    ffi::c_void,
    ptr::{null, null_mut, NonNull},
};
use taskmanager_core::{
    platform::parse::residency::Residency,
    telemetry::{MachineInfo, SensorInfo, SensorKind, SensorSample},
};

type CopyGroup = unsafe extern "C" fn(&CFString, &CFString, u64, u64, u64) -> *mut CFDictionary;
type Subscribe = unsafe extern "C" fn(
    *const c_void,
    &CFMutableDictionary,
    *mut *mut CFDictionary,
    u64,
    *const c_void,
) -> *mut CFType;
type Sample = unsafe extern "C" fn(&CFType, &CFDictionary, *const c_void) -> *mut CFDictionary;
type Name = unsafe extern "C" fn(&CFDictionary) -> *const CFString;
type Count = unsafe extern "C" fn(&CFDictionary) -> i32;
type State = unsafe extern "C" fn(&CFDictionary, i32) -> *const CFString;
type Ticks = unsafe extern "C" fn(&CFDictionary, i32) -> i64;

#[derive(Clone, Copy)]
enum Group {
    Cpu,
    Media,
}

struct Report {
    group: Group,
    subscription: CFRetained<CFType>,
    channels: CFRetained<CFDictionary>,
    sample: Sample,
    name: Name,
    count: Count,
    state: State,
    ticks: Ticks,
    // Drop last, after all owned CF objects.
    _library: Library,
}

// SAFETY: the sampler exclusively owns the subscription and its immutable
// descriptor. No references escape a sample and calls are serialized by
// the single telemetry worker. There are no UI objects or callbacks.
unsafe impl Send for Report {}

impl Report {
    fn open(kind: Group, group: &str, subgroup: &str) -> Option<Self> {
        // SAFETY: absolute system path. The C signatures are those of
        // libIOReport. All reserved arguments are zero. Copy/Create rules
        // transfer ownership, including the subscribed channel descriptor.
        unsafe {
            let lib = Library::new("/usr/lib/libIOReport.dylib").ok()?;
            let copy = *lib.get::<CopyGroup>(b"IOReportCopyChannelsInGroup").ok()?;
            let subscribe = *lib.get::<Subscribe>(b"IOReportCreateSubscription").ok()?;
            let group = CFString::from_str(group);
            let subgroup = CFString::from_str(subgroup);
            let original = CFRetained::from_raw(NonNull::new(copy(&group, &subgroup, 0, 0, 0))?);
            let requested = CFMutableDictionary::new_copy(None, 0, Some(&original))?;
            let mut descriptor = null_mut();
            let sub = subscribe(null(), &requested, &mut descriptor, 0, null());
            let channels = NonNull::new(descriptor).map(|p| CFRetained::from_raw(p));
            let subscription = CFRetained::from_raw(NonNull::new(sub)?);
            Some(Self {
                group: kind,
                subscription,
                channels: channels?,
                sample: *lib.get(b"IOReportCreateSamples").ok()?,
                name: *lib.get(b"IOReportChannelGetChannelName").ok()?,
                count: *lib.get(b"IOReportStateGetCount").ok()?,
                state: *lib.get(b"IOReportStateGetNameForIndex").ok()?,
                ticks: *lib.get(b"IOReportStateGetResidency").ok()?,
                _library: lib,
            })
        }
    }

    fn read(&self) -> Option<BTreeMap<String, Residency>> {
        // SAFETY: subscription and its corresponding channels are live.
        // Samples own the array of channel dictionaries and state strings.
        let sample = unsafe {
            CFRetained::from_raw(NonNull::new((self.sample)(
                &self.subscription,
                &self.channels,
                null(),
            ))?)
        };
        // SAFETY: the IOReport property dictionary uses string keys and
        // CF values. Validate the array and each member before access.
        let dict: &CFDictionary<CFString, CFType> = unsafe { sample.cast_unchecked() };
        let value = dict.get(&CFString::from_str("IOReportChannels"))?;
        let array = value.downcast_ref::<CFArray>()?;
        // SAFETY: channel array elements are CF objects, owned by the sample.
        let rows: &CFArray<CFType> = unsafe { array.cast_unchecked() };
        let mut result = BTreeMap::new();
        for row in rows.iter() {
            let Some(channel) = row.downcast_ref::<CFDictionary>() else {
                continue;
            };
            // SAFETY: the channel comes from this subscription's state group.
            let Some(name) = (unsafe { (self.name)(channel).as_ref() }) else {
                continue;
            };
            let name = name.to_string();
            let wanted = match self.group {
                Group::Cpu => matches!(name.as_str(), "ECPU" | "PCPU"),
                Group::Media => taskmanager_core::telemetry::media_floor_name(&name).is_some(),
            };
            if !wanted {
                continue;
            }
            // SAFETY: only access indices within this channel's state count.
            let count = unsafe { (self.count)(channel) };
            if !(2..=128).contains(&count) {
                continue;
            }
            let states = (0..count)
                .map(|i| {
                    // SAFETY: copy the borrowed label while the sample is alive.
                    unsafe {
                        Some((
                            (self.state)(channel, i).as_ref()?.to_string(),
                            (self.ticks)(channel, i),
                        ))
                    }
                })
                .collect::<Option<Vec<_>>>();
            let Some(measurement) = states.and_then(|states| match self.group {
                Group::Cpu => Residency::parse(states),
                Group::Media => Residency::floor(states),
            }) else {
                continue;
            };
            // An ambiguous channel name cannot identify one specific block.
            if result.insert(name, measurement).is_some() {
                return None;
            }
        }
        Some(result)
    }
}

#[derive(Default)]
pub(crate) struct Sampler {
    cpu: Counters,
    media: Counters,
}
#[derive(Default)]
struct Counters {
    report: Option<Report>,
    channels: Vec<(String, String)>,
    previous: BTreeMap<String, Residency>,
}

impl Sampler {
    pub(crate) fn discover(&mut self, machine: &mut MachineInfo) {
        let media = self
            .media
            .discover(|| Report::open(Group::Media, "PMP", "SOC Floor"));
        let mut blocks = Vec::new();
        for key in media.into_keys() {
            let Some(name) = taskmanager_core::telemetry::media_floor_name(&key) else {
                continue;
            };
            let id = format!("media/floor/{key}");
            machine.sensors.push(SensorInfo {
                id: id.clone(),
                name: format!("{name} · {key}"),
                kind: SensorKind::Residency,
            });
            blocks.push((key, id));
        }
        self.media.configure(blocks);
        let found = self
            .cpu
            .discover(|| Report::open(Group::Cpu, "CPU Stats", "CPU Complex Performance States"));
        let classes = &machine.cpu.core_classes;
        let mut channels = Vec::new();
        for (key, choices) in [
            ("ECPU", &["Efficiency"][..]),
            ("PCPU", &["Performance", "Super"][..]),
        ] {
            let mut matching = classes
                .iter()
                .filter(|c| choices.contains(&c.name.as_str()));
            let Some(class) = matching.next() else {
                continue;
            };
            if matching.next().is_some() || !found.contains_key(key) {
                continue;
            }
            let id = format!("cpu/residency/{}", class.name);
            machine.sensors.push(SensorInfo {
                id: id.clone(),
                name: format!("{} cluster active", class.name),
                kind: SensorKind::Utilization,
            });
            channels.push((key.to_owned(), id));
        }
        self.cpu.configure(channels);
    }
    pub(crate) fn sample(&mut self, sensors: &mut Vec<SensorSample>) {
        self.cpu.sample(sensors, SensorKind::Utilization);
        self.media.sample(sensors, SensorKind::Residency);
    }
}

impl Counters {
    fn discover(&mut self, open: impl FnOnce() -> Option<Report>) -> BTreeMap<String, Residency> {
        if self.report.is_none() {
            self.report = open();
        }
        self.report
            .as_ref()
            .and_then(Report::read)
            .unwrap_or_default()
    }
    fn configure(&mut self, channels: Vec<(String, String)>) {
        if channels != self.channels {
            self.previous.clear();
            self.channels = channels;
        }
    }

    fn sample(&mut self, sensors: &mut Vec<SensorSample>, kind: SensorKind) {
        if self.channels.is_empty() {
            self.previous.clear();
            return;
        }
        let next = self
            .report
            .as_ref()
            .and_then(Report::read)
            .unwrap_or_default();
        for (key, id) in &self.channels {
            let value = next
                .get(key)
                .zip(self.previous.get(key))
                .and_then(|(now, old)| now.active_pct(old));
            sensors.push(SensorSample {
                id: id.clone(),
                kind,
                value: value.into(),
            });
        }
        self.previous = next;
    }
}
