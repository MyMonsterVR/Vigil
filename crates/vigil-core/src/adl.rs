use std::collections::HashMap;
use std::ffi::c_void;

use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::core::w;

const ADL_OK: i32 = 0;
const EDGE: usize = 8;
const MEMORY: usize = 9;
const FAN: usize = 14;
const CHIP_POWER: usize = 23;
const HOT_SPOT: usize = 27;
const BOARD_POWER: usize = 73;

type Context = *mut c_void;
type Malloc = unsafe extern "system" fn(i32) -> *mut c_void;
type CreateFn = unsafe extern "C" fn(Malloc, i32, *mut Context) -> i32;
type DestroyFn = unsafe extern "C" fn(Context) -> i32;
type CountFn = unsafe extern "C" fn(Context, *mut i32) -> i32;
type InfoFn = unsafe extern "C" fn(Context, *mut AdapterInfo, i32) -> i32;
type SensorsFn = unsafe extern "C" fn(Context, i32, *mut SensorData) -> i32;

#[repr(C)]
#[derive(Clone, Copy)]
struct AdapterInfo {
    size: i32,
    index: i32,
    udid: [u8; 256],
    bus: i32,
    device: i32,
    function: i32,
    vendor: i32,
    name: [u8; 256],
    display: [u8; 256],
    present: i32,
    exists: i32,
    driver: [u8; 256],
    driver_ext: [u8; 256],
    pnp: [u8; 256],
    os_display: i32,
}

#[repr(C)]
struct SensorData {
    size: i32,
    sensors: [[i32; 2]; 256],
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct AmdSensors {
    pub temp: Option<f32>,
    pub hot_spot: Option<f32>,
    pub mem_temp: Option<f32>,
    pub watts: Option<f32>,
    pub fan_rpm: Option<u32>,
}

impl AmdSensors {
    fn from(data: &SensorData) -> Self {
        let read = |index: usize| {
            let [supported, value] = data.sensors[index];
            (supported != 0 && value >= 0).then_some(value)
        };
        let degrees = |index| {
            read(index)
                .filter(|v| (1..=150).contains(v))
                .map(|v| v as f32)
        };
        Self {
            temp: degrees(EDGE),
            hot_spot: degrees(HOT_SPOT),
            mem_temp: degrees(MEMORY),
            watts: read(BOARD_POWER)
                .filter(|v| *v > 0)
                .or(read(CHIP_POWER))
                .map(|v| v as f32),
            fan_rpm: read(FAN).map(|v| v as u32),
        }
    }
}

pub struct Adl {
    context: Context,
    destroy: DestroyFn,
    sensors: SensorsFn,
    by_bus: HashMap<u32, i32>,
}

unsafe impl Send for Adl {}

unsafe extern "system" fn allocate(size: i32) -> *mut c_void {
    use windows::Win32::System::Memory::{GetProcessHeap, HEAP_ZERO_MEMORY, HeapAlloc};
    unsafe {
        GetProcessHeap().map_or(std::ptr::null_mut(), |heap| {
            HeapAlloc(heap, HEAP_ZERO_MEMORY, size.max(1) as usize)
        })
    }
}

impl Adl {
    pub fn open() -> Option<Self> {
        unsafe {
            let library =
                LoadLibraryExW(w!("atiadlxx.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
            macro_rules! load {
                ($name:literal) => {
                    std::mem::transmute(GetProcAddress(library, windows::core::s!($name))?)
                };
            }
            let create: CreateFn = load!("ADL2_Main_Control_Create");
            let destroy: DestroyFn = load!("ADL2_Main_Control_Destroy");
            let count: CountFn = load!("ADL2_Adapter_NumberOfAdapters_Get");
            let info: InfoFn = load!("ADL2_Adapter_AdapterInfo_Get");
            let sensors: SensorsFn = load!("ADL2_New_QueryPMLogData_Get");
            let mut context: Context = std::ptr::null_mut();
            if create(allocate, 1, &mut context) != ADL_OK {
                return None;
            }
            let mut adl = Self {
                context,
                destroy,
                sensors,
                by_bus: HashMap::new(),
            };
            let mut total = 0;
            if count(context, &mut total) != ADL_OK || total <= 0 {
                return None;
            }
            let mut list = vec![std::mem::zeroed::<AdapterInfo>(); total as usize];
            let size = size_of::<AdapterInfo>() as i32 * total;
            if info(context, list.as_mut_ptr(), size) != ADL_OK {
                return None;
            }
            for adapter in list.iter().filter(|a| a.present != 0) {
                adl.by_bus
                    .entry(adapter.bus as u32)
                    .or_insert(adapter.index);
            }
            Some(adl)
        }
    }

    pub fn read(&self, bus: u32) -> Option<AmdSensors> {
        let index = *self.by_bus.get(&bus)?;
        let mut data = SensorData {
            size: size_of::<SensorData>() as i32,
            sensors: [[0; 2]; 256],
        };
        (unsafe { (self.sensors)(self.context, index, &mut data) } == ADL_OK)
            .then(|| AmdSensors::from(&data))
    }
}

impl Drop for Adl {
    fn drop(&mut self) {
        unsafe { (self.destroy)(self.context) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsupported_and_empty_sensors_are_unknown() {
        let mut data = SensorData {
            size: 0,
            sensors: [[0; 2]; 256],
        };
        data.sensors[EDGE] = [1, 61];
        data.sensors[MEMORY] = [1, 0];
        data.sensors[CHIP_POWER] = [1, 210];
        data.sensors[BOARD_POWER] = [1, 0];
        data.sensors[FAN] = [1, 0];
        assert_eq!(
            AmdSensors::from(&data),
            AmdSensors {
                temp: Some(61.0),
                hot_spot: None,
                mem_temp: None,
                watts: Some(210.0),
                fan_rpm: Some(0)
            }
        );
        assert_eq!(size_of::<SensorData>(), 2052);
        assert_eq!(size_of::<AdapterInfo>(), 1572);
    }
}
