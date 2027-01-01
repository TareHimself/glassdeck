//! Credential Manager: generic credentials, kept on this PC for this Windows user and never roamed.

use windows::Win32::Foundation::ERROR_NOT_FOUND;
use windows::Win32::Security::Credentials::{
    CRED_MAX_CREDENTIAL_BLOB_SIZE, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredEnumerateW, CredFree, CredReadW, CredWriteW,
};
use windows::core::{PCWSTR, PWSTR};

use crate::secrets::{NamePart, Secret, SecretError, SecretName, SecretStore, check_part, package_prefix};

type Result<T> = std::result::Result<T, SecretError>;

const LONGEST: usize = CRED_MAX_CREDENTIAL_BLOB_SIZE as usize;

pub struct Store;

impl SecretStore for Store {
    fn read(&self, name: &SecretName) -> Result<Option<Secret>> {
        let target = wide(&name.target());
        let mut credential: *mut CREDENTIALW = std::ptr::null_mut();
        // SAFETY: the target is NUL-terminated, and Windows fills `credential` with a block freed below.
        if not_found(unsafe { CredReadW(PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, None, &mut credential) }).map_err(refused("read", &name.target()))? {
            return Ok(None);
        }
        // SAFETY: CredReadW succeeded, so `credential` points at a credential whose blob has that many bytes.
        let blob = unsafe {
            let found = &*credential;
            let blob = if found.CredentialBlobSize == 0 { Vec::new() } else { std::slice::from_raw_parts(found.CredentialBlob, found.CredentialBlobSize as usize).to_vec() };
            CredFree(credential.cast());
            blob
        };
        let text = String::from_utf8(blob).map_err(|_| SecretError::NotText { secret: name.target() })?;
        Secret::new(text).map(Some)
    }

    fn write(&self, name: &SecretName, secret: &Secret) -> Result<()> {
        let bytes = secret.expose().as_bytes();
        if bytes.len() > LONGEST {
            return Err(SecretError::TooLong { bytes: bytes.len(), longest: LONGEST });
        }
        let mut target = wide(&name.target());
        let credential = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: PWSTR(target.as_mut_ptr()),
            CredentialBlobSize: bytes.len() as u32,
            CredentialBlob: bytes.as_ptr().cast_mut(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            ..Default::default()
        };
        // SAFETY: every pointer in `credential` outlives the call, and Windows only reads them.
        unsafe { CredWriteW(&credential, 0) }.map_err(refused("save", &name.target()))
    }

    fn delete(&self, name: &SecretName) -> Result<()> {
        delete(&name.target(), CRED_TYPE_GENERIC)
    }

    fn paths(&self, package: &str) -> Result<Vec<String>> {
        check_part(NamePart::Package, package)?;
        let prefix = package_prefix(package);
        let ours = targets(&prefix)?.into_iter().filter(|(_, kind)| *kind == CRED_TYPE_GENERIC);
        Ok(ours.filter_map(|(target, _)| target.strip_prefix(&prefix).map(str::to_owned)).collect())
    }

    fn delete_package(&self, package: &str) -> Result<()> {
        check_part(NamePart::Package, package)?;
        for (target, kind) in targets(&package_prefix(package))? {
            delete(&target, kind)?;
        }
        Ok(())
    }
}

fn delete(target: &str, kind: CRED_TYPE) -> Result<()> {
    let wide_target = wide(target);
    // SAFETY: the target is NUL-terminated.
    not_found(unsafe { CredDeleteW(PCWSTR(wide_target.as_ptr()), kind, None) }).map_err(refused("delete", target))?;
    Ok(())
}

/// Every credential whose name starts with `prefix`, and its type.
fn targets(prefix: &str) -> Result<Vec<(String, CRED_TYPE)>> {
    let filter = wide(&format!("{prefix}*"));
    let (mut count, mut credentials) = (0u32, std::ptr::null_mut::<*mut CREDENTIALW>());
    // SAFETY: the filter is NUL-terminated, and Windows fills `credentials` with a block freed below.
    if not_found(unsafe { CredEnumerateW(PCWSTR(filter.as_ptr()), None, &mut count, &mut credentials) }).map_err(refused("list", prefix))? {
        return Ok(Vec::new());
    }
    // SAFETY: CredEnumerateW succeeded, so `credentials` holds `count` credentials with NUL-terminated names.
    let found = unsafe {
        let found: std::result::Result<Vec<_>, _> = (0..count as usize).map(|i| (**credentials.add(i)).TargetName.to_string().map(|target| (target, (**credentials.add(i)).Type))).collect();
        CredFree(credentials.cast());
        found
    };
    found.map_err(refused("list", prefix))
}

/// For Windows refusing to do `doing` to `secret`.
fn refused<E: std::error::Error + Send + Sync + 'static>(doing: &'static str, secret: &str) -> impl FnOnce(E) -> SecretError + use<E> {
    let secret = secret.to_owned();
    move |error| SecretError::System { doing, secret, error: error.into() }
}

/// Whether Windows answered that there's no such credential, as an `Ok`.
fn not_found(result: windows::core::Result<()>) -> windows::core::Result<bool> {
    match result {
        Ok(()) => Ok(false),
        Err(e) if e.code() == ERROR_NOT_FOUND.to_hresult() => Ok(true),
        Err(e) => Err(e),
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credential_manager_behaves_like_a_store() {
        let package = format!("widget.test.glassdeck.secrets-{}", std::process::id());
        crate::secrets::tests::behaves_like_a_store(&Store, &package);
        let leftovers = targets(&package_prefix(&package)).unwrap();
        assert!(leftovers.is_empty(), "{:?}", leftovers.iter().map(|(target, _)| target).collect::<Vec<_>>());
    }

    #[test]
    fn a_secret_too_big_for_credential_manager_is_refused_by_size() {
        let name = SecretName::new("widget.test.glassdeck.too-big", "token").unwrap();
        let error = Store.write(&name, &Secret::new("x".repeat(3000)).unwrap()).unwrap_err().to_string();
        assert!(error.contains("2560") && error.contains("3000") && !error.contains("xxx"), "{error}");
    }
}
