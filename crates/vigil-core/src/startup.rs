use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use windows::Win32::Foundation::{ERROR_SUCCESS, WIN32_ERROR};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoUninitialize, IPersistFile, STGM_READ,
};
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_ENUMERATE_SUB_KEYS, KEY_QUERY_VALUE,
    REG_BINARY, REG_DWORD, REG_EXPAND_SZ, REG_SAM_FLAGS, REG_SZ, REG_VALUE_TYPE, RegCloseKey,
    RegEnumKeyExW, RegEnumValueW, RegOpenKeyExW, RegSetKeyValueW,
};
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows::Win32::UI::Shell::{IShellLinkW, SHLoadIndirectString, ShellLink};
use windows::core::{HSTRING, Interface, PWSTR, Result};

use crate::identity::read_file_info;

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN32: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";
const PACKAGED: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\SystemAppData";
const PACKAGES: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Place {
    UserRun,
    MachineRun,
    MachineRun32,
    UserFolder,
    MachineFolder,
    Package,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub place: Place,
    pub key: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub entry: Entry,
    pub name: String,
    pub company: Option<String>,
    pub path: Option<String>,
    pub missing: bool,
    pub on: bool,
    pub needs_helper: bool,
}

struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        unsafe { _ = RegCloseKey(self.0) };
    }
}

fn check(code: WIN32_ERROR) -> Result<()> {
    if code == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(code.into())
    }
}

fn open(root: HKEY, path: &str, access: REG_SAM_FLAGS) -> Option<Key> {
    let mut key = HKEY::default();
    check(unsafe { RegOpenKeyExW(root, &HSTRING::from(path), None, access, &mut key) }).ok()?;
    Some(Key(key))
}

fn values(root: HKEY, path: &str) -> Vec<(String, REG_VALUE_TYPE, Vec<u8>)> {
    let mut out = Vec::new();
    let Some(key) = open(root, path, KEY_QUERY_VALUE) else {
        return out;
    };
    for index in 0.. {
        let mut name = vec![0u16; 16_384];
        let mut name_length = name.len() as u32;
        let mut data = vec![0u8; 65_536];
        let mut size = data.len() as u32;
        let mut kind = 0u32;
        let code = unsafe {
            RegEnumValueW(
                key.0,
                index,
                Some(PWSTR(name.as_mut_ptr())),
                &mut name_length,
                None,
                Some(&mut kind),
                Some(data.as_mut_ptr()),
                Some(&mut size),
            )
        };
        if code != ERROR_SUCCESS {
            break;
        }
        data.truncate(size as usize);
        out.push((
            String::from_utf16_lossy(&name[..name_length as usize]),
            REG_VALUE_TYPE(kind),
            data,
        ));
    }
    out
}

fn subkeys(root: HKEY, path: &str) -> Vec<String> {
    let mut out = Vec::new();
    let Some(key) = open(root, path, KEY_ENUMERATE_SUB_KEYS) else {
        return out;
    };
    for index in 0.. {
        let mut name = [0u16; 256];
        let mut length = name.len() as u32;
        let code = unsafe {
            RegEnumKeyExW(
                key.0,
                index,
                Some(PWSTR(name.as_mut_ptr())),
                &mut length,
                None,
                None,
                None,
                None,
            )
        };
        if code != ERROR_SUCCESS {
            break;
        }
        out.push(String::from_utf16_lossy(&name[..length as usize]));
    }
    out
}

fn wide(data: &[u8]) -> String {
    let chars: Vec<u16> = data
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| u16::from_le_bytes(*b))
        .take_while(|c| *c != 0)
        .collect();
    String::from_utf16_lossy(&chars)
}

fn expand(text: &str) -> String {
    let mut out = vec![0u16; 32_768];
    let length =
        unsafe { ExpandEnvironmentStringsW(&HSTRING::from(text), Some(&mut out)) } as usize;
    if length == 0 || length > out.len() {
        return text.into();
    }
    String::from_utf16_lossy(&out[..length - 1])
}

