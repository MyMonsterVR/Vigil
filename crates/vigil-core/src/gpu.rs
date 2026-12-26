use std::collections::{BTreeMap, HashMap};

use windows::Wdk::Graphics::Direct3D::{
    D3DKMT_ADAPTER_PERFDATA, D3DKMT_ADAPTERADDRESS, D3DKMT_CLOSEADAPTER,
    D3DKMT_OPENADAPTERFROMLUID, D3DKMT_PNP_KEY_SOFTWARE, D3DKMT_QUERY_PHYSICAL_ADAPTER_PNP_KEY,
    D3DKMT_QUERYADAPTERINFO, D3DKMTCloseAdapter, D3DKMTOpenAdapterFromLuid, D3DKMTQueryAdapterInfo,
    KMTQAITYPE_ADAPTERADDRESS, KMTQAITYPE_ADAPTERPERFDATA, KMTQAITYPE_ADAPTERTYPE,
    KMTQAITYPE_PHYSICALADAPTERPNPKEY, KMTQUERYADAPTERINFOTYPE,
};
use windows::Win32::Foundation::LUID;
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIFactory1,
};
use windows::core::PWSTR;

use crate::adl::{Adl, AmdSensors};
use crate::counters::{Counter, Query};
use crate::model::{EngineUse, GpuUse};
use crate::registry;

const MICROSOFT_VENDOR: u32 = 0x1414;
const SOFTWARE_DEVICE: u32 = 1 << 2;
const INDIRECT_DISPLAY: u32 = 1 << 6;

struct Adapter {
    name: String,
    luid: u64,
    memory: u64,
    reserved: u64,
    shared: u64,
    driver_version: Option<String>,
    driver_date: Option<String>,
    directx: Option<String>,
    location: Option<String>,
    kernel: Option<Kernel>,
}

struct Adapters {
    factory: Option<IDXGIFactory1>,
    list: Vec<Adapter>,
}

unsafe impl Send for Adapters {}

impl Adapters {
    fn current(&mut self) -> &[Adapter] {
        let fresh = self
            .factory
            .as_ref()
            .is_some_and(|f| unsafe { f.IsCurrent() }.as_bool());
        if !fresh {
            self.factory = unsafe { CreateDXGIFactory1() }.ok();
            self.list = self
                .factory
                .as_ref()
                .map(hardware_adapters)
                .unwrap_or_default();
        }
        &self.list
    }
}

struct Kernel(u32);

impl Kernel {
    fn open(luid: LUID) -> Option<Self> {
        let mut open = D3DKMT_OPENADAPTERFROMLUID {
            AdapterLuid: luid,
            ..Default::default()
        };
        unsafe { D3DKMTOpenAdapterFromLuid(&mut open) }.ok().ok()?;
        Some(Self(open.hAdapter))
    }

    fn query<T: Default>(&self, kind: KMTQUERYADAPTERINFOTYPE) -> Option<T> {
        let mut data = T::default();
        let mut query = D3DKMT_QUERYADAPTERINFO {
            hAdapter: self.0,
            Type: kind,
            pPrivateDriverData: (&raw mut data).cast(),
            PrivateDriverDataSize: size_of::<T>() as u32,
        };
        unsafe { D3DKMTQueryAdapterInfo(&mut query) }.ok().ok()?;
        Some(data)
    }

    fn is_virtual(&self) -> bool {
        self.query::<u32>(KMTQAITYPE_ADAPTERTYPE)
            .is_some_and(|flags| flags & (SOFTWARE_DEVICE | INDIRECT_DISPLAY) != 0)
    }

    fn address(&self) -> Option<D3DKMT_ADAPTERADDRESS> {
        self.query(KMTQAITYPE_ADAPTERADDRESS)
    }

