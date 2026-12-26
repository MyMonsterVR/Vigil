use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use windows::Networking::Connectivity::NetworkInformation;
use windows::Win32::Foundation::ERROR_BUFFER_OVERFLOW;
use windows::Win32::NetworkManagement::IpHelper::{
    FreeMibTable, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST,
    GetAdaptersAddresses, GetIfTable2, IF_TYPE_ETHERNET_CSMACD, IF_TYPE_IEEE80211, IF_TYPE_WWANPP,
    IF_TYPE_WWANPP2, IP_ADAPTER_ADDRESSES_LH, MIB_IF_TABLE2,
};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Networking::WinSock::{
    AF_INET, AF_INET6, AF_UNSPEC, SOCKADDR, SOCKADDR_IN, SOCKADDR_IN6,
};
use windows::core::GUID;

use crate::model::NetUse;

const WIFI: &str = "Wi-Fi";
const DETAILS_EVERY: u32 = 10;
const HARDWARE_INTERFACE: u8 = 1;
const FILTER_INTERFACE: u8 = 1 << 1;

#[derive(Debug, Clone, Default)]
pub struct Adapter {
    name: String,
    hardware: String,
    link_bps: u64,
    received: u64,
    sent: u64,
    kind: Option<&'static str>,
    guid: GUID,
}

fn kind_name(code: u32) -> Option<&'static str> {
    match code {
        IF_TYPE_ETHERNET_CSMACD => Some("Ethernet"),
        IF_TYPE_IEEE80211 => Some(WIFI),
        IF_TYPE_WWANPP | IF_TYPE_WWANPP2 => Some("Mobile"),
        _ => None,
    }
}

pub type Adapters = HashMap<u64, Adapter>;

fn text(chars: &[u16]) -> String {
    let end = chars.iter().position(|c| *c == 0).unwrap_or(chars.len());
    String::from_utf16_lossy(&chars[..end])
}

pub fn read() -> Adapters {
    let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    let mut out = Adapters::new();
    if unsafe { GetIfTable2(&mut table) }.is_err() || table.is_null() {
        return out;
    }
    let rows = unsafe {
        std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize)
    };
    for row in rows {
        let flags = row.InterfaceAndOperStatusFlags._bitfield;
        if flags & HARDWARE_INTERFACE != 0
            && flags & FILTER_INTERFACE == 0
            && row.OperStatus == IfOperStatusUp
        {
            let speed = row.ReceiveLinkSpeed.max(row.TransmitLinkSpeed);
            out.insert(
                unsafe { row.InterfaceLuid.Value },
                Adapter {
                    name: text(&row.Alias),
                    hardware: text(&row.Description),
                    link_bps: if speed == u64::MAX { 0 } else { speed },
                    received: row.InOctets,
                    sent: row.OutOctets,
                    kind: kind_name(row.Type),
                    guid: row.InterfaceGuid,
                },
            );
        }
    }
    unsafe { FreeMibTable(table.cast()) };
    out
}

