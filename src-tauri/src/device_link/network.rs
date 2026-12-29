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

const MAX_SAVED_ADDRESSES: usize = 16;

/// Saved hosts hold IP literals only: a hostname could resolve outside the
/// local-unicast ranges that `allowed` enforces.
pub(super) fn saved_host_addresses(raw: &[String]) -> Result<Vec<IpAddr>> {
    if raw.len() > MAX_SAVED_ADDRESSES {
        return Err(Error::Local("LINK_INVALID_ADDRESS"));
    }
    let mut out: Vec<IpAddr> = Vec::new();
    for entry in raw {
        let trimmed = entry.trim();
        let literal = trimmed.strip_prefix('[').and_then(|s| s.strip_suffix(']')).unwrap_or(trimmed);
        let ip: IpAddr = literal.parse().ok().filter(allowed).ok_or(Error::Local("LINK_INVALID_ADDRESS"))?;
        if !out.contains(&ip) {
            out.push(ip);
        }
    }
    if out.is_empty() {
        return Err(Error::Local("LINK_INVALID_ADDRESS"));
    }
    Ok(out)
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

    #[test]
    fn saved_host_addresses_are_trimmed_deduplicated_local_ip_literals() {
        let raw = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        let ok = saved_host_addresses(&raw(&[" 192.168.0.12 ", "100.101.102.103", "192.168.0.12", "[fd00::5]"])).unwrap();
        assert_eq!(strings(&ok), ["192.168.0.12", "100.101.102.103", "fd00::5"]);
        for bad in [
            "https://192.168.0.12",
            "192.168.0.12/24",
            "192.168.0.12:37912",
            "192.168 .0.12",
            "192.168.\u{1b}0.12",
            "desktop.local",
            "8.8.8.8",
            "0.0.0.0",
            "",
            "   ",
        ] {
            assert!(saved_host_addresses(&raw(&["10.0.0.1", bad])).is_err(), "{bad:?}");
        }
        assert!(saved_host_addresses(&[]).is_err());
        let many: Vec<String> = (1..=17).map(|i| format!("10.0.0.{i}")).collect();
        assert!(saved_host_addresses(&many).is_err());
        assert_eq!(saved_host_addresses(&many[..16]).unwrap().len(), 16);
    }

    fn strings(ips: &[IpAddr]) -> Vec<String> {
        ips.iter().map(ToString::to_string).collect()
    }
}