fn program(command: &str) -> Option<String> {
    let command = command.trim();
    if let Some(rest) = command.strip_prefix('"') {
        return rest.split('"').next().map(Into::into);
    }
    let lower = command.to_ascii_lowercase();
    match lower.find(".exe") {
        Some(at) => command.get(..at + 4).map(Into::into),
        None => command.split_whitespace().next().map(Into::into),
    }
}

impl Place {
    fn approved(self) -> Option<(HKEY, &'static str)> {
        match self {
            Self::UserRun => Some((HKEY_CURRENT_USER, "Run")),
            Self::MachineRun => Some((HKEY_LOCAL_MACHINE, "Run")),
            Self::MachineRun32 => Some((HKEY_LOCAL_MACHINE, "Run32")),
            Self::UserFolder => Some((HKEY_CURRENT_USER, "StartupFolder")),
            Self::MachineFolder => Some((HKEY_LOCAL_MACHINE, "StartupFolder")),
            Self::Package => None,
        }
    }

    pub fn needs_helper(self) -> bool {
        matches!(
            self,
            Self::MachineRun | Self::MachineRun32 | Self::MachineFolder
        )
    }

    fn switched_off(self) -> Vec<String> {
        let Some((root, list)) = self.approved() else {
            return Vec::new();
        };
        values(root, &format!("{APPROVED}\\{list}"))
            .into_iter()
            .filter(|(_, _, data)| data.first().is_some_and(|b| b & 1 == 1))
            .map(|(name, ..)| name.to_lowercase())
            .collect()
    }

    fn folder(self) -> Option<PathBuf> {
        let base = match self {
            Self::UserFolder => std::env::var_os("APPDATA"),
            Self::MachineFolder => std::env::var_os("ProgramData"),
            _ => None,
        }?;
        Some(PathBuf::from(base).join(r"Microsoft\Windows\Start Menu\Programs\Startup"))
    }

    fn names(self) -> Vec<(String, String)> {
        let (root, path) = match self {
            Self::UserRun => (HKEY_CURRENT_USER, RUN),
            Self::MachineRun => (HKEY_LOCAL_MACHINE, RUN),
            Self::MachineRun32 => (HKEY_LOCAL_MACHINE, RUN32),
            Self::UserFolder | Self::MachineFolder => {
                let files = self.folder().and_then(|f| std::fs::read_dir(f).ok());
                return files
                    .into_iter()
                    .flatten()
                    .flatten()
                    .filter(|f| f.file_type().is_ok_and(|t| t.is_file()))
                    .map(|f| {
                        (
                            f.file_name().to_string_lossy().into_owned(),
                            f.path().to_string_lossy().into_owned(),
                        )
                    })
                    .filter(|(name, _)| !name.eq_ignore_ascii_case("desktop.ini"))
                    .collect();
            }
            Self::Package => return Vec::new(),
        };
        values(root, path)
            .into_iter()
            .filter(|(name, kind, _)| {
                !name.is_empty() && (*kind == REG_SZ || *kind == REG_EXPAND_SZ)
            })
            .map(|(name, _, data)| (name, expand(&wide(&data))))
            .collect()
    }
}

fn shortcut_target(path: &str) -> Option<String> {
    unsafe {
        let ready = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let found = (|| {
            let link: IShellLinkW =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
            link.cast::<IPersistFile>()
                .ok()?
                .Load(&HSTRING::from(path), STGM_READ)
                .ok()?;
            let mut target = [0u16; 1024];
            link.GetPath(&mut target, std::ptr::null_mut(), 0).ok()?;
            let end = target.iter().position(|c| *c == 0)?;
            (end > 0).then(|| String::from_utf16_lossy(&target[..end]))
        })();
        if ready.is_ok() {
            CoUninitialize();
        }
        found
    }
}