    fn driver_key(&self) -> Option<String> {
        let mut path = [0u16; 512];
        let mut length = path.len() as u32;
        let mut data = D3DKMT_QUERY_PHYSICAL_ADAPTER_PNP_KEY {
            PhysicalAdapterIndex: 0,
            PnPKeyType: D3DKMT_PNP_KEY_SOFTWARE,
            pDest: PWSTR(path.as_mut_ptr()),
            pCchDest: &mut length,
        };
        let mut query = D3DKMT_QUERYADAPTERINFO {
            hAdapter: self.0,
            Type: KMTQAITYPE_PHYSICALADAPTERPNPKEY,
            pPrivateDriverData: (&raw mut data).cast(),
            PrivateDriverDataSize: size_of_val(&data) as u32,
        };
        unsafe { D3DKMTQueryAdapterInfo(&mut query) }.ok().ok()?;
        let end = path.iter().position(|c| *c == 0)?;
        let path = String::from_utf16_lossy(&path[..end]);
        const MACHINE: &str = "\\Registry\\Machine\\";
        path.get(..MACHINE.len())?
            .eq_ignore_ascii_case(MACHINE)
            .then(|| path[MACHINE.len()..].to_string())
    }

    fn sensors(&self) -> AmdSensors {
        let Some(data) = self.query::<D3DKMT_ADAPTER_PERFDATA>(KMTQAITYPE_ADAPTERPERFDATA) else {
            return AmdSensors::default();
        };
        AmdSensors {
            temp: (data.Temperature > 0).then_some(data.Temperature as f32 / 10.0),
            fan_rpm: (data.FanRPM > 0).then_some(data.FanRPM),
            ..Default::default()
        }
    }
}

impl Drop for Kernel {
    fn drop(&mut self) {
        unsafe { _ = D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER { hAdapter: self.0 }) };
    }
}

fn sensors(adapter: &Adapter, adl: Option<&Adl>) -> AmdSensors {
    let Some(kernel) = &adapter.kernel else {
        return AmdSensors::default();
    };
    let basic = kernel.sensors();
    let Some(detail) = kernel.address().and_then(|a| adl?.read(a.BusNumber)) else {
        return basic;
    };
    AmdSensors {
        temp: detail.temp.or(basic.temp),
        fan_rpm: detail.fan_rpm.or(basic.fan_rpm),
        ..detail
    }
}

fn hardware_adapters(factory: &IDXGIFactory1) -> Vec<Adapter> {
    let mut out: Vec<Adapter> = Vec::new();
    for index in 0.. {
        let Ok(adapter) = (unsafe { factory.EnumAdapters1(index) }) else {
            break;
        };
        let Ok(desc) = (unsafe { adapter.GetDesc1() }) else {
            continue;
        };
        let luid =
            (desc.AdapterLuid.HighPart as u32 as u64) << 32 | desc.AdapterLuid.LowPart as u64;
        let software = desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0;
        if software || desc.VendorId == MICROSOFT_VENDOR || out.iter().any(|a| a.luid == luid) {
            continue;
        }
        let kernel = Kernel::open(desc.AdapterLuid);
        if kernel.as_ref().is_some_and(Kernel::is_virtual) {
            continue;
        }
        let end = desc
            .Description
            .iter()
            .position(|c| *c == 0)
            .unwrap_or(desc.Description.len());
        let driver_key = kernel.as_ref().and_then(Kernel::driver_key);
        let driver = |name: &str| registry::text(driver_key.as_deref()?, name);
        let usable = desc.DedicatedVideoMemory as u64;
        let address = kernel.as_ref().and_then(Kernel::address);
        let physical = physical_memory(usable);
        out.push(Adapter {
            name: String::from_utf16_lossy(&desc.Description[..end])
                .trim()
                .to_string(),
            luid,
            memory: physical,
            reserved: physical - usable,
            shared: desc.SharedSystemMemory as u64,
            driver_version: driver("DriverVersion"),
            driver_date: driver("DriverDate").and_then(|d| day_first(&d)),
            directx: directx(luid),
            location: address.map(|a| {
                format!(
                    "PCI bus {}, device {}, function {}",
                    a.BusNumber, a.DeviceNumber, a.FunctionNumber
                )
            }),
            kernel,
        });
    }
    out.sort_by_key(|a| std::cmp::Reverse(a.memory));
    out
}

/// Windows only reports what programs can use. Graphics cards come with whole gigabytes, and the
/// difference is what the hardware keeps for itself. Built-in graphics have no memory of their own.
fn physical_memory(usable: u64) -> u64 {
    const GB: u64 = 1 << 30;
    if usable < 2 * GB {
        return usable;
    }
    usable.next_multiple_of(GB)
}

fn day_first(date: &str) -> Option<String> {
    let mut parts = date.split(['-', '/']).map(|p| p.parse::<u32>().ok());
    let (month, day, year) = (parts.next()??, parts.next()??, parts.next()??);
    Some(format!("{day:02}.{month:02}.{year}"))
}

