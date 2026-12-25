//! Identity shared by the observer and the same-machine focus path.
use sha2::{Digest, Sha256};
use std::path::Path;

pub fn environment_id(machine: &str, uid: &str) -> String {
    base16ct::lower::encode_string(&Sha256::digest(format!("{machine}:{uid}")))[..16].to_owned()
}

/// A strong identity requires a platform machine ID and a resolved account.
pub fn local_environment_id() -> Option<String> {
    let uid = uzers::get_current_uid();
    let machine = platform_machine_id();
    (!machine.is_empty() && uzers::get_user_by_uid(uid).is_some())
        .then(|| environment_id(&machine, &uid.to_string()))
}

pub fn read_machine_id(paths: impl IntoIterator<Item = impl AsRef<Path>>) -> String {
    paths
        .into_iter()
        .filter_map(|p| std::fs::read_to_string(p).ok())
        .map(|s| s.trim().to_owned())
        .find(|s| !s.is_empty())
        .unwrap_or_default()
}

#[cfg(target_os = "linux")]
pub fn platform_machine_id() -> String {
    read_machine_id(["/etc/machine-id", "/var/lib/dbus/machine-id"])
}

#[cfg(target_os = "macos")]
pub fn platform_machine_id() -> String {
    use std::process::Command;
    if let Ok(output) = Command::new("sysctl").args(["-n", "kern.uuid"]).output() {
        let id = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        if output.status.success() && !id.is_empty() {
            return id;
        }
    }
    Command::new("ioreg")
        .args(["-rd1", "-c", "IOPlatformExpertDevice"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .find(|line| line.contains("IOPlatformUUID"))
                .and_then(|line| {
                    line.split_once('=')
                        .map(|(_, value)| value.trim().trim_matches('"').to_owned())
                })
        })
        .unwrap_or_default()
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub fn platform_machine_id() -> String {
    String::new()
}
