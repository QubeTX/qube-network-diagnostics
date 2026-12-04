//! Local Windows Installer evidence. Logs can contain account names and paths;
//! create their directory with a protected DACL before Windows Installer opens
//! a file. Never upload them or prune anything outside our exact file allowlist.

use super::{MSI_CORPORATE_ASSET, MSI_GLOBAL_ASSET};
use std::ffi::c_void;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr;
use std::time::{Duration, SystemTime};

const PREFIX: &str = "nd300-update-log-";
const MAX_SESSIONS: usize = 8;
const MAX_AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);

#[repr(C)]
struct SecurityAttributes {
    length: u32,
    descriptor: *mut c_void,
    inherit_handle: i32,
}

#[link(name = "advapi32")]
extern "system" {
    fn OpenProcessToken(process: *mut c_void, access: u32, token: *mut *mut c_void) -> i32;
    fn GetTokenInformation(
        token: *mut c_void,
        class: u32,
        information: *mut c_void,
        length: u32,
        required: *mut u32,
    ) -> i32;
    fn ConvertSidToStringSidW(sid: *mut c_void, text: *mut *mut u16) -> i32;
    fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
        text: *const u16,
        revision: u32,
        descriptor: *mut *mut c_void,
        size: *mut u32,
    ) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentProcess() -> *mut c_void;
    fn CloseHandle(handle: *mut c_void) -> i32;
    fn LocalFree(memory: *mut c_void) -> *mut c_void;
    fn CreateDirectoryW(path: *const u16, security: *const SecurityAttributes) -> i32;
}

fn wide(value: &std::ffi::OsStr) -> Vec<u16> {
    value.encode_wide().chain(Some(0)).collect()
}

fn caller_sid() -> io::Result<String> {
    unsafe {
        let mut token = ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), 0x0008, &mut token) == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut required = 0;
        GetTokenInformation(token, 1, ptr::null_mut(), 0, &mut required);
        let mut buffer = vec![0u8; required as usize];
        let result = GetTokenInformation(
            token,
            1,
            buffer.as_mut_ptr().cast(),
            required,
            &mut required,
        );
        let error = io::Error::last_os_error();
        CloseHandle(token);
        if result == 0 {
            return Err(error);
        }
        // TOKEN_USER starts with SID_AND_ATTRIBUTES, whose first field is PSID.
        let sid = ptr::read_unaligned(buffer.as_ptr().cast::<*mut c_void>());
        let mut text = ptr::null_mut();
        if ConvertSidToStringSidW(sid, &mut text) == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut length = 0;
        while *text.add(length) != 0 {
            length += 1;
        }
        let sid = String::from_utf16_lossy(std::slice::from_raw_parts(text, length));
        LocalFree(text.cast());
        Ok(sid)
    }
}

fn create_private_directory(path: &Path) -> io::Result<()> {
    let sid = caller_sid()?;
    // Explicit caller SID also gives the caller access when the elevated MSI
    // service creates a SYSTEM-owned log. OICI propagates to the known files.
    let sddl = format!("D:P(A;OICI;FA;;;{sid})(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)");
    unsafe {
        let mut descriptor = ptr::null_mut();
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            wide(sddl.as_ref()).as_ptr(),
            1,
            &mut descriptor,
            ptr::null_mut(),
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        let attributes = SecurityAttributes {
            length: std::mem::size_of::<SecurityAttributes>() as u32,
            descriptor,
            inherit_handle: 0,
        };
        let result = CreateDirectoryW(wide(path.as_os_str()).as_ptr(), &attributes);
        let error = io::Error::last_os_error();
        LocalFree(descriptor);
        if result == 0 {
            Err(error)
        } else {
            Ok(())
        }
    }
}

pub(super) struct InstallerLog {
    asset: &'static str,
    directory: PathBuf,
    active_lock: Option<std::fs::File>,
}

impl InstallerLog {
    pub(super) fn create(asset: &'static str) -> io::Result<Self> {
        let base = std::env::temp_dir();
        Self::create_in(&base, asset)
    }

    fn create_in(base: &Path, asset: &'static str) -> io::Result<Self> {
        use std::os::windows::fs::OpenOptionsExt;
        if !matches!(asset, MSI_GLOBAL_ASSET | MSI_CORPORATE_ASSET) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "unknown MSI asset",
            ));
        }
        prune(base, SystemTime::now());
        let directory = base.join(format!("{PREFIX}{:032x}", rand::random::<u128>()));
        create_private_directory(&directory)?;
        let active_lock = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .share_mode(0)
            .open(directory.join("active.lock"))?;
        Ok(Self {
            asset,
            directory,
            active_lock: Some(active_lock),
        })
    }

    pub(super) fn log_path(&self) -> PathBuf {
        self.directory.join("actions.log")
    }

    pub(super) fn installer_path(&self) -> PathBuf {
        // Secure Repair records the source filename and needs the same name on later repairs.
        self.directory.join(self.asset)
    }

    pub(super) fn record(&self, elapsed: Duration, exit_code: Option<i32>, interrupted: bool) {
        let evidence = serde_json::json!({
            "action": "msi_update",
            "elapsed_seconds": elapsed.as_secs_f64(),
            "exit_code": exit_code,
            "cancellation_requested": interrupted,
            "recorded_at": chrono::Utc::now().to_rfc3339(),
        });
        let _ = std::fs::write(
            self.directory.join("timing.json"),
            serde_json::to_vec_pretty(&evidence).unwrap_or_default(),
        );
    }
}