fn directx(luid: u64) -> Option<String> {
    const KEY: &str = "SOFTWARE\\Microsoft\\DirectX";
    let key = registry::subkeys(KEY)
        .into_iter()
        .map(|sub| format!("{KEY}\\{sub}"))
        .find(|key| registry::number(key, "AdapterLuid") == Some(luid))?;
    ["MaxD3D12FeatureLevel", "MaxD3D11FeatureLevel"]
        .into_iter()
        .zip(["12", "11"])
        .find_map(|(name, version)| {
            let level = registry::number(&key, name).filter(|level| *level > 0)?;
            Some(format!(
                "{version} (feature level {}.{})",
                level >> 12,
                level >> 8 & 0xF
            ))
        })
}

fn engine_name(instance: &str) -> Option<String> {
    let kind = instance.split_once("_engtype_")?.1;
    let kind = kind
        .trim_end_matches(|c: char| c.is_ascii_digit())
        .trim_end();
    Some(match kind.to_ascii_lowercase().as_str() {
        "" => {
            let whole = instance.split_once("_engtype_")?.1;
            return (!whole.is_empty()).then(|| whole.to_string());
        }
        "3d" => "3D".into(),
        "copy" => "Copy".into(),
        "compute" => "Compute".into(),
        "videodecode" | "video decode" => "Video decode".into(),
        "videoencode" | "video encode" => "Video encode".into(),
        "video codec engine" | "video codec" => "Video encode and decode".into(),
        "videoprocessing" => "Video processing".into(),
        _ => kind.to_string(),
    })
}

#[derive(Debug, PartialEq, Eq, Hash, Clone, Copy)]
struct Engine {
    luid: u64,
    phys: u32,
    index: u32,
}

fn parse_luid(high: &str, low: &str) -> Option<u64> {
    let part =
        |s: &str| u64::from_str_radix(s.strip_prefix("0x").or(s.strip_prefix("0X"))?, 16).ok();
    Some(part(high)? << 32 | part(low)?)
}

fn parse_engine(name: &str) -> Option<(u32, Engine)> {
    let mut parts = name.split('_');
    let mut expect = |tag: &str| (parts.next()? == tag).then_some(());
    expect("pid")?;
    let pid = parts.next()?.parse().ok()?;
    let mut expect = |tag: &str| (parts.next()? == tag).then_some(());
    expect("luid")?;
    let luid = parse_luid(parts.next()?, parts.next()?)?;
    let mut expect = |tag: &str| (parts.next()? == tag).then_some(());
    expect("phys")?;
    let phys = parts.next()?.parse().ok()?;
    let mut expect = |tag: &str| (parts.next()? == tag).then_some(());
    expect("eng")?;
    let index = parts.next()?.parse().ok()?;
    Some((pid, Engine { luid, phys, index }))
}

fn parse_adapter(name: &str) -> Option<u64> {
    let mut parts = name.split('_');
    (parts.next()? == "luid").then_some(())?;
    parse_luid(parts.next()?, parts.next()?)
}

#[derive(Default, Debug)]
pub struct GpuSample {
    pub adapters: Vec<GpuUse>,
    pub by_pid: HashMap<u32, f32>,
}

pub struct GpuReader {
    usage: Option<Counter>,
    memory: Option<Counter>,
    shared: Option<Counter>,
    adapters: Adapters,
    adl: Option<Adl>,
    buffer: Vec<u64>,
}

impl GpuReader {
    pub fn new(query: &Query) -> Self {
        Self {
            usage: query.add("\\GPU Engine(*)\\Utilization Percentage"),
            memory: query.add("\\GPU Adapter Memory(*)\\Dedicated Usage"),
            shared: query.add("\\GPU Adapter Memory(*)\\Shared Usage"),
            adapters: Adapters {
                factory: None,
                list: Vec::new(),
            },
            adl: Adl::open(),
            buffer: Vec::new(),
        }
    }