fn package_name(family: &str) -> String {
    let short = || {
        let id = family.split('_').next().unwrap_or(family);
        id.split_once('.').map_or(id, |(_, name)| name).to_string()
    };
    let Some((id, publisher)) = family.rsplit_once('_') else {
        return short();
    };
    let text = subkeys(HKEY_CURRENT_USER, PACKAGES)
        .into_iter()
        .find(|full| {
            full.starts_with(&format!("{id}_")) && full.ends_with(&format!("__{publisher}"))
        })
        .and_then(|full| {
            values(HKEY_CURRENT_USER, &format!("{PACKAGES}\\{full}"))
                .into_iter()
                .find(|(name, ..)| name == "DisplayName")
        })
        .map(|(_, _, data)| wide(&data));
    match text {
        Some(text) if text.starts_with('@') => {
            let mut out = [0u16; 512];
            if unsafe { SHLoadIndirectString(&HSTRING::from(text), &mut out, None) }.is_err() {
                return short();
            }
            let end = out.iter().position(|c| *c == 0).unwrap_or(out.len());
            String::from_utf16_lossy(&out[..end])
        }
        Some(text) if !text.is_empty() => text,
        _ => short(),
    }
}

fn packaged() -> Vec<Item> {
    let mut out = Vec::new();
    for family in subkeys(HKEY_CURRENT_USER, PACKAGED) {
        for task in subkeys(HKEY_CURRENT_USER, &format!("{PACKAGED}\\{family}")) {
            let state = values(HKEY_CURRENT_USER, &format!("{PACKAGED}\\{family}\\{task}"))
                .into_iter()
                .find(|(name, kind, data)| {
                    name == "State" && *kind == REG_DWORD && data.len() == 4
                });
            if let Some((_, _, data)) = state {
                out.push(Item {
                    name: package_name(&family),
                    entry: Entry {
                        place: Place::Package,
                        key: format!("{family}\\{task}"),
                    },
                    company: None,
                    path: None,
                    missing: false,
                    on: matches!(data[0], 2 | 4),
                    needs_helper: false,
                });
            }
        }
    }
    out
}

pub fn list() -> Vec<Item> {
    let mut out = Vec::new();
    for place in [
        Place::UserRun,
        Place::MachineRun,
        Place::MachineRun32,
        Place::UserFolder,
        Place::MachineFolder,
    ] {
        let off = place.switched_off();
        for (key, command) in place.names() {
            let in_folder = place.folder().is_some();
            let path = if in_folder {
                shortcut_target(&command).or(Some(command))
            } else {
                program(&command)
            };
            let name = if in_folder {
                Path::new(&key)
                    .file_stem()
                    .map_or(key.clone(), |s| s.to_string_lossy().into_owned())
            } else {
                key.clone()
            };
            out.push(Item {
                on: !off.contains(&key.to_lowercase()),
                name,
                company: path.as_deref().and_then(|p| read_file_info(p).company),
                missing: path
                    .as_deref()
                    .is_some_and(|p| p.contains(':') && !Path::new(p).exists()),
                path,
                needs_helper: place.needs_helper(),
                entry: Entry { place, key },
            });
        }
    }
    out.extend(packaged());
    out.sort_by_key(|i| i.name.to_lowercase());
    out
}

fn set_value(root: HKEY, path: &str, name: &str, kind: REG_VALUE_TYPE, data: &[u8]) -> Result<()> {
    check(unsafe {
        RegSetKeyValueW(
            root,
            &HSTRING::from(path),
            &HSTRING::from(name),
            kind.0,
            Some(data.as_ptr().cast()),
            data.len() as u32,
        )
    })
}

pub fn exists(entry: &Entry) -> bool {
    match entry.place {
        Place::Package => packaged().iter().any(|i| &i.entry == entry),
        place => place.names().iter().any(|(key, _)| key == &entry.key),
    }
}

pub fn switch(entry: &Entry, on: bool) -> Result<()> {
    let Some((root, list)) = entry.place.approved() else {
        let state: u32 = if on { 2 } else { 1 };
        return set_value(
            HKEY_CURRENT_USER,
            &format!("{PACKAGED}\\{}", entry.key),
            "State",
            REG_DWORD,
            &state.to_le_bytes(),
        );
    };
    let mut data = [0u8; 12];
    data[0] = if on { 2 } else { 3 };
    if !on {
        let now = unsafe { GetSystemTimeAsFileTime() };
        data[4..8].copy_from_slice(&now.dwLowDateTime.to_le_bytes());
        data[8..].copy_from_slice(&now.dwHighDateTime.to_le_bytes());
    }
    set_value(
        root,
        &format!("{APPROVED}\\{list}"),
        &entry.key,
        REG_BINARY,
        &data,
    )
}

