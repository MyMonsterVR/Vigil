use std::collections::BTreeMap;

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::{
    BusTypeAta, BusTypeAtapi, BusTypeFileBackedVirtual, BusTypeMmc, BusTypeNvme, BusTypeRAID,
    BusTypeSas, BusTypeSata, BusTypeScsi, BusTypeSd, BusTypeSpaces, BusTypeUfs, BusTypeUsb,
    BusTypeVirtual, BusTypeiScsi, CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ,
    FILE_SHARE_WRITE, GetDiskFreeSpaceExW, OPEN_EXISTING, STORAGE_BUS_TYPE,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{
    DEVICE_SEEK_PENALTY_DESCRIPTOR, DISK_GEOMETRY_EX, IOCTL_DISK_GET_DRIVE_GEOMETRY_EX,
    IOCTL_STORAGE_QUERY_PROPERTY, PropertyStandardQuery, STORAGE_DEVICE_DESCRIPTOR,
    STORAGE_PROPERTY_ID, STORAGE_PROPERTY_QUERY, STORAGE_TEMPERATURE_DATA_DESCRIPTOR,
    StorageDeviceProperty, StorageDeviceSeekPenaltyProperty, StorageDeviceTemperatureProperty,
};
use windows::core::HSTRING;

use crate::counters::{Counter, Query};
use crate::handle::Handle;
use crate::model::DiskUse;
use crate::registry;

const SPACE_EVERY: u32 = 10;
const MEMORY_KEY: &str = "SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Memory Management";

struct Drive {
    name: String,
    size: u64,
    kind: Option<String>,
    formatted: u64,
    free: u64,
    age: u32,
    handle: Option<Handle>,
}

impl Drive {
    fn measure(&mut self, letters: &str) {
        if self.age.is_multiple_of(SPACE_EVERY) {
            (self.formatted, self.free) = letters
                .split_whitespace()
                .filter_map(space)
                .fold((0, 0), |sum, one| (sum.0 + one.0, sum.1 + one.1));
        }
        self.age = self.age.wrapping_add(1);
    }
}

fn space(letter: &str) -> Option<(u64, u64)> {
    let (mut total, mut free) = (0, 0);
    let root = HSTRING::from(format!("{letter}\\"));
    unsafe { GetDiskFreeSpaceExW(&root, None, Some(&mut total), Some(&mut free)) }.ok()?;
    Some((total, free))
}

fn page_file_letters() -> Vec<String> {
    registry::texts(MEMORY_KEY, "ExistingPageFiles")
        .iter()
        .filter_map(|path| path.trim_start_matches("\\??\\").get(..2))
        .map(str::to_uppercase)
        .collect()
}

pub struct DiskReader {
    read: Option<Counter>,
    write: Option<Counter>,
    idle: Option<Counter>,
    response: Option<Counter>,
    system_letter: String,
    page_files: Vec<String>,
    buffer: Vec<u64>,
    drives: BTreeMap<String, Drive>,
}

#[derive(Default)]
struct Activity {
    read: f64,
    write: f64,
    busy: f32,
    response_ms: f64,
}

fn parse_instance(name: &str) -> Option<(u32, String)> {
    let mut parts = name.split_whitespace();
    let index = parts.next()?.parse().ok()?;
    let letters: Vec<_> = parts
        .filter(|p| p.ends_with(':'))
        .map(str::to_uppercase)
        .collect();
    Some((index, letters.join(" ")))
}

impl DiskReader {
    pub fn new(query: &Query) -> Self {
        Self {
            read: query.add("\\PhysicalDisk(*)\\Disk Read Bytes/sec"),
            write: query.add("\\PhysicalDisk(*)\\Disk Write Bytes/sec"),
            idle: query.add("\\PhysicalDisk(*)\\% Idle Time"),
            response: query.add("\\PhysicalDisk(*)\\Avg. Disk sec/Transfer"),
            system_letter: std::env::var("SystemDrive")
                .unwrap_or_default()
                .to_uppercase(),
            page_files: page_file_letters(),
            buffer: Vec::new(),
            drives: BTreeMap::new(),
        }
    }

    pub fn read(&mut self) -> Vec<DiskUse> {
        let mut found: BTreeMap<String, Activity> = BTreeMap::new();
        let mut collect = |counter: Option<Counter>, set: fn(&mut Activity, f64)| {
            if let Some(counter) = counter {
                counter.each(&mut self.buffer, |name, value| {
                    if name != "_Total" {
                        set(found.entry(name.to_string()).or_default(), value.max(0.0));
                    }
                });
            }
        };
        collect(self.read, |a, v| a.read = v);
        collect(self.write, |a, v| a.write = v);
        collect(self.idle, |a, v| {
            a.busy = (100.0 - v).clamp(0.0, 100.0) as f32
        });

        collect(self.response, |a, v| a.response_ms = v * 1000.0);

        self.drives
            .retain(|instance, _| found.contains_key(instance));
        let mut out: Vec<(u32, DiskUse)> = found
            .into_iter()
            .filter_map(|(instance, activity)| {
                let (index, letters) = parse_instance(&instance)?;
                let drive = self
                    .drives
                    .entry(instance)
                    .or_insert_with(|| describe(index));
                drive.measure(&letters);
                let holds = |letter: &str| letters.split_whitespace().any(|l| l == letter);
                Some((
                    index,
                    DiskUse {
                        id: index.to_string(),
                        name: drive.name.clone(),
                        kind: drive.kind.clone(),
                        formatted: drive.formatted,
                        free: drive.free,
                        system: holds(&self.system_letter),
                        page_file: self.page_files.iter().any(|l| holds(l)),
                        response_ms: activity.response_ms,
                        letters,
                        size: drive.size,
                        read: activity.read.round(),
                        write: activity.write.round(),
                        busy: activity.busy,
                        temp: drive.handle.as_ref().and_then(|h| temperature(h.0)),
                    },
                ))
            })
            .collect();
        out.sort_by(|a, b| {
            (a.1.letters.is_empty(), &a.1.letters, a.0).cmp(&(
                b.1.letters.is_empty(),
                &b.1.letters,
                b.0,
            ))
        });
        out.into_iter().map(|(_, disk)| disk).collect()
    }
}

fn describe(index: u32) -> Drive {
    let mut drive = Drive {
        name: format!("Disk {index}"),
        size: 0,
        kind: None,
        formatted: 0,
        free: 0,
        age: 0,
        handle: None,
    };
    let path = HSTRING::from(format!("\\\\.\\PhysicalDrive{index}"));
    let share = FILE_SHARE_READ | FILE_SHARE_WRITE;
    let Ok(handle) = (unsafe {
        CreateFileW(
            &path,
            0,
            share,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )
    }) else {
        return drive;
    };
    if let Some((name, bus)) = device(handle) {
        if let Some(name) = name {
            drive.name = name;
        }
        drive.kind = kind_name(bus, spins(handle));
    }
    let mut geometry = DISK_GEOMETRY_EX::default();
    let result = unsafe {
        DeviceIoControl(
            handle,
            IOCTL_DISK_GET_DRIVE_GEOMETRY_EX,
            None,
            0,
            Some((&raw mut geometry).cast()),
            size_of::<DISK_GEOMETRY_EX>() as u32,
            None,
            None,
        )
    };
    if result.is_ok() {
        drive.size = geometry.DiskSize.max(0) as u64;
    }
    drive.handle = Some(Handle(handle));
    drive
}

fn property(handle: HANDLE, id: STORAGE_PROPERTY_ID) -> Option<([u64; 128], usize)> {
    let query = STORAGE_PROPERTY_QUERY {
        PropertyId: id,
        QueryType: PropertyStandardQuery,
        ..Default::default()
    };
    let mut buffer = [0u64; 128];
    let mut written = 0u32;
    unsafe {
        DeviceIoControl(
            handle,
            IOCTL_STORAGE_QUERY_PROPERTY,
            Some((&raw const query).cast()),
            size_of::<STORAGE_PROPERTY_QUERY>() as u32,
            Some(buffer.as_mut_ptr().cast()),
            size_of_val(&buffer) as u32,
            Some(&mut written),
            None,
        )
    }
    .ok()?;
    Some((buffer, written as usize))
}

fn temperature(handle: HANDLE) -> Option<f32> {
    let (buffer, written) = property(handle, StorageDeviceTemperatureProperty)?;
    let descriptor = unsafe {
        &*buffer
            .as_ptr()
            .cast::<STORAGE_TEMPERATURE_DATA_DESCRIPTOR>()
    };
    if written < size_of::<STORAGE_TEMPERATURE_DATA_DESCRIPTOR>() || descriptor.InfoCount == 0 {
        return None;
    }
    let degrees = descriptor.TemperatureInfo[0].Temperature;
    (1..=150).contains(&degrees).then_some(degrees as f32)
}

fn device(handle: HANDLE) -> Option<(Option<String>, STORAGE_BUS_TYPE)> {
    let (buffer, written) = property(handle, StorageDeviceProperty)?;
    if written < size_of::<STORAGE_DEVICE_DESCRIPTOR>() {
        return None;
    }
    let descriptor = unsafe { &*buffer.as_ptr().cast::<STORAGE_DEVICE_DESCRIPTOR>() };
    let bytes = unsafe { std::slice::from_raw_parts(buffer.as_ptr().cast::<u8>(), written) };
    let name = Some(descriptor.ProductIdOffset as usize)
        .filter(|start| *start > 0)
        .and_then(|start| bytes.get(start..)?.split(|b| *b == 0).next())
        .map(|text| String::from_utf8_lossy(text).trim().to_string())
        .filter(|name| !name.is_empty());
    Some((name, descriptor.BusType))
}

fn spins(handle: HANDLE) -> Option<bool> {
    let (buffer, written) = property(handle, StorageDeviceSeekPenaltyProperty)?;
    let bytes = unsafe { std::slice::from_raw_parts(buffer.as_ptr().cast::<u8>(), written) };
    let at = std::mem::offset_of!(DEVICE_SEEK_PENALTY_DESCRIPTOR, IncursSeekPenalty);
    bytes.get(at).map(|flag| *flag != 0)
}

#[allow(non_upper_case_globals)]
fn kind_name(bus: STORAGE_BUS_TYPE, spins: Option<bool>) -> Option<String> {
    let bus = match bus {
        BusTypeNvme => Some("NVMe"),
        BusTypeSata => Some("SATA"),
        BusTypeAta | BusTypeAtapi => Some("ATA"),
        BusTypeUsb => Some("USB"),
        BusTypeSas => Some("SAS"),
        BusTypeScsi => Some("SCSI"),
        BusTypeiScsi => Some("iSCSI"),
        BusTypeRAID => Some("RAID"),
        BusTypeSd => Some("SD card"),
        BusTypeMmc => Some("eMMC"),
        BusTypeUfs => Some("UFS"),
        BusTypeSpaces => Some("Storage Spaces"),
        BusTypeVirtual | BusTypeFileBackedVirtual => Some("Virtual"),
        _ => None,
    };
    let disk = spins.map(|spins| if spins { "HDD" } else { "SSD" });
    match (disk, bus) {
        (Some(disk), Some(bus)) => Some(format!("{disk} ({bus})")),
        (one, other) => one.or(other).map(str::to_string),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_disk_instances() {
        assert_eq!(parse_instance("0 C: D:"), Some((0, "C: D:".into())));
        assert_eq!(parse_instance("1 e:"), Some((1, "E:".into())));
        assert_eq!(parse_instance("12"), Some((12, String::new())));
        assert_eq!(parse_instance("_Total"), None);
    }

    #[test]
    fn names_the_type_of_disk() {
        assert_eq!(kind_name(BusTypeNvme, Some(false)).unwrap(), "SSD (NVMe)");
        assert_eq!(kind_name(BusTypeSata, Some(true)).unwrap(), "HDD (SATA)");
        assert_eq!(kind_name(BusTypeUsb, None).unwrap(), "USB");
        assert_eq!(kind_name(STORAGE_BUS_TYPE(99), None), None);
    }
}