    pub fn read(&mut self) -> GpuSample {
        let adapters = self.adapters.current();
        let known = |luid: u64| adapters.iter().any(|a| a.luid == luid);
        let mut engines: HashMap<Engine, f64> = HashMap::new();
        let mut by_pid: HashMap<u32, f32> = HashMap::new();
        let mut names: HashMap<Engine, String> = HashMap::new();
        if let Some(counter) = self.usage {
            counter.each(&mut self.buffer, |name, value| {
                if let Some((pid, engine)) = parse_engine(name)
                    && known(engine.luid)
                {
                    if !names.contains_key(&engine)
                        && let Some(name) = engine_name(name)
                    {
                        names.insert(engine, name);
                    }
                    if value <= 0.0 {
                        return;
                    }
                    *engines.entry(engine).or_default() += value;
                    let peak = by_pid.entry(pid).or_default();
                    *peak = peak.max(value.min(100.0) as f32);
                }
            });
        }
        let mut memory = |counter: Option<Counter>| {
            let mut out: HashMap<u64, f64> = HashMap::new();
            if let Some(counter) = counter {
                counter.each(&mut self.buffer, |name, value| {
                    if let Some(luid) = parse_adapter(name) {
                        *out.entry(luid).or_default() += value;
                    }
                });
            }
            out
        };
        let dedicated = memory(self.memory);
        let shared = memory(self.shared);
        let adapters = adapters
            .iter()
            .map(|a| {
                let busiest = engines
                    .iter()
                    .filter(|(e, _)| e.luid == a.luid)
                    .map(|(_, v)| *v)
                    .fold(0.0, f64::max);
                let mut by_kind: BTreeMap<String, f32> = BTreeMap::new();
                for (engine, name) in names.iter().filter(|(e, _)| e.luid == a.luid) {
                    let usage = engines.get(engine).copied().unwrap_or(0.0).min(100.0) as f32;
                    let most = by_kind.entry(name.clone()).or_default();
                    *most = most.max(usage);
                }
                let sensors = sensors(a, self.adl.as_ref());
                GpuUse {
                    id: format!("{:x}", a.luid),
                    name: a.name.clone(),
                    usage: busiest.min(100.0) as f32,
                    mem_used: dedicated.get(&a.luid).copied().unwrap_or(0.0) as u64,
                    mem_total: a.memory,
                    mem_reserved: a.reserved,
                    shared_used: shared.get(&a.luid).copied().unwrap_or(0.0) as u64,
                    shared_total: a.shared,
                    engines: by_kind
                        .into_iter()
                        .map(|(name, usage)| EngineUse { name, usage })
                        .collect(),
                    driver_version: a.driver_version.clone(),
                    driver_date: a.driver_date.clone(),
                    directx: a.directx.clone(),
                    location: a.location.clone(),
                    temp: sensors.temp,
                    hot_spot: sensors.hot_spot,
                    mem_temp: sensors.mem_temp,
                    watts: sensors.watts,
                    fan_rpm: sensors.fan_rpm,
                }
            })
            .collect();
        GpuSample { adapters, by_pid }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_engine_instances() {
        let name = "pid_9320_luid_0x00000001_0x0000F2A1_phys_0_eng_3_engtype_VideoDecode";
        let (pid, engine) = parse_engine(name).unwrap();
        assert_eq!(pid, 9320);
        assert_eq!(
            engine,
            Engine {
                luid: 0x1_0000_F2A1,
                phys: 0,
                index: 3
            }
        );
        assert!(parse_engine("_Total").is_none());
        assert_eq!(
            parse_adapter("luid_0x00000000_0x0000F2A1_phys_0"),
            Some(0xF2A1)
        );
    }

    #[test]
    fn names_engines_in_plain_words() {
        let name =
            |kind: &str| engine_name(&format!("pid_1_luid_0x0_0x1_phys_0_eng_3_engtype_{kind}"));
        assert_eq!(name("VideoDecode").unwrap(), "Video decode");
        assert_eq!(name("Compute 1").unwrap(), "Compute");
        assert_eq!(name("3D").unwrap(), "3D");
        assert_eq!(name("Security 1").unwrap(), "Security");
        assert_eq!(name(""), None);
    }

    #[test]
    fn driver_dates_put_the_day_first() {
        assert_eq!(day_first("12-3-2026").unwrap(), "03.12.2026");
        assert_eq!(day_first("soon"), None);
    }

    #[test]
    fn reserved_memory_fills_up_to_whole_gigabytes() {
        assert_eq!(physical_memory(16_977_985_536), 16 << 30);
        assert_eq!(physical_memory(12 << 30), 12 << 30);
        assert_eq!(physical_memory(500 << 20), 500 << 20);
    }
}