const OWN_NAME: &str = "Vigil";

pub fn starts_with_windows() -> bool {
    let entry = Entry {
        place: Place::UserRun,
        key: OWN_NAME.into(),
    };
    exists(&entry)
        && !Place::UserRun
            .switched_off()
            .contains(&OWN_NAME.to_lowercase())
}

pub fn start_with_windows(exe: &Path, on: bool) -> Result<()> {
    use windows::Win32::System::Registry::RegDeleteKeyValueW;
    if !on {
        if starts_with_windows() {
            check(unsafe {
                RegDeleteKeyValueW(
                    HKEY_CURRENT_USER,
                    &HSTRING::from(RUN),
                    &HSTRING::from(OWN_NAME),
                )
            })?;
        }
        return Ok(());
    }
    let command: Vec<u8> = format!("\"{}\" --tray", exe.display())
        .encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect();
    set_value(HKEY_CURRENT_USER, RUN, OWN_NAME, REG_SZ, &command)?;
    switch(
        &Entry {
            place: Place::UserRun,
            key: OWN_NAME.into(),
        },
        true,
    )
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Impact {
    pub path: String,
    pub cpu_ms: u64,
    pub disk: u64,
}

pub fn impacts(xml: &str) -> Vec<Impact> {
    let inside = |text: &str, tag: &str| -> Option<u64> {
        let start = text.find(&format!("<{tag}"))?;
        let open = start + text[start..].find('>')? + 1;
        let close = open + text[open..].find('<')?;
        text[open..close].trim().parse().ok()
    };
    xml.split("<Process ")
        .skip(1)
        .filter_map(|part| {
            let name = part.split("Name=\"").nth(1)?.split('"').next()?;
            Some(Impact {
                path: name.replace("&amp;", "&"),
                cpu_ms: inside(part, "CpuUsage")? / 1000,
                disk: inside(part, "DiskUsage")?,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_program_in_a_command() {
        let cases = [
            (r#""C:\A B\a.exe" --x"#, r"C:\A B\a.exe"),
            (r"C:\Program Files\S\s.exe ", r"C:\Program Files\S\s.exe"),
            (r"C:\O+C\O.EXE --open", r"C:\O+C\O.EXE"),
            ("rundll32 a.dll", "rundll32"),
        ];
        for (command, expected) in cases {
            assert_eq!(program(command).as_deref(), Some(expected));
        }
    }

    #[test]
    fn reads_what_windows_measured_at_sign_in() {
        let xml = r#"<StartupData><Process Name="C:\A &amp; B\a.exe" PID="1" StartedInTraceSec="4.1">
            <StartTime>x</StartTime><DiskUsage Units="bytes">3500000</DiskUsage><CpuUsage Units="us">1250000</CpuUsage></Process>
            <Process Name="broken"></Process></StartupData>"#;
        assert_eq!(
            impacts(xml),
            [Impact {
                path: r"C:\A & B\a.exe".into(),
                cpu_ms: 1250,
                disk: 3_500_000
            }]
        );
    }

    #[test]
    fn switching_an_own_entry_off_and_on() {
        let name = format!("VigilTest{}", std::process::id());
        let entry = Entry {
            place: Place::UserRun,
            key: name.clone(),
        };
        let command: Vec<u8> = "C:\\none\\vigiltest.exe"
            .encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect();
        set_value(HKEY_CURRENT_USER, RUN, &name, REG_SZ, &command).unwrap();
        let on = || list().into_iter().find(|i| i.entry == entry).map(|i| i.on);
        let first = on();
        switch(&entry, false).unwrap();
        let second = on();
        switch(&entry, true).unwrap();
        let third = on();
        unsafe {
            use windows::Win32::System::Registry::RegDeleteKeyValueW;
            for path in [RUN.to_string(), format!("{APPROVED}\\Run")] {
                _ = RegDeleteKeyValueW(
                    HKEY_CURRENT_USER,
                    &HSTRING::from(path),
                    &HSTRING::from(&name),
                );
            }
        }
        assert_eq!(
            (first, second, third),
            (Some(true), Some(false), Some(true))
        );
        assert_eq!(on(), None);
    }
}
