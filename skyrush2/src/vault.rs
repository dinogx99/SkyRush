//! The keys of the companies, in the safe of Windows (Credential Manager),
//! closed for everybody but this Windows account.

use windows::Win32::Security::Credentials::*;
use windows::core::{HSTRING, PWSTR};

/// A key on its way from the owner's field to the safe. It cannot be printed.
#[derive(Clone, PartialEq)]
pub struct Secret(pub String);

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("(a key)")
    }
}

fn place(firm: &str) -> HSTRING {
    HSTRING::from(format!("SkyRush/{firm}"))
}

pub fn get(firm: &str) -> Option<Secret> {
    let mut found: *mut CREDENTIALW = std::ptr::null_mut();
    // SAFETY: Windows' copy is read once and given back.
    unsafe {
        CredReadW(&place(firm), CRED_TYPE_GENERIC, None, &mut found).ok()?;
        let c = &*found;
        let b = if c.CredentialBlob.is_null() { Vec::new() } else { std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize).to_vec() };
        CredFree(found.cast());
        String::from_utf8(b).ok().filter(|k| !k.is_empty()).map(Secret)
    }
}

pub fn keep(firm: &str, key: &Secret) -> Result<(), String> {
    let mut name: Vec<u16> = place(firm).to_vec();
    name.push(0);
    let mut b = key.0.as_bytes().to_vec();
    let c = CREDENTIALW { Type: CRED_TYPE_GENERIC, TargetName: PWSTR(name.as_mut_ptr()), CredentialBlobSize: b.len() as u32, CredentialBlob: b.as_mut_ptr(), Persist: CRED_PERSIST_LOCAL_MACHINE, ..Default::default() };
    // SAFETY: both buffers outlive the call, which copies them.
    let r = unsafe { CredWriteW(&c, 0) };
    b.fill(0);
    r.map_err(|e| e.message())
}

pub fn forget(firm: &str) {
    // SAFETY: a name that ends.
    let _ = unsafe { CredDeleteW(&place(firm), CRED_TYPE_GENERIC, None) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_kept_found_and_forgotten_and_never_printed() {
        let name = format!("unit-test-{}", std::process::id());
        assert!(get(&name).is_none());
        keep(&name, &Secret("not a real one".into())).unwrap();
        assert_eq!(get(&name).unwrap().0, "not a real one");
        assert_eq!(format!("{:?}", get(&name).unwrap()), "(a key)");
        forget(&name);
        assert!(get(&name).is_none());
    }
}
