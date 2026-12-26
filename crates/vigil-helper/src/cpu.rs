use std::time::Instant;

use vigil_core::handle::Handle;
use vigil_core::wire::CpuSensor;
use windows::Win32::Foundation::{HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};
use windows::core::{HRESULT, HSTRING, PCSTR, s};

use crate::registry;
use crate::service::home;

const SMN_TEMPERATURE: u64 = 0x0005_9800;
const AMD_POWER_UNIT: u64 = 0xC001_0299;
const AMD_PACKAGE_ENERGY: u64 = 0xC001_029B;
const INTEL_POWER_UNIT: u64 = 0x606;
const INTEL_PACKAGE_ENERGY: u64 = 0x611;
const INTEL_TARGET: u64 = 0x1A2;
const INTEL_PACKAGE_THERMAL: u64 = 0x1B1;

type OpenFn = unsafe extern "system" fn(*mut HANDLE) -> HRESULT;
type LoadFn = unsafe extern "system" fn(HANDLE, *const u8, usize) -> HRESULT;
type ExecuteFn = unsafe extern "system" fn(
    HANDLE,
    PCSTR,
    *const u64,
    usize,
    *mut u64,
    usize,
    *mut usize,
) -> HRESULT;
type CloseFn = unsafe extern "system" fn(HANDLE) -> HRESULT;

#[derive(Clone, Copy, PartialEq)]
enum Maker {
    Amd,
    Intel,
}

struct Driver {
    execute: ExecuteFn,
    close: CloseFn,
    handle: HANDLE,
    pci: Option<Handle>,
    maker: Maker,
    joules_per_step: f64,
    energy: Option<(u32, Instant)>,
}

unsafe impl Send for Driver {}

impl Drop for Driver {
    fn drop(&mut self) {
        unsafe { _ = (self.close)(self.handle) };
    }
}

fn maker() -> Option<Maker> {
    let name = registry::text(
        r"HARDWARE\DESCRIPTION\System\CentralProcessor\0",
        "VendorIdentifier",
    )?;
    match name.as_str() {
        "AuthenticAMD" => Some(Maker::Amd),
        "GenuineIntel" => Some(Maker::Intel),
        _ => None,
    }
}

fn library() -> Option<String> {
    let root = registry::text(
        r"SOFTWARE\Microsoft\Windows\CurrentVersion",
        "ProgramFilesDir",
    )?;
    let path = format!(r"{root}\PawnIO\PawnIOLib.dll");
    std::path::Path::new(&path).is_file().then_some(path)
}

fn amd_celsius(raw: u64) -> f32 {
    let shifted = raw & 0x80000 != 0 || raw & 0x30000 == 0x30000;
    (raw >> 21 & 0x7ff) as f32 * 0.125 - if shifted { 49.0 } else { 0.0 }
}

fn intel_celsius(target: u64, thermal: u64) -> Option<f32> {
    let limit = target >> 16 & 0xff;
    let below = thermal >> 16 & 0x7f;
    (limit > below).then(|| (limit - below) as f32)
}

impl Driver {
    fn open(path: &str) -> Option<Self> {
        let maker = maker()?;
        let module = match maker {
            Maker::Amd => "AMDFamily17.bin",
            Maker::Intel => "IntelMSR.bin",
        };
        let blob = std::fs::read(home()?.join(module)).ok()?;
        unsafe {
            let library = LoadLibraryExW(
                &HSTRING::from(path),
                None,
                LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
            )
            .ok()?;
            let open: OpenFn = std::mem::transmute(GetProcAddress(library, s!("pawnio_open"))?);
            let load: LoadFn = std::mem::transmute(GetProcAddress(library, s!("pawnio_load"))?);
            let execute: ExecuteFn =
                std::mem::transmute(GetProcAddress(library, s!("pawnio_execute"))?);
            let close: CloseFn = std::mem::transmute(GetProcAddress(library, s!("pawnio_close"))?);
            let mut handle = HANDLE::default();
            open(&mut handle).ok().ok()?;
            let mut driver = Self {
                execute,
                close,
                handle,
                pci: CreateMutexW(None, false, &HSTRING::from("Global\\Access_PCI"))
                    .ok()
                    .map(Handle),
                maker,
                joules_per_step: 0.0,
                energy: None,
            };
            load(handle, blob.as_ptr(), blob.len()).ok().ok()?;
            let unit = match maker {
                Maker::Amd => AMD_POWER_UNIT,
                Maker::Intel => INTEL_POWER_UNIT,
            };
            driver.joules_per_step = driver
                .call(s!("ioctl_read_msr"), unit)
                .map_or(0.0, |v| 0.5f64.powi((v >> 8 & 0x1f) as i32));
            Some(driver)
        }
    }

