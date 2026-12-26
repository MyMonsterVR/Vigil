use std::ffi::c_void;

use serde::Serialize;
use windows::Win32::Foundation::{HANDLE, HWND, TRUST_E_NOSIGNATURE};
use windows::Win32::Security::Cryptography::Catalog::{
    CATALOG_INFO, CryptCATAdminAcquireContext2, CryptCATAdminCalcHashFromFileHandle2,
    CryptCATAdminEnumCatalogFromHash, CryptCATAdminReleaseCatalogContext,
    CryptCATAdminReleaseContext, CryptCATCatalogInfoFromContext,
};
use windows::Win32::Security::Cryptography::{
    CERT_CONTEXT, CERT_NAME_SIMPLE_DISPLAY_TYPE, CertGetNameStringW,
};
use windows::Win32::Security::WinTrust::{
    WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_CATALOG_INFO, WINTRUST_DATA, WINTRUST_DATA_0,
    WINTRUST_FILE_INFO, WTD_CACHE_ONLY_URL_RETRIEVAL, WTD_CHOICE_CATALOG, WTD_CHOICE_FILE,
    WTD_REVOKE_NONE, WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE,
    WTHelperGetProvCertFromChain, WTHelperGetProvSignerFromChain, WTHelperProvDataFromStateData,
    WinVerifyTrust,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_GENERIC_READ, FILE_SHARE_DELETE, FILE_SHARE_READ,
    FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::core::{HSTRING, PCWSTR, w};

use crate::handle::Handle;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "state", content = "by")]
pub enum Signature {
    Valid(String),
    Broken,
    Missing,
    Unknown,
}

const NO_WINDOW: HWND = HWND(-1isize as *mut c_void);

fn verify(choice: u32, info: WINTRUST_DATA_0) -> Signature {
    let mut data = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: windows::Win32::Security::WinTrust::WINTRUST_DATA_UNION_CHOICE(choice),
        Anonymous: info,
        dwStateAction: WTD_STATEACTION_VERIFY,
        dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL,
        ..Default::default()
    };
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    let result = unsafe { WinVerifyTrust(NO_WINDOW, &mut action, (&raw mut data).cast()) };
    let signature = match result {
        0 => Signature::Valid(unsafe { signer(data.hWVTStateData) }.unwrap_or_default()),
        code if code == TRUST_E_NOSIGNATURE.0 => Signature::Missing,
        _ => Signature::Broken,
    };
    data.dwStateAction = WTD_STATEACTION_CLOSE;
    unsafe { WinVerifyTrust(NO_WINDOW, &mut action, (&raw mut data).cast()) };
    signature
}

unsafe fn signer(state: HANDLE) -> Option<String> {
    unsafe {
        let provider = WTHelperProvDataFromStateData(state);
        if provider.is_null() {
            return None;
        }
        let signer = WTHelperGetProvSignerFromChain(provider, 0, false, 0);
        if signer.is_null() {
            return None;
        }
        let certificate = WTHelperGetProvCertFromChain(signer, 0);
        if certificate.is_null() {
            return None;
        }
        let context: *const CERT_CONTEXT = (*certificate).pCert;
        let mut name = [0u16; 256];
        let length = CertGetNameStringW(
            context,
            CERT_NAME_SIMPLE_DISPLAY_TYPE,
            0,
            None,
            Some(&mut name),
        );
        (length > 1).then(|| String::from_utf16_lossy(&name[..length as usize - 1]))
    }
}

fn in_catalog(path: &HSTRING) -> Option<Signature> {
    unsafe {
        let file = Handle(
            CreateFileW(
                path,
                FILE_GENERIC_READ.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                None,
                OPEN_EXISTING,
                FILE_FLAGS_AND_ATTRIBUTES(0),
                None,
            )
            .ok()?,
        );
        let mut admin = 0isize;
        CryptCATAdminAcquireContext2(&mut admin, None, w!("SHA256"), None, None).ok()?;
        let found = (|| {
            let mut hash = [0u8; 64];
            let mut length = hash.len() as u32;
            CryptCATAdminCalcHashFromFileHandle2(
                admin,
                file.0,
                &mut length,
                Some(hash.as_mut_ptr()),
                None,
            )
            .ok()?;
            let hash = &hash[..length as usize];
            let context = CryptCATAdminEnumCatalogFromHash(admin, hash, None, None);
            if context == 0 {
                return None;
            }
            let mut catalog = CATALOG_INFO {
                cbStruct: size_of::<CATALOG_INFO>() as u32,
                ..Default::default()
            };
            let known = CryptCATCatalogInfoFromContext(context, &mut catalog, 0);
            _ = CryptCATAdminReleaseCatalogContext(admin, context, 0);
            known.ok()?;
            let tag: String = hash.iter().map(|b| format!("{b:02X}")).collect();
            let tag = HSTRING::from(tag);
            let mut info = WINTRUST_CATALOG_INFO {
                cbStruct: size_of::<WINTRUST_CATALOG_INFO>() as u32,
                pcwszCatalogFilePath: PCWSTR(catalog.wszCatalogFile.as_ptr()),
                pcwszMemberTag: PCWSTR(tag.as_ptr()),
                pcwszMemberFilePath: PCWSTR(path.as_ptr()),
                hMemberFile: file.0,
                pbCalculatedFileHash: hash.as_ptr().cast_mut(),
                cbCalculatedFileHash: hash.len() as u32,
                hCatAdmin: admin,
                ..Default::default()
            };
            Some(verify(
                WTD_CHOICE_CATALOG.0,
                WINTRUST_DATA_0 {
                    pCatalog: &raw mut info,
                },
            ))
        })();
        _ = CryptCATAdminReleaseContext(admin, 0);
        found
    }
}

pub fn of(path: &str) -> Signature {
    if !std::path::Path::new(path).is_file() {
        return Signature::Unknown;
    }
    let path = HSTRING::from(path);
    let mut file = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: PCWSTR(path.as_ptr()),
        ..Default::default()
    };
    match verify(
        WTD_CHOICE_FILE.0,
        WINTRUST_DATA_0 {
            pFile: &raw mut file,
        },
    ) {
        Signature::Missing => in_catalog(&path).unwrap_or(Signature::Missing),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_signed_catalog_signed_and_unsigned_apart() {
        let microsoft = |path: &str| match of(path) {
            Signature::Valid(by) => assert!(by.starts_with("Microsoft"), "{path}: {by}"),
            other => panic!("{path}: {other:?}"),
        };
        microsoft(r"C:\Windows\explorer.exe");
        microsoft(r"C:\Windows\System32\cmd.exe");
        let me = std::env::current_exe().unwrap();
        assert_eq!(of(&me.to_string_lossy()), Signature::Missing);
        assert_eq!(of(r"C:\none.exe"), Signature::Unknown);
    }
}
