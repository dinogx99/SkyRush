//! Two things Windows keeps for this program: the user's API keys
//! (Credential Manager, encrypted for this Windows account) and whether it
//! starts when they sign in (the Run key of their own registry).

use std::ffi::c_void;

use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::Security::Credentials::{
    CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredFree, CredReadW, CredWriteW,
};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};
use windows::core::{HSTRING, PCWSTR, PWSTR, w};

const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const NAME: PCWSTR = w!("SkyRush");

fn target(provider: &str) -> HSTRING {
    HSTRING::from(format!("SkyRush/{provider}"))
}

/// The key the user saved for `provider`.
pub fn key(provider: &str) -> Option<String> {
    let mut found: *mut CREDENTIALW = std::ptr::null_mut();
    // SAFETY: a valid out pointer; Windows' copy is read once and freed.
    unsafe {
        CredReadW(&target(provider), CRED_TYPE_GENERIC, None, &mut found).ok()?;
        let c = &*found;
        let bytes = std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize).to_vec();
        CredFree(found as *const c_void);
        String::from_utf8(bytes).ok().filter(|k| !k.is_empty())
    }
}

pub fn keep_key(provider: &str, key: &str) -> Result<(), String> {
    let mut name: Vec<u16> = target(provider).to_vec();
    name.push(0);
    let mut secret = key.as_bytes().to_vec();
    let c = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: PWSTR(name.as_mut_ptr()),
        CredentialBlobSize: secret.len() as u32,
        CredentialBlob: secret.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        ..Default::default()
    };
    // SAFETY: the buffers outlive the call, which copies them.
    let kept = unsafe { CredWriteW(&c, 0) };
    secret.fill(0);
    kept.map_err(|e| e.message())
}

pub fn starts_with_windows() -> bool {
    // SAFETY: only asks whether the value is there.
    unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN, NAME, RRF_RT_REG_SZ, None, None, None) == ERROR_SUCCESS }
}

pub fn start_with_windows(on: bool) -> Result<(), String> {
    let done = if on {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let line: Vec<u16> = format!("\"{}\"\0", exe.display()).encode_utf16().collect();
        let size = (line.len() * 2) as u32;
        // SAFETY: the buffer outlives the call, and `size` is its length.
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN,
                NAME,
                REG_SZ.0,
                Some(line.as_ptr() as *const c_void),
                size,
            )
        }
    } else {
        // SAFETY: removes this program's own value.
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME) }
    };
    done.ok().map_err(|e| e.message())
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Security::Credentials::CredDeleteW;

    #[test]
    fn a_key_is_kept_and_read_back() {
        let name = format!("test-{}", std::process::id());
        assert_eq!(key(&name), None);
        keep_key(&name, "made-up").unwrap();
        assert_eq!(key(&name).as_deref(), Some("made-up"));
        // SAFETY: the credential made above.
        unsafe { CredDeleteW(&target(&name), CRED_TYPE_GENERIC, None) }.unwrap();
        assert_eq!(key(&name), None);
    }
}
