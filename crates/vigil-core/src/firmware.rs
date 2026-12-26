use serde::Serialize;
use windows::Win32::System::SystemInformation::{GetSystemFirmwareTable, RSMB};

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hardware {
    pub cores: Option<u32>,
    pub mem_kind: Option<&'static str>,
    pub mem_speed: Option<u32>,
    pub mem_sticks: u32,
    pub mem_slots: u32,
    pub mem_form: Option<&'static str>,
    pub sockets: u32,
}

const HEADER: usize = 8;

pub fn read() -> Hardware {
    let size = unsafe { GetSystemFirmwareTable(RSMB, 0, None) } as usize;
    let mut table = vec![0u8; size];
    let used = unsafe { GetSystemFirmwareTable(RSMB, 0, Some(&mut table)) } as usize;
    if used != size {
        return Hardware::default();
    }
    parse(table.get(HEADER..).unwrap_or_default())
}

fn word(entry: &[u8], at: usize) -> Option<u32> {
    Some(u16::from_le_bytes([*entry.get(at)?, *entry.get(at + 1)?]) as u32)
}

fn kind_name(code: u8) -> Option<&'static str> {
    Some(match code {
        0x18 => "DDR3",
        0x1A => "DDR4",
        0x1D => "LPDDR3",
        0x1E => "LPDDR4",
        0x22 => "DDR5",
        0x23 => "LPDDR5",
        _ => return None,
    })
}

fn form_name(code: u8) -> Option<&'static str> {
    Some(match code {
        0x09 => "DIMM",
        0x0B => "Soldered",
        0x0D => "SODIMM",
        _ => return None,
    })
}

fn parse(mut table: &[u8]) -> Hardware {
    let mut found = Hardware::default();
    while let [kind, length, ..] = *table {
        let Some(entry) = table.get(..length as usize).filter(|e| e.len() >= 4) else {
            break;
        };
        match kind {
            4 => {
                let cores = match entry.get(0x23) {
                    Some(0xFF) => word(entry, 0x2A),
                    other => other.map(|c| *c as u32),
                };
                if let Some(cores) = cores.filter(|c| *c > 0) {
                    found.sockets += 1;
                    *found.cores.get_or_insert(0) += cores;
                }
            }
            17 => {
                found.mem_slots += 1;
                if word(entry, 0x0C).is_some_and(|size| size != 0) {
                    found.mem_sticks += 1;
                    found.mem_kind = entry.get(0x12).and_then(|code| kind_name(*code));
                    found.mem_form = entry.get(0x0E).and_then(|code| form_name(*code));
                    let speed = word(entry, 0x20).filter(|s| !matches!(s, 0 | 0xFFFF));
                    found.mem_speed = match (found.mem_speed, speed) {
                        (Some(a), Some(b)) => Some(a.min(b)),
                        (a, b) => a.or(b),
                    };
                }
            }
            127 => break,
            _ => {}
        }
        let strings = &table[length as usize..];
        let Some(end) = strings.windows(2).position(|pair| pair == [0, 0]) else {
            break;
        };
        table = &strings[end + 2..];
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(kind: u8, length: usize, fields: &[(usize, u8)]) -> Vec<u8> {
        let mut data = vec![0u8; length];
        data[0] = kind;
        data[1] = length as u8;
        for (at, value) in fields {
            data[*at] = *value;
        }
        data.extend(b"name\0\0");
        data
    }

    #[test]
    fn reads_cores_and_memory_sticks() {
        let stick = [
            (0x0D, 0x40),
            (0x0E, 0x09),
            (0x12, 0x22),
            (0x20, 0x70),
            (0x21, 0x17),
        ];
        let table = [
            entry(4, 0x30, &[(0x23, 8)]),
            entry(17, 0x28, &stick),
            entry(17, 0x28, &[]),
            entry(127, 4, &[]),
            entry(17, 0x28, &stick),
        ]
        .concat();
        assert_eq!(
            parse(&table),
            Hardware {
                cores: Some(8),
                mem_kind: Some("DDR5"),
                mem_speed: Some(6000),
                mem_sticks: 1,
                mem_slots: 2,
                mem_form: Some("DIMM"),
                sockets: 1,
            }
        );
        assert_eq!(parse(&table[..20]), Hardware::default());
        assert_eq!(parse(&[]), Hardware::default());
    }

    #[test]
    fn reads_this_pc() {
        println!("{:?}", read());
    }
}
