//! One wildcard PDH query samples all physical disks. Disk Space retains
//! its independent volume list. No raw disk read or write access required.
use super::pdh::Query;
use std::{
    mem::offset_of,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::{null, null_mut},
    time::Duration,
};
use taskmanager_core::{
    platform::parse::physical_disk::{has_mount, Counters},
    telemetry::{DiskInfo, DiskKind, DiskSample},
    Reading,
};
use windows_sys::Win32::{
    Foundation::INVALID_HANDLE_VALUE,
    Storage::FileSystem::{
        BusTypeFileBackedVirtual, BusTypeVirtual, CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE,
        OPEN_EXISTING,
    },
    System::{Ioctl::*, IO::DeviceIoControl},
};

const PATHS: [&str; 10] = [
    r"\PhysicalDisk(*)\Disk Read Bytes/sec",
    r"\PhysicalDisk(*)\Disk Write Bytes/sec",
    r"\PhysicalDisk(*)\Disk Reads/sec",
    r"\PhysicalDisk(*)\Disk Writes/sec",
    r"\PhysicalDisk(*)\% Idle Time",
    r"\PhysicalDisk(*)\Avg. Disk sec/Transfer",
    r"\PhysicalDisk(*)\Avg. Disk sec/Read",
    r"\PhysicalDisk(*)\Avg. Disk sec/Write",
    r"\PhysicalDisk(*)\Avg. Disk Queue Length",
    r"\PhysicalDisk(*)\Current Disk Queue Length",
];

#[derive(Default)]
pub(crate) struct Sampler {
    query: Option<Query<10>>,
    instances: Vec<(String, String)>,
}

fn totals(q: &Query<10>) -> Counters {
    Counters {
        // The raw queue length is instantaneous, even on the first collection.
        in_flight: q.totals(9).into_iter().collect(),
        totals: std::array::from_fn(|i| q.totals(i).into_iter().collect()),
        ..Default::default()
    }
}

impl Sampler {
    pub(crate) fn discover(&mut self, disks: &mut Vec<DiskInfo>) {
        // On a failed refresh both inventory and samples must switch back
        // to mounted volumes. Never pair new volume IDs with stale counters.
        if !self.refresh(disks) {
            *self = Self::default();
        }
    }

    fn refresh(&mut self, disks: &mut Vec<DiskInfo>) -> bool {
        // Refresh inventory with a separate probe so a periodic refresh
        // cannot shorten the current sampling interval.
        let Some(mut probe) = Query::new(PATHS) else {
            return false;
        };
        probe.collect();
        if !probe.primed() {
            return false;
        }
        let instances = totals(&probe).instances();
        if instances.is_empty() {
            return false;
        }
        let system = std::env::var("SystemDrive").ok();
        let mut inventory = Vec::new();
        self.instances.clear();
        for (number, name) in instances {
            let id = format!("PhysicalDrive{number}");
            let mut disk = DiskInfo {
                id: id.clone(),
                name: format!("Disk {name}"),
                model: Reading::Unavailable,
                kind: DiskKind::Unknown,
                capacity: Reading::Unavailable,
                block_bytes: None,
                is_system: system.as_ref().is_some_and(|drive| has_mount(&name, drive)),
            };
            describe(&mut disk);
            self.instances.push((id, name));
            inventory.push(disk);
        }
        self.query.get_or_insert(probe);
        *disks = inventory;
        true
    }

    pub(crate) fn sample(&mut self, elapsed: Option<Duration>) -> Option<Vec<DiskSample>> {
        let query = self.query.as_mut()?;
        let ready = query.collect();
        let mut data = Counters::default();
        if query.primed() {
            data = totals(query);
            if ready && elapsed.is_some_and(|dt| !dt.is_zero()) {
                data.rates = std::array::from_fn(|i| query.rows(i).into_iter().collect());
            }
        }
        Some(
            self.instances
                .iter()
                .map(|(id, name)| data.sample(id.clone(), name))
                .collect(),
        )
    }
}

