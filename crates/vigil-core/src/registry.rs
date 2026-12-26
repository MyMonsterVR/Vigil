use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{
    HKEY, HKEY_LOCAL_MACHINE, KEY_READ, REG_ROUTINE_FLAGS, RRF_RT_REG_DWORD, RRF_RT_REG_MULTI_SZ,
    RRF_RT_REG_QWORD, RRF_RT_REG_SZ, RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW,
};
use windows::core::{HSTRING, PWSTR};

fn read(key: &str, name: &str, kind: REG_ROUTINE_FLAGS, data: &mut [u8]) -> Option<usize> {
    let mut size = data.len() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            &HSTRING::from(key),
            &HSTRING::from(name),
            kind,
            None,
            Some(data.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    (status == ERROR_SUCCESS).then_some(size as usize)
}

pub fn number(key: &str, name: &str) -> Option<u64> {
    let mut data = [0u8; 8];
    read(key, name, RRF_RT_REG_DWORD | RRF_RT_REG_QWORD, &mut data)?;
    Some(u64::from_le_bytes(data))
}

pub fn texts(key: &str, name: &str) -> Vec<String> {
    let mut data = [0u8; 2048];
    let Some(size) = read(key, name, RRF_RT_REG_SZ | RRF_RT_REG_MULTI_SZ, &mut data) else {
        return Vec::new();
    };
    let wide: Vec<u16> = data[..size]
        .as_chunks()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .collect();
    wide.split(|c| *c == 0)
        .map(|part| String::from_utf16_lossy(part).trim().to_string())
        .filter(|part| !part.is_empty())
        .collect()
}

pub fn text(key: &str, name: &str) -> Option<String> {
    texts(key, name).into_iter().next()
}

pub fn subkeys(key: &str) -> Vec<String> {
    let mut handle = HKEY::default();
    let opened = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            &HSTRING::from(key),
            None,
            KEY_READ,
            &mut handle,
        )
    };
    if opened != ERROR_SUCCESS {
        return Vec::new();
    }
    let mut out = Vec::new();
    for index in 0.. {
        let mut name = [0u16; 256];
        let mut length = name.len() as u32;
        let status = unsafe {
            RegEnumKeyExW(
                handle,
                index,
                Some(PWSTR(name.as_mut_ptr())),
                &mut length,
                None,
                None,
                None,
                None,
            )
        };
        if status != ERROR_SUCCESS {
            break;
        }
        out.push(String::from_utf16_lossy(&name[..length as usize]));
    }
    unsafe { _ = RegCloseKey(handle) };
    out
}
