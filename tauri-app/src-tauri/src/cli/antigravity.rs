use super::{basename_is, canonical_local, executable, stamp, Discovery, Managed, Stamp};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::mem::size_of;
use std::os::windows::{ffi::OsStrExt, io::AsRawHandle};
use std::path::Path;
use std::ptr::null_mut;
use std::sync::Mutex;
use windows_sys::Win32::Security::{Cryptography::*, WinTrust::*};

// Cache by open-file identity, size and modification time, not the PATH string.
static PROOFS: Mutex<Vec<(Stamp, bool)>> = Mutex::new(Vec::new());
const PREFIX_LIMIT: usize = 8 * 1024 * 1024;

fn has_cli_markers(file: &mut File) -> Option<bool> {
    // Go releases observed on Windows put both independent CLI labels in .rdata.
    // Seek directly to that section and cap reads instead of scanning a 300 MB file.
    file.seek(SeekFrom::Start(60)).ok()?;
    let mut offset = [0; 4];
    file.read_exact(&mut offset).ok()?;
    file.seek(SeekFrom::Start(u32::from_le_bytes(offset).into()))
        .ok()?;
    let mut coff = [0; 24];
    file.read_exact(&mut coff).ok()?;
    if coff[..4] != *b"PE\0\0" {
        return Some(false);
    }
    let sections = u16::from_le_bytes(coff[6..8].try_into().ok()?);
    if sections > 96 {
        return Some(false);
    }
    let opt = u16::from_le_bytes(coff[20..22].try_into().ok()?);
    file.seek(SeekFrom::Current(i64::from(opt))).ok()?;
    for _ in 0..sections {
        let mut sec = [0; 40];
        file.read_exact(&mut sec).ok()?;
        if &sec[..8] != b".rdata\0\0" {
            continue;
        }
        let len = u32::from_le_bytes(sec[16..20].try_into().ok()?) as usize;
        let off = u32::from_le_bytes(sec[20..24].try_into().ok()?);
        let size = len.min(PREFIX_LIMIT);
        if u64::from(off) + size as u64 > file.metadata().ok()?.len() {
            return Some(false);
        }
        file.seek(SeekFrom::Start(u64::from(off))).ok()?;
        let mut data = vec![0; size];
        file.read_exact(&mut data).ok()?;
        return Some(
            [b"Antigravity CLI".as_slice(), b"antigravity-cli".as_slice()]
                .iter()
                .all(|needle| data.windows(needle.len()).any(|w| w == *needle)),
        );
    }
    Some(false)
}

fn google_signature(path: &Path, file: &File) -> bool {
    let name: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut info = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: name.as_ptr(),
        hFile: file.as_raw_handle(),
        pgKnownSubject: null_mut(),
    };
    let mut data = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut info },
        dwStateAction: WTD_STATEACTION_VERIFY,
        dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL,
        ..Default::default()
    };
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    // No UI, process launches or Internet access. Keep name, handle and state
    // alive while querying the verified primary signer, then close state.
    unsafe {
        let result = WinVerifyTrust(
            null_mut(),
            &mut action,
            (&mut data as *mut WINTRUST_DATA).cast(),
        );
        let trusted = if result == 0 {
            let provider = WTHelperProvDataFromStateData(data.hWVTStateData);
            let primary = if provider.is_null() {
                null_mut()
            } else {
                WTHelperGetProvSignerFromChain(provider, 0, 0, 0)
            };
            let cert = if primary.is_null() {
                null_mut()
            } else {
                WTHelperGetProvCertFromChain(primary, 0)
            };
            if cert.is_null() || (*cert).pCert.is_null() {
                false
            } else {
                let mut org = [0u16; 64];
                let length = CertGetNameStringW(
                    (*cert).pCert,
                    CERT_NAME_ATTR_TYPE,
                    0,
                    szOID_ORGANIZATION_NAME.cast(),
                    org.as_mut_ptr(),
                    org.len() as u32,
                ) as usize;
                length > 1
                    && length <= org.len()
                    && String::from_utf16_lossy(&org[..length - 1])
                        .eq_ignore_ascii_case("Google LLC")
            }
        } else {
            false
        };
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(
            null_mut(),
            &mut action,
            (&mut data as *mut WINTRUST_DATA).cast(),
        );
        trusted
    }
}

pub(super) fn detect(launcher: &Path, managed: &Managed) -> Option<(Discovery, u64)> {
    detect_checked(launcher, managed, google_signature)
}

pub(super) fn detect_checked(
    launcher: &Path,
    managed: &Managed,
    verify: impl FnOnce(&Path, &File) -> bool,
) -> Option<(Discovery, u64)> {
    // For a PATH alias, require both the launcher and physical binary to be agy.exe.
    if !basename_is(launcher, "agy.exe") {
        return None;
    }
    let target = canonical_local(launcher)?;
    if !basename_is(&target, "agy.exe") {
        return None;
    }
    let mut file = executable(&target)?;
    if managed.owns_executable(&target, &file) {
        return None;
    }
    let before = stamp(&file)?;
    let prior = PROOFS
        .lock()
        .ok()
        .and_then(|c| c.iter().find(|(s, _)| *s == before).map(|(_, ok)| *ok));
    let valid = match prior {
        Some(ok) => ok,
        None => {
            let ok = has_cli_markers(&mut file)? && verify(&target, &file);
            if stamp(&file)? != before {
                return None;
            }
            if let Ok(mut c) = PROOFS.lock() {
                if c.len() >= 16 {
                    c.remove(0);
                }
                c.push((before, ok));
            }
            ok
        }
    };
    if !valid || stamp(&file)? != before {
        return None;
    }
    Some((
        Discovery {
            owner: target,
            // Current agy builds don't expose version metadata; never run a file
            // discovered through PATH merely to obtain --version.
            version: String::new(),
            install_type: "独立 CLI · PATH",
            identity: Some(before.identity),
        },
        before.size / 1024,
    ))
}