fn describe(disk: &mut DiskInfo) {
    let path: Vec<_> = format!(r"\\.\{}", disk.id)
        .encode_utf16()
        .chain([0])
        .collect();
    // SAFETY: terminated device path. Zero desired access, no template or security attributes.
    let raw = unsafe {
        CreateFileW(
            path.as_ptr(),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            null(),
            OPEN_EXISTING,
            0,
            null_mut(),
        )
    };
    if raw == INVALID_HANDLE_VALUE {
        return;
    }
    // SAFETY: successful CreateFileW transfers ownership to this scope.
    let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
    let mut buffer = [0u8; 4096];
    if let Some(bytes) = request(&handle, None, &mut buffer) {
        disk.block_bytes = field(bytes, offset_of!(DISK_GEOMETRY_EX, Geometry.BytesPerSector))
            .map(u32::from_le_bytes);
        disk.capacity = field(bytes, offset_of!(DISK_GEOMETRY_EX, DiskSize))
            .map(i64::from_le_bytes)
            .filter(|n| *n > 0)
            .map(|n| n as u64)
            .into();
    }
    if let Some(bytes) = request(&handle, Some(StorageDeviceProperty), &mut buffer) {
        disk.model = field(
            bytes,
            offset_of!(STORAGE_DEVICE_DESCRIPTOR, ProductIdOffset),
        )
        .map(u32::from_le_bytes)
        .filter(|n| *n > 0)
        .and_then(|offset| bytes.get(offset as usize..))
        .and_then(|s| s.iter().position(|b| *b == 0).map(|end| &s[..end]))
        .and_then(|s| std::str::from_utf8(s).ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .into();
        let bus =
            field(bytes, offset_of!(STORAGE_DEVICE_DESCRIPTOR, BusType)).map(i32::from_le_bytes);
        if bus == Some(BusTypeVirtual) || bus == Some(BusTypeFileBackedVirtual) {
            disk.kind = DiskKind::Virtual;
            return;
        }
    }
    if let Some(bytes) = request(&handle, Some(StorageDeviceSeekPenaltyProperty), &mut buffer) {
        disk.kind = match bytes.get(offset_of!(
            DEVICE_SEEK_PENALTY_DESCRIPTOR,
            IncursSeekPenalty
        )) {
            Some(1) => DiskKind::Hdd,
            Some(0) => DiskKind::Ssd,
            _ => DiskKind::Unknown,
        }
    }
}

fn field<const N: usize>(bytes: &[u8], offset: usize) -> Option<[u8; N]> {
    bytes.get(offset..offset + N)?.try_into().ok()
}

fn request<'a>(
    handle: &OwnedHandle,
    property: Option<STORAGE_PROPERTY_ID>,
    output: &'a mut [u8; 4096],
) -> Option<&'a [u8]> {
    let query = STORAGE_PROPERTY_QUERY {
        PropertyId: property.unwrap_or_default(),
        QueryType: PropertyStandardQuery,
        ..Default::default()
    };
    let (code, input, len) = if property.is_some() {
        (
            IOCTL_STORAGE_QUERY_PROPERTY,
            (&raw const query).cast(),
            size_of::<STORAGE_PROPERTY_QUERY>() as u32,
        )
    } else {
        (IOCTL_DISK_GET_DRIVE_GEOMETRY_EX, null(), 0)
    };
    let mut used = 0;
    // SAFETY: synchronous call on a live handle. Optional input and output
    // span the supplied lengths. Only returned bytes are parsed, without casts.
    if unsafe {
        DeviceIoControl(
            handle.as_raw_handle(),
            code,
            input,
            len,
            output.as_mut_ptr().cast(),
            output.len() as u32,
            &mut used,
            null_mut(),
        )
    } == 0
    {
        return None;
    }
    output.get(..used as usize)
}
