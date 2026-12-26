use std::io::Read;
use std::time::Duration;

use serde::Serialize;
use sha2::{Digest, Sha256};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::Security::Cryptography::{
    CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
};
use windows::core::PCWSTR;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", tag = "state")]
pub enum Verdict {
    Known {
        flagged: u32,
        total: u32,
        hash: String,
    },
    Unknown {
        hash: String,
    },
}

pub fn fingerprint(path: &str) -> Result<String, String> {
    let mut file =
        std::fs::File::open(path).map_err(|e| format!("Could not read the file: {e}"))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1024 * 1024];
    loop {
        match file.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => hasher.update(&buffer[..read]),
            Err(e) => return Err(format!("Could not read the file: {e}")),
        }
    }
    Ok(hex(&hasher.finalize()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok())
        .collect()
}

pub fn page(hash: &str) -> String {
    format!("https://www.virustotal.com/gui/file/{hash}")
}

fn verdict(hash: &str, body: &str) -> Option<Verdict> {
    let json: serde_json::Value = serde_json::from_str(body).ok()?;
    let stats = json
        .pointer("/data/attributes/last_analysis_stats")?
        .as_object()?;
    let count = |name: &str| stats.get(name).and_then(|v| v.as_u64()).unwrap_or(0) as u32;
    let flagged = count("malicious") + count("suspicious");
    Some(Verdict::Known {
        flagged,
        total: flagged + count("harmless") + count("undetected"),
        hash: hash.into(),
    })
}

pub fn look_up(hash: &str, key: &str) -> Result<Verdict, String> {
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .http_status_as_error(false)
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
        .new_agent();
    let mut response = agent
        .get(format!("https://www.virustotal.com/api/v3/files/{hash}"))
        .header("x-apikey", key)
        .call()
        .map_err(|_| "Could not reach VirusTotal. Check your connection.".to_string())?;
    match response.status().as_u16() {
        200 => {
            let body = response
                .body_mut()
                .with_config()
                .limit(8 * 1024 * 1024)
                .read_to_string()
                .map_err(|_| "VirusTotal did not finish its answer. Try again.".to_string())?;
            verdict(hash, &body).ok_or_else(|| "VirusTotal sent an answer Vigil can't read.".into())
        }
        404 => Ok(Verdict::Unknown { hash: hash.into() }),
        401 | 403 => Err("VirusTotal rejected your key. Check it in Settings.".into()),
        429 => Err("You reached VirusTotal's free limit. Try again in a minute.".into()),
        code => Err(format!("VirusTotal answered with error {code}.")),
    }
}

fn protect(data: &[u8], open: bool) -> Option<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32,
        pbData: data.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    unsafe {
        let flags = CRYPTPROTECT_UI_FORBIDDEN;
        if open {
            CryptUnprotectData(&input, None, None, None, None, flags, &mut output)
        } else {
            CryptProtectData(&input, PCWSTR::null(), None, None, None, flags, &mut output)
        }
        .ok()?;
        let out = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        _ = LocalFree(Some(HLOCAL(output.pbData.cast())));
        Some(out)
    }
}

pub fn seal(key: &str) -> Option<String> {
    protect(key.as_bytes(), false).map(|b| hex(&b))
}

pub fn unseal(text: &str) -> Option<String> {
    String::from_utf8(protect(&unhex(text)?, true)?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_sealed_for_this_user() {
        let sealed = seal("abc123").unwrap();
        assert!(!sealed.contains("abc123"));
        assert_eq!(unseal(&sealed).as_deref(), Some("abc123"));
        assert_eq!(unseal("zz"), None);
    }

    #[test]
    fn counts_flags() {
        let body = r#"{"data":{"attributes":{"last_analysis_stats":{"malicious":2,"suspicious":1,"harmless":0,"undetected":69,"timeout":4}}}}"#;
        assert_eq!(
            verdict("h", body),
            Some(Verdict::Known {
                flagged: 3,
                total: 72,
                hash: "h".into()
            })
        );
        assert_eq!(verdict("h", "{}"), None);
    }

    #[test]
    fn hashes_a_file() {
        let path = std::env::temp_dir().join(format!("vigil-hash-{}", std::process::id()));
        std::fs::write(&path, b"abc").unwrap();
        assert_eq!(
            fingerprint(&path.to_string_lossy()).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        _ = std::fs::remove_file(path);
    }
}