    fn call(&self, name: PCSTR, input: u64) -> Option<u64> {
        let mut output = 0u64;
        let mut written = 0usize;
        unsafe { (self.execute)(self.handle, name, &input, 1, &mut output, 1, &mut written) }
            .ok()
            .ok()?;
        (written == 1).then_some(output)
    }

    fn smn(&self, register: u64) -> Option<u64> {
        let mutex = self.pci.as_ref()?;
        let waited = unsafe { WaitForSingleObject(mutex.0, 50) };
        if waited != WAIT_OBJECT_0 && waited != WAIT_ABANDONED {
            return None;
        }
        let value = self.call(s!("ioctl_read_smn"), register);
        unsafe { _ = ReleaseMutex(mutex.0) };
        value
    }

    fn celsius(&self) -> Option<f32> {
        let value = match self.maker {
            Maker::Amd => amd_celsius(self.smn(SMN_TEMPERATURE)?),
            Maker::Intel => intel_celsius(
                self.call(s!("ioctl_read_msr"), INTEL_TARGET)?,
                self.call(s!("ioctl_read_msr"), INTEL_PACKAGE_THERMAL)?,
            )?,
        };
        (value > 0.0 && value < 130.0).then_some(value)
    }

    fn watts(&mut self) -> Option<f32> {
        let register = match self.maker {
            Maker::Amd => AMD_PACKAGE_ENERGY,
            Maker::Intel => INTEL_PACKAGE_ENERGY,
        };
        let now = self.call(s!("ioctl_read_msr"), register)? as u32;
        let at = Instant::now();
        let (before, then) = self.energy.replace((now, at))?;
        let seconds = at.duration_since(then).as_secs_f64();
        let watts = now.wrapping_sub(before) as f64 * self.joules_per_step / seconds.max(0.01);
        (seconds < 30.0 && watts > 0.0 && watts < 2000.0).then_some(watts as f32)
    }
}

#[derive(Default)]
pub struct CpuReader {
    on: bool,
    driver: Option<Driver>,
    state: CpuSensor,
    retry: u32,
}

impl CpuReader {
    pub fn set(&mut self, on: bool) {
        *self = Self {
            on,
            ..Default::default()
        };
        self.connect();
    }

    fn connect(&mut self) {
        self.state = match (self.on, library()) {
            (_, None) => CpuSensor::DriverMissing,
            (false, Some(_)) => CpuSensor::Off,
            (true, Some(path)) => {
                self.driver = Driver::open(&path);
                if self.driver.as_ref().is_some_and(|d| d.celsius().is_some()) {
                    CpuSensor::On
                } else {
                    self.driver = None;
                    CpuSensor::Unsupported
                }
            }
        };
    }

    pub fn state(&self) -> CpuSensor {
        self.state
    }

    pub fn read(&mut self) -> (Option<f32>, Option<f32>) {
        if self.driver.is_none() {
            self.retry += 1;
            if self.retry.is_multiple_of(30) {
                self.connect();
            }
        }
        match &mut self.driver {
            Some(driver) => (driver.celsius(), driver.watts()),
            None => (None, None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_the_amd_register() {
        assert_eq!(amd_celsius(480 << 21), 60.0);
        assert_eq!(amd_celsius((872 << 21) | 0x80000), 60.0);
        assert_eq!(amd_celsius((872 << 21) | 0x30000), 60.0);
    }

    #[test]
    fn decodes_the_intel_registers() {
        assert_eq!(intel_celsius(100 << 16, 40 << 16), Some(60.0));
        assert_eq!(intel_celsius(0, 40 << 16), None);
    }
}