impl Drop for InstallerLog {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(self.installer_path());
        self.active_lock.take();
        let _ = std::fs::remove_file(self.directory.join("active.lock"));
    }
}

fn session_name(name: &str) -> bool {
    name.strip_prefix(PREFIX)
        .is_some_and(|suffix| suffix.len() == 32 && suffix.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn prune(base: &Path, now: SystemTime) {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    let Ok(entries) = std::fs::read_dir(base) else {
        return;
    };
    let mut sessions: Vec<_> = entries
        .flatten()
        .filter_map(|entry| {
            if !session_name(&entry.file_name().to_string_lossy()) {
                return None;
            }
            let metadata = entry.metadata().ok()?;
            // Never follow a junction/symlink when considering retention.
            if !metadata.is_dir() || metadata.file_attributes() & 0x400 != 0 {
                return None;
            }
            Some((entry.path(), metadata.modified().ok()?))
        })
        .collect();
    sessions.sort_by_key(|(_, modified)| std::cmp::Reverse(*modified));
    for (index, (directory, modified)) in sessions.into_iter().enumerate() {
        if index < MAX_SESSIONS - 1 && now.duration_since(modified).unwrap_or_default() < MAX_AGE {
            continue;
        }
        // Only a live process's exclusive handle protects a session. A crash
        // can leave staging files behind; those still expire under retention.
        let lock = match std::fs::OpenOptions::new()
            .write(true)
            .share_mode(0)
            .open(directory.join("active.lock"))
        {
            Ok(lock) => Some(lock),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(_) => continue,
        };
        drop(lock);
        for filename in [
            "actions.log",
            "timing.json",
            "installer.msi",
            MSI_GLOBAL_ASSET,
            MSI_CORPORATE_ASSET,
            "active.lock",
        ] {
            let _ = std::fs::remove_file(directory.join(filename));
        }
        let _ = std::fs::remove_dir(directory);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_retention_names_are_strict() {
        assert!(session_name(&format!("{PREFIX}{}", "a".repeat(32))));
        assert!(!session_name("nd300-update-log-../important"));
        assert!(!session_name(&format!("other-{}", "a".repeat(32))));
    }

    #[test]
    fn installer_logs_have_unique_directories_and_retention_is_narrow() {
        let base =
            std::env::temp_dir().join(format!("nd300-log-test-{:032x}", rand::random::<u128>()));
        std::fs::create_dir(&base).unwrap();
        let first = InstallerLog::create_in(&base, MSI_GLOBAL_ASSET).unwrap();
        let second = InstallerLog::create_in(&base, MSI_CORPORATE_ASSET).unwrap();
        assert_eq!(
            first.installer_path(),
            first.directory.join(MSI_GLOBAL_ASSET)
        );
        assert_eq!(
            second.installer_path(),
            second.directory.join(MSI_CORPORATE_ASSET)
        );
        assert!(InstallerLog::create_in(&base, "../unexpected.msi").is_err());
        assert_ne!(first.directory, second.directory);
        first.record(Duration::from_secs(11), Some(1602), true);
        assert!(first.directory.join("timing.json").is_file());
        let first_directory = first.directory.clone();
        let second_directory = second.directory.clone();
        let unrelated = first.directory.join("unrelated.txt");
        std::fs::write(&unrelated, b"retain").unwrap();
        // Active transactions stay intact, even outside the retention age.
        prune(
            first.directory.parent().unwrap(),
            SystemTime::now() + MAX_AGE + Duration::from_secs(1),
        );
        assert!(first.directory.join("timing.json").exists());
        drop(first);
        drop(second);
        prune(&base, SystemTime::now() + MAX_AGE + Duration::from_secs(1));
        assert!(unrelated.is_file());
        assert!(!first_directory.join("timing.json").exists());
        std::fs::remove_file(unrelated).unwrap();
        std::fs::remove_dir(&first_directory).unwrap();
        assert!(!second_directory.exists());
        std::fs::remove_dir(base).unwrap();
    }

    #[test]
    fn private_log_acl_is_protected_and_has_only_caller_system_and_admin() {
        let base = std::env::temp_dir().join(format!(
            "nd300-log-acl-test-{:032x}",
            rand::random::<u128>()
        ));
        std::fs::create_dir(&base).unwrap();
        let session = InstallerLog::create_in(&base, MSI_GLOBAL_ASSET).unwrap();
        let path = session.directory.to_string_lossy().replace('\'', "''");
        let script = format!(
            "$a=Get-Acl -LiteralPath '{path}'; $allowed=@([Security.Principal.WindowsIdentity]::GetCurrent().User.Value,'S-1-5-18','S-1-5-32-544'); $rules=@($a.GetAccessRules($true,$true,[Security.Principal.SecurityIdentifier])); if(-not $a.AreAccessRulesProtected -or $rules.Count -ne 3 -or @($rules | Where-Object {{$_.IdentityReference.Value -notin $allowed}}).Count -ne 0){{exit 1}}"
        );
        let output = crate::platform::system_std_command("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .output()
            .unwrap();
        assert!(output.status.success(), "private ACL verification failed");
        drop(session);
        for entry in std::fs::read_dir(&base).unwrap() {
            std::fs::remove_dir(entry.unwrap().path()).unwrap();
        }
        std::fs::remove_dir(base).unwrap();
    }
}