pub fn usage(before: &Adapters, after: &Adapters, seconds: f64) -> Vec<NetUse> {
    let mut out: Vec<NetUse> = after
        .iter()
        .map(|(luid, now)| {
            let old = before.get(luid).unwrap_or(now);
            NetUse {
                id: format!("{luid:x}"),
                name: now.name.clone(),
                hardware: now.hardware.clone(),
                down: (now.received.saturating_sub(old.received) as f64 / seconds).round(),
                up: (now.sent.saturating_sub(old.sent) as f64 / seconds).round(),
                link_bps: now.link_bps,
                kind: now.kind,
                ..Default::default()
            }
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
    out
}

#[derive(Default)]
struct Detail {
    ipv4: Vec<String>,
    ipv6: Vec<String>,
    dns_name: Option<String>,
    wifi: Option<(String, Option<u8>)>,
}

#[derive(Default)]
pub struct Details {
    known: HashMap<u64, Detail>,
    age: u32,
}

impl Details {
    pub fn fill(&mut self, nets: &mut [NetUse], adapters: &Adapters) {
        let changed = adapters.len() != self.known.len()
            || adapters.keys().any(|luid| !self.known.contains_key(luid));
        if changed || self.age >= DETAILS_EVERY {
            self.known = addresses(adapters);
            self.age = 0;
        }
        self.age += 1;
        for net in nets {
            let detail = u64::from_str_radix(&net.id, 16)
                .ok()
                .and_then(|luid| self.known.get(&luid));
            if let Some(detail) = detail {
                net.ipv4 = detail.ipv4.clone();
                net.ipv6 = detail.ipv6.clone();
                net.dns_name = detail.dns_name.clone();
                if let Some((name, bars)) = &detail.wifi {
                    net.wifi_name = Some(name.clone());
                    net.wifi_bars = *bars;
                }
            }
        }
    }
}

fn addresses(adapters: &Adapters) -> HashMap<u64, Detail> {
    let mut out: HashMap<u64, Detail> = adapters
        .iter()
        .map(|(luid, adapter)| {
            let wifi = (adapter.kind == Some(WIFI))
                .then(|| profile(adapter.guid).ok().flatten())
                .flatten();
            let detail = Detail {
                wifi,
                ..Default::default()
            };
            (*luid, detail)
        })
        .collect();
    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut size = 32 * 1024u32;
    let mut buffer = Vec::<u64>::new();
    for _ in 0..3 {
        buffer.resize((size as usize).div_ceil(8), 0);
        let status = unsafe {
            GetAdaptersAddresses(
                AF_UNSPEC.0 as u32,
                flags,
                None,
                Some(buffer.as_mut_ptr().cast()),
                &mut size,
            )
        };
        if status == ERROR_BUFFER_OVERFLOW.0 {
            continue;
        }
        if status != 0 {
            return out;
        }
        let mut next = buffer.as_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        while let Some(row) = unsafe { next.as_ref() } {
            if let Some(detail) = out.get_mut(&unsafe { row.Luid.Value }) {
                let suffix = unsafe { row.DnsSuffix.to_string() }.unwrap_or_default();
                detail.dns_name = (!suffix.is_empty()).then_some(suffix);
                let mut unicast = row.FirstUnicastAddress;
                while let Some(one) = unsafe { unicast.as_ref() } {
                    match unsafe { ip(one.Address.lpSockaddr) } {
                        Some(IpAddr::V4(ip)) => detail.ipv4.push(ip.to_string()),
                        Some(IpAddr::V6(ip)) => detail.ipv6.push(ip.to_string()),
                        None => {}
                    }
                    unicast = one.Next;
                }
            }
            next = row.Next;
        }
        return out;
    }
    out
}

unsafe fn ip(address: *const SOCKADDR) -> Option<IpAddr> {
    let family = unsafe { address.as_ref() }?.sa_family;
    if family == AF_INET {
        let v4 = unsafe { &*address.cast::<SOCKADDR_IN>() };
        return Some(Ipv4Addr::from(unsafe { v4.sin_addr.S_un.S_addr }.to_ne_bytes()).into());
    }
    if family == AF_INET6 {
        let v6 = unsafe { &*address.cast::<SOCKADDR_IN6>() };
        return Some(Ipv6Addr::from(unsafe { v6.sin6_addr.u.Byte }).into());
    }
    None
}

fn profile(guid: GUID) -> windows::core::Result<Option<(String, Option<u8>)>> {
    for profile in NetworkInformation::GetConnectionProfiles()? {
        let Ok(adapter) = profile.NetworkAdapter() else {
            continue;
        };
        if adapter.NetworkAdapterId()? == guid {
            let bars = profile.GetSignalBars().and_then(|b| b.Value()).ok();
            return Ok(Some((profile.ProfileName()?.to_string(), bars)));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn adapter(name: &str, received: u64, sent: u64) -> Adapter {
        Adapter {
            name: name.into(),
            received,
            sent,
            ..Default::default()
        }
    }

    #[test]
    fn adapters_are_separate_and_new_or_reset_ones_do_not_spike() {
        let before = Adapters::from([
            (1, adapter("Ethernet", 100, 10)),
            (2, adapter("Wi-Fi", 500, 500)),
        ]);
        let after = Adapters::from([
            (1, adapter("Ethernet", 160, 30)),
            (2, adapter("Wi-Fi", 5, 5)),
            (3, adapter("Phone", 9_999, 9_999)),
        ]);
        let rates: Vec<_> = usage(&before, &after, 2.0)
            .into_iter()
            .map(|n| (n.name, n.down, n.up))
            .collect();
        assert_eq!(
            rates,
            [
                ("Ethernet".into(), 30.0, 10.0),
                ("Phone".into(), 0.0, 0.0),
                ("Wi-Fi".into(), 0.0, 0.0)
            ]
        );
    }
}
