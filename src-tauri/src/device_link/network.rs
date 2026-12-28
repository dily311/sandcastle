use super::{Error, Result};
use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    process::Command,
};

fn allowed(ip: &IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || (u32::from(*v4) >> 22 == u32::from(Ipv4Addr::new(100, 64, 0, 0)) >> 22),
        IpAddr::V6(v6) => v6.is_loopback() || v6.is_unique_local(),
    }
}

pub(super) fn addresses(raw: &[String]) -> Result<Vec<IpAddr>> {
    if raw.is_empty() || raw.len() > 32 {
        return Err(Error::Local("LINK_INVALID_ADDRESS"));
    }
    raw.iter()
        .map(|s| s.parse().ok().filter(allowed).ok_or(Error::Local("LINK_INVALID_ADDRESS")))
        .collect()
}

#[cfg(windows)]
fn hidden(program: &str) -> Command {
    use std::os::windows::process::CommandExt;
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let mut cmd = Command::new(std::path::Path::new(&root).join("System32").join(program));
    cmd.creation_flags(0x08000000);
    cmd
}

#[cfg(windows)]
pub(super) fn is_windows_public_network() -> bool {
    // Unknown profiles and query failures must never silently authorize a LAN bind.
    let result = hidden(r"WindowsPowerShell\v1.0\powershell.exe").args(["-NoProfile", "-NonInteractive", "-Command",
        "$ErrorActionPreference='Stop'; $profiles=@(Get-NetConnectionProfile); if (!$profiles.Count) { exit 1 }; foreach ($p in $profiles) { if ([int]$p.NetworkCategory -notin 1,2) { exit 1 } }"
    ]).output();
    !result.is_ok_and(|o| o.status.success())
}

#[cfg(not(windows))]
pub(super) fn is_windows_public_network() -> bool {
    false
}

pub(super) fn list_local_interfaces() -> Vec<IpAddr> {
    let mut ips = vec![IpAddr::V4(Ipv4Addr::LOCALHOST), IpAddr::V6(Ipv6Addr::LOCALHOST)];
    #[cfg(windows)]
    let output = hidden("ipconfig.exe").output();
    #[cfg(not(windows))]
    let output = Command::new("ip")
        .args(["-o", "addr", "show", "up"])
        .output()
        .or_else(|_| Command::new("ifconfig").output());
    if let Ok(output) = output {
        for line in String::from_utf8_lossy(&output.stdout).lines() {
            #[cfg(windows)]
            if !line.contains("IPv4") && !line.contains("IPv6") {
                continue;
            }
            #[cfg(not(windows))]
            if !line.split_whitespace().any(|word| matches!(word, "inet" | "inet6")) {
                continue;
            }
            if let Some(addr) = line
                .split_whitespace()
                .find_map(|word| word.split(['%', '/', '(']).next()?.parse::<IpAddr>().ok())
            {
                if allowed(&addr) && !ips.contains(&addr) {
                    ips.push(addr);
                }
            }
        }
    }
    ips
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restrict_addresses_to_local_unicast() {
        for ip in ["0.0.0.0", "::", "::ffff:127.0.0.1", "100.63.255.255", "100.128.0.0", "8.8.8.8", "evil.test"] {
            assert!(addresses(&[ip.into()]).is_err());
        }
        for ip in ["::1", "127.0.0.1", "10.0.0.1", "192.168.1.2", "fd00::1", "100.64.0.0", "100.127.255.255"] {
            assert!(addresses(&[ip.into()]).is_ok());
        }
    }
}
