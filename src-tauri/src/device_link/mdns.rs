//! Pure-Rust RFC 6762 / RFC 6763 DNS-SD mDNS responder and browser for
//! `_sandcastle._tcp.local.` using zero external crates.
//!
//! Best-effort only: failures to bind multicast sockets on AP-isolated Wi-Fi,
//! locked-down sandboxes, or port 5353 collisions NEVER fail host startup or discovery.
use std::{
    collections::BTreeMap,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV4, UdpSocket as StdUdpSocket},
    time::{Duration, Instant},
};

use tokio::{net::UdpSocket, sync::watch, task::JoinHandle};

use crate::ipc::link_contract::LinkDiscoveredHostV1;

const MDNS_ADDR: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 251);
const MDNS_PORT: u16 = 5353;
const SERVICE_TYPE: &str = "_sandcastle._tcp.local";
const TYPE_A: u16 = 1;
const TYPE_PTR: u16 = 12;
const TYPE_TXT: u16 = 16;
const TYPE_AAAA: u16 = 28;
const TYPE_SRV: u16 = 33;
const TYPE_ANY: u16 = 255;
const CLASS_IN: u16 = 1;
const CLASS_FLUSH: u16 = 0x8000;
const DEFAULT_TTL: u32 = 120;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct MdnsAdvertisement {
    pub host_name: String,
    pub addresses: Vec<IpAddr>,
    pub port: u16,
    pub spki_prefix: String,
}

fn write_name(buf: &mut Vec<u8>, name: &str) {
    for label in name.trim_end_matches('.').split('.') {
        if label.is_empty() {
            continue;
        }
        let bytes = label.as_bytes();
        let len = bytes.len().min(63);
        buf.push(len as u8);
        buf.extend_from_slice(&bytes[..len]);
    }
    buf.push(0);
}

fn read_name(packet: &[u8], offset: &mut usize) -> Option<String> {
    let mut pos = *offset;
    let mut jumped = false;
    let mut labels = Vec::new();
    let mut jumps = 0u8;
    loop {
        let len = *packet.get(pos)?;
        if len == 0 {
            if !jumped {
                *offset = pos + 1;
            }
            break;
        }
        if (len & 0xC0) == 0xC0 {
            let next = *packet.get(pos + 1)?;
            let ptr = usize::from(len & 0x3F) << 8 | usize::from(next);
            if ptr >= packet.len() {
                return None;
            }
            if !jumped {
                *offset = pos + 2;
                jumped = true;
            }
            jumps = jumps.checked_add(1)?;
            if jumps > 16 {
                return None;
            }
            pos = ptr;
            continue;
        }
        if (len & 0xC0) != 0 {
            return None;
        }
        let start = pos + 1;
        let end = start.checked_add(usize::from(len))?;
        let raw = packet.get(start..end)?;
        labels.push(std::str::from_utf8(raw).ok()?.to_owned());
        pos = end;
        if labels.len() > 64 {
            return None;
        }
    }
    Some(labels.join("."))
}

fn read_u16(packet: &[u8], offset: &mut usize) -> Option<u16> {
    let end = offset.checked_add(2)?;
    let slice = packet.get(*offset..end)?;
    *offset = end;
    Some(u16::from_be_bytes([slice[0], slice[1]]))
}

fn read_u32(packet: &[u8], offset: &mut usize) -> Option<u32> {
    let end = offset.checked_add(4)?;
    let slice = packet.get(*offset..end)?;
    *offset = end;
    Some(u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn push_rr(buf: &mut Vec<u8>, name: &str, rtype: u16, rclass: u16, ttl: u32, rdata: &[u8]) {
    write_name(buf, name);
    buf.extend_from_slice(&rtype.to_be_bytes());
    buf.extend_from_slice(&rclass.to_be_bytes());
    buf.extend_from_slice(&ttl.to_be_bytes());
    let rdlen = u16::try_from(rdata.len()).unwrap_or(u16::MAX);
    buf.extend_from_slice(&rdlen.to_be_bytes());
    buf.extend_from_slice(&rdata[..usize::from(rdlen)]);
}

fn push_txt_kv(out: &mut Vec<u8>, key: &str, value: &str) {
    let max_val = 255usize.saturating_sub(key.len() + 1);
    let mut end = value.len().min(max_val);
    while end > 0 && !value.is_char_boundary(end) {
        end -= 1;
    }
    let entry_len = key.len() + 1 + end;
    out.push(entry_len as u8);
    out.extend_from_slice(key.as_bytes());
    out.push(b'=');
    out.extend_from_slice(&value.as_bytes()[..end]);
}

fn sanitize_label(spki_prefix: &str) -> String {
    let clean: String = spki_prefix
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(16)
        .collect::<String>()
        .to_ascii_lowercase();
    if clean.is_empty() {
        "sandcastle-host".to_owned()
    } else {
        format!("sandcastle-{clean}")
    }
}

/// Encodes an mDNS PTR query for `_sandcastle._tcp.local.` with the QU (unicast response) bit set.
pub(super) fn encode_ptr_query() -> Vec<u8> {
    let mut buf = Vec::with_capacity(64);
    buf.extend_from_slice(&0u16.to_be_bytes()); // ID = 0
    buf.extend_from_slice(&0u16.to_be_bytes()); // Flags = standard query
    buf.extend_from_slice(&1u16.to_be_bytes()); // QDCOUNT = 1
    buf.extend_from_slice(&0u16.to_be_bytes()); // ANCOUNT = 0
    buf.extend_from_slice(&0u16.to_be_bytes()); // NSCOUNT = 0
    buf.extend_from_slice(&0u16.to_be_bytes()); // ARCOUNT = 0
    write_name(&mut buf, SERVICE_TYPE);
    buf.extend_from_slice(&TYPE_PTR.to_be_bytes());
    buf.extend_from_slice(&(CLASS_IN | CLASS_FLUSH).to_be_bytes()); // QU=1, IN
    buf
}

/// Returns `(is_matching_query, wants_unicast)` when a DNS query asks for `_sandcastle._tcp.local.`.
pub(super) fn parse_sandcastle_query(packet: &[u8]) -> Option<bool> {
    if packet.len() < 12 {
        return None;
    }
    let mut off = 0;
    let _id = read_u16(packet, &mut off)?;
    let flags = read_u16(packet, &mut off)?;
    if (flags & 0x8000) != 0 {
        return None; // Response, not a query.
    }
    let qdcount = read_u16(packet, &mut off)?;
    let _ancount = read_u16(packet, &mut off)?;
    let _nscount = read_u16(packet, &mut off)?;
    let _arcount = read_u16(packet, &mut off)?;
    if qdcount > MAX_QUESTIONS {
        return None;
    }
    for _ in 0..qdcount {
        let qname = read_name(packet, &mut off)?;
        let qtype = read_u16(packet, &mut off)?;
        let qclass = read_u16(packet, &mut off)?;
        let wants_unicast = (qclass & CLASS_FLUSH) != 0;
        let class = qclass & 0x7FFF;
        if qname.eq_ignore_ascii_case(SERVICE_TYPE) && class == CLASS_IN && matches!(qtype, TYPE_PTR | TYPE_ANY) {
            return Some(wants_unicast);
        }
    }
    None
}

const MAX_QUESTIONS: u16 = 32;
const MAX_RECORDS: usize = 64;

/// Encodes an authoritative mDNS DNS-SD response containing PTR, SRV, TXT, and A/AAAA records.
pub(super) fn encode_advertisement(ad: &MdnsAdvertisement, ttl: u32) -> Vec<u8> {
    let label = sanitize_label(&ad.spki_prefix);
    let instance_fqdn = format!("{label}.{SERVICE_TYPE}");
    let target_fqdn = format!("{label}.local");

    // Loopback means this device to whoever reads it, never the host.
    let shown: Vec<&IpAddr> = ad.addresses.iter().filter(|ip| !ip.is_loopback()).take(16).collect();
    let ancount = 3u16; // PTR + SRV + TXT
    let arcount = shown.len() as u16;

    let mut buf = Vec::with_capacity(256);
    buf.extend_from_slice(&0u16.to_be_bytes()); // ID = 0
    buf.extend_from_slice(&0x8400u16.to_be_bytes()); // Flags: QR=1, AA=1
    buf.extend_from_slice(&0u16.to_be_bytes()); // QDCOUNT = 0
    buf.extend_from_slice(&ancount.to_be_bytes());
    buf.extend_from_slice(&0u16.to_be_bytes()); // NSCOUNT = 0
    buf.extend_from_slice(&arcount.to_be_bytes());

    // PTR: _sandcastle._tcp.local -> <instance>._sandcastle._tcp.local
    let mut ptr_rdata = Vec::new();
    write_name(&mut ptr_rdata, &instance_fqdn);
    push_rr(&mut buf, SERVICE_TYPE, TYPE_PTR, CLASS_IN, ttl, &ptr_rdata);

    // SRV: <instance>._sandcastle._tcp.local -> port + <target>.local
    let mut srv_rdata = Vec::new();
    srv_rdata.extend_from_slice(&0u16.to_be_bytes()); // priority
    srv_rdata.extend_from_slice(&0u16.to_be_bytes()); // weight
    srv_rdata.extend_from_slice(&ad.port.to_be_bytes());
    write_name(&mut srv_rdata, &target_fqdn);
    push_rr(&mut buf, &instance_fqdn, TYPE_SRV, CLASS_IN | CLASS_FLUSH, ttl, &srv_rdata);

    // TXT: v=1, host=<host_name>, spki=<spki_prefix>
    let mut txt_rdata = Vec::new();
    push_txt_kv(&mut txt_rdata, "v", "1");
    push_txt_kv(&mut txt_rdata, "host", &ad.host_name);
    push_txt_kv(&mut txt_rdata, "spki", &ad.spki_prefix);
    push_rr(&mut buf, &instance_fqdn, TYPE_TXT, CLASS_IN | CLASS_FLUSH, ttl, &txt_rdata);

    // A / AAAA records in Additional section
    for ip in shown {
        match ip {
            IpAddr::V4(v4) => push_rr(&mut buf, &target_fqdn, TYPE_A, CLASS_IN | CLASS_FLUSH, ttl, &v4.octets()),
            IpAddr::V6(v6) => push_rr(&mut buf, &target_fqdn, TYPE_AAAA, CLASS_IN | CLASS_FLUSH, ttl, &v6.octets()),
        }
    }
    buf
}

fn is_allowed_discovered_ip(ip: &IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_private() || (u32::from(*v4) >> 22 == u32::from(Ipv4Addr::new(100, 64, 0, 0)) >> 22),
        IpAddr::V6(v6) => v6.is_unique_local(),
    }
}

/// Decodes an mDNS response packet into a Sandcastle LAN host advertisement, if present and valid.
pub(super) fn decode_advertisement(packet: &[u8]) -> Option<MdnsAdvertisement> {
    if packet.len() < 12 {
        return None;
    }
    let mut off = 0;
    let _id = read_u16(packet, &mut off)?;
    let flags = read_u16(packet, &mut off)?;
    if (flags & 0x8000) == 0 {
        return None; // Not a response.
    }
    let qdcount = read_u16(packet, &mut off)?;
    let ancount = read_u16(packet, &mut off)?;
    let nscount = read_u16(packet, &mut off)?;
    let arcount = read_u16(packet, &mut off)?;

    let total_rrs = usize::from(ancount).saturating_add(usize::from(nscount)).saturating_add(usize::from(arcount));
    if qdcount > MAX_QUESTIONS || total_rrs > MAX_RECORDS {
        return None;
    }
    for _ in 0..qdcount {
        let _ = read_name(packet, &mut off)?;
        let _ = read_u16(packet, &mut off)?;
        let _ = read_u16(packet, &mut off)?;
    }

    let mut instances: Vec<String> = Vec::new();
    let mut srvs: BTreeMap<String, (u16, String)> = BTreeMap::new();
    let mut txts: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    let mut addrs: BTreeMap<String, Vec<IpAddr>> = BTreeMap::new();

    for _ in 0..total_rrs {
        let name = read_name(packet, &mut off)?;
        let rtype = read_u16(packet, &mut off)?;
        let rclass = read_u16(packet, &mut off)? & 0x7FFF;
        let ttl = read_u32(packet, &mut off)?;
        let rdlen = usize::from(read_u16(packet, &mut off)?);
        let rdata_start = off;
        let rdata_end = off.checked_add(rdlen)?;
        if rdata_end > packet.len() {
            return None;
        }
        off = rdata_end;

        if rclass != CLASS_IN || ttl == 0 {
            continue;
        }
        let lower_name = name.to_ascii_lowercase();
        match rtype {
            TYPE_PTR if lower_name == SERVICE_TYPE => {
                let mut rpos = rdata_start;
                let inst = read_name(packet, &mut rpos)?;
                if rpos != rdata_end {
                    return None;
                }
                instances.push(inst.to_ascii_lowercase());
            }
            TYPE_SRV if rdlen >= 6 => {
                let mut rpos = rdata_start;
                let _prio = read_u16(packet, &mut rpos)?;
                let _weight = read_u16(packet, &mut rpos)?;
                let port = read_u16(packet, &mut rpos)?;
                let target = read_name(packet, &mut rpos)?;
                if rpos != rdata_end {
                    return None;
                }
                srvs.insert(lower_name, (port, target.to_ascii_lowercase()));
            }
            TYPE_TXT => {
                let mut map = BTreeMap::new();
                let mut rpos = rdata_start;
                while rpos < rdata_end {
                    let slen = usize::from(*packet.get(rpos)?);
                    rpos += 1;
                    let send = rpos.checked_add(slen)?;
                    if send > rdata_end {
                        return None;
                    }
                    if let Ok(entry) = std::str::from_utf8(&packet[rpos..send]) {
                        if let Some((k, v)) = entry.split_once('=') {
                            map.insert(k.to_ascii_lowercase(), v.to_owned());
                        }
                    }
                    rpos = send;
                }
                txts.insert(lower_name, map);
            }
            TYPE_A if rdlen == 4 => {
                let ip = IpAddr::V4(Ipv4Addr::new(
                    packet[rdata_start],
                    packet[rdata_start + 1],
                    packet[rdata_start + 2],
                    packet[rdata_start + 3],
                ));
                if is_allowed_discovered_ip(&ip) {
                    addrs.entry(lower_name).or_default().push(ip);
                }
            }
            TYPE_AAAA if rdlen == 16 => {
                let mut octets = [0u8; 16];
                octets.copy_from_slice(&packet[rdata_start..rdata_end]);
                let ip = IpAddr::V6(Ipv6Addr::from(octets));
                if is_allowed_discovered_ip(&ip) {
                    addrs.entry(lower_name).or_default().push(ip);
                }
            }
            _ => {}
        }
    }

    for inst in instances {
        let Some((port, target)) = srvs.get(&inst) else {
            continue;
        };
        if *port == 0 {
            continue;
        }
        let Some(txt) = txts.get(&inst) else {
            continue;
        };
        if txt.get("v").map(String::as_str) != Some("1") {
            continue;
        }
        let Some(spki_prefix) = txt.get("spki").filter(|s| !s.trim().is_empty()) else {
            continue;
        };
        let host_name = txt.get("host").cloned().unwrap_or_else(|| "Sandcastle".into());
        let mut ips = addrs.get(target).cloned().unwrap_or_default();
        ips.sort_by_key(ToString::to_string);
        ips.dedup();
        if ips.is_empty() {
            continue;
        }
        return Some(MdnsAdvertisement {
            host_name,
            addresses: ips,
            port: *port,
            spki_prefix: spki_prefix.clone(),
        });
    }
    None
}

fn bind_multicast_responder() -> std::io::Result<UdpSocket> {
    let std_sock = StdUdpSocket::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, MDNS_PORT))?;
    std_sock.join_multicast_v4(&MDNS_ADDR, &Ipv4Addr::UNSPECIFIED)?;
    let _ = std_sock.set_multicast_loop_v4(true);
    std_sock.set_nonblocking(true)?;
    UdpSocket::from_std(std_sock)
}

/// Spawns a best-effort mDNS responder while the Device Link host is running.
/// Never fails host startup if multicast binding or joining is unavailable.
pub(super) fn spawn_responder(ad: MdnsAdvertisement, mut stop: watch::Receiver<()>) -> JoinHandle<()> {
    tokio::spawn(async move {
        let Ok(socket) = bind_multicast_responder() else {
            return;
        };
        let multicast_dest = SocketAddr::V4(SocketAddrV4::new(MDNS_ADDR, MDNS_PORT));
        let announcement = encode_advertisement(&ad, DEFAULT_TTL);
        let _ = socket.send_to(&announcement, multicast_dest).await;

        let mut buf = [0u8; 1500];
        loop {
            tokio::select! {
                biased;
                _ = stop.changed() => {
                    let goodbye = encode_advertisement(&ad, 0);
                    let _ = socket.send_to(&goodbye, multicast_dest).await;
                    break;
                }
                recv = socket.recv_from(&mut buf) => {
                    let Ok((len, src)) = recv else { continue };
                    if let Some(wants_unicast) = parse_sandcastle_query(&buf[..len]) {
                        if wants_unicast || src.port() != MDNS_PORT {
                            let _ = socket.send_to(&announcement, src).await;
                        } else {
                            let _ = socket.send_to(&announcement, multicast_dest).await;
                        }
                    }
                }
            }
        }
    })
}

/// Sends a best-effort mDNS PTR query for `_sandcastle._tcp.local.` and collects unique LAN hosts.
pub(super) async fn discover_lan_hosts(timeout_dur: Duration) -> Vec<LinkDiscoveredHostV1> {
    let Ok(std_sock) = StdUdpSocket::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0)) else {
        return Vec::new();
    };
    let _ = std_sock.set_multicast_loop_v4(true);
    if std_sock.set_nonblocking(true).is_err() {
        return Vec::new();
    }
    let Ok(socket) = UdpSocket::from_std(std_sock) else {
        return Vec::new();
    };

    let dest = SocketAddr::V4(SocketAddrV4::new(MDNS_ADDR, MDNS_PORT));
    let query = encode_ptr_query();
    if socket.send_to(&query, dest).await.is_err() {
        return Vec::new();
    }

    let deadline = Instant::now() + timeout_dur;
    let resend_at = Instant::now() + Duration::from_millis(250);
    let mut resent = false;
    let mut found: BTreeMap<(String, u16), MdnsAdvertisement> = BTreeMap::new();
    let mut buf = [0u8; 2048];

    loop {
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        if !resent && now >= resend_at {
            let _ = socket.send_to(&query, dest).await;
            resent = true;
        }
        let wait = if !resent {
            resend_at.min(deadline).saturating_duration_since(now)
        } else {
            deadline.saturating_duration_since(now)
        };
        match tokio::time::timeout(wait, socket.recv_from(&mut buf)).await {
            Ok(Ok((len, _))) => {
                if let Some(ad) = decode_advertisement(&buf[..len]) {
                    let key = (ad.spki_prefix.clone(), ad.port);
                    found
                        .entry(key)
                        .and_modify(|existing| {
                            for ip in &ad.addresses {
                                if !existing.addresses.contains(ip) {
                                    existing.addresses.push(*ip);
                                }
                            }
                        })
                        .or_insert(ad);
                }
            }
            Ok(Err(_)) | Err(_) => continue,
        }
    }

    found
        .into_values()
        .map(|ad| LinkDiscoveredHostV1 {
            host_name: ad.host_name,
            addresses: ad.addresses.into_iter().map(|ip| ip.to_string()).collect(),
            port: ad.port,
            spki_prefix: ad.spki_prefix,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queries_with_too_many_questions_are_dropped_not_clamped() {
        let query = encode_ptr_query();
        let question = &query[12..];
        let packet = |n: u16| {
            let mut p = query[..12].to_vec();
            p[4..6].copy_from_slice(&n.to_be_bytes());
            for _ in 0..n {
                p.extend_from_slice(question);
            }
            p
        };
        assert_eq!(parse_sandcastle_query(&packet(MAX_QUESTIONS)), Some(true));
        assert_eq!(parse_sandcastle_query(&packet(MAX_QUESTIONS + 1)), None);
    }

    #[test]
    fn mdns_query_and_advertisement_roundtrip_and_filtering() {
        let query = encode_ptr_query();
        assert_eq!(parse_sandcastle_query(&query), Some(true));
        assert!(decode_advertisement(&query).is_none());

        let ad = MdnsAdvertisement {
            host_name: "거실 Desktop PC".into(),
            addresses: vec![
                IpAddr::V4(Ipv4Addr::new(192, 168, 1, 42)),
                IpAddr::V4(Ipv4Addr::new(100, 64, 0, 9)),
                IpAddr::V6(Ipv6Addr::new(0xfd00, 0, 0, 0, 0, 0, 0, 1)),
            ],
            port: 37912,
            spki_prefix: "0123456789abcdef".into(),
        };
        let packet = encode_advertisement(&ad, DEFAULT_TTL);
        assert!(parse_sandcastle_query(&packet).is_none());
        let decoded = decode_advertisement(&packet).expect("valid advertisement should decode");
        assert_eq!(decoded.host_name, ad.host_name);
        assert_eq!(decoded.port, ad.port);
        assert_eq!(decoded.spki_prefix, ad.spki_prefix);
        assert_eq!(decoded.addresses.len(), 3);
        for ip in &ad.addresses {
            assert!(decoded.addresses.contains(ip));
        }

        // Goodbye packet (TTL=0) is ignored by decoder.
        let goodbye = encode_advertisement(&ad, 0);
        assert!(decode_advertisement(&goodbye).is_none());

        // Public IP addresses are filtered out.
        let public_only = MdnsAdvertisement {
            host_name: "Public".into(),
            addresses: vec![IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8))],
            port: 37912,
            spki_prefix: "abcdef0123456789".into(),
        };
        assert!(decode_advertisement(&encode_advertisement(&public_only, DEFAULT_TTL)).is_none());

        // Loopback is neither announced nor taken from others.
        let looped = MdnsAdvertisement {
            addresses: vec![
                IpAddr::V4(Ipv4Addr::LOCALHOST),
                IpAddr::V6(Ipv6Addr::LOCALHOST),
                IpAddr::V4(Ipv4Addr::new(10, 0, 0, 2)),
            ],
            ..ad.clone()
        };
        let decoded = decode_advertisement(&encode_advertisement(&looped, DEFAULT_TTL)).unwrap();
        assert_eq!(decoded.addresses, [IpAddr::V4(Ipv4Addr::new(10, 0, 0, 2))]);
        let mut forged = encode_advertisement(&ad, DEFAULT_TTL);
        let a = forged.windows(4).position(|w| w == [192, 168, 1, 42]).unwrap();
        forged[a..a + 4].copy_from_slice(&[127, 0, 0, 1]);
        assert!(decode_advertisement(&forged).is_none_or(|d| d.addresses.iter().all(|ip| !ip.is_loopback())));

        // Too many records, a name running past its record, or a cut TXT string end the packet.
        let mut crowded = packet.clone();
        crowded[10..12].copy_from_slice(&65u16.to_be_bytes());
        assert!(decode_advertisement(&crowded).is_none());
        let mut questions = packet.clone();
        questions[4..6].copy_from_slice(&33u16.to_be_bytes());
        assert!(decode_advertisement(&questions).is_none());
        let rdlen_at = 12 + SERVICE_TYPE.trim_end_matches('.').len() + 2 + 8;
        let mut long_ptr = packet.clone();
        long_ptr.splice(rdlen_at + 2..rdlen_at + 2, [0u8]);
        let grown = u16::from_be_bytes([long_ptr[rdlen_at], long_ptr[rdlen_at + 1]]) + 1;
        long_ptr[rdlen_at..rdlen_at + 2].copy_from_slice(&grown.to_be_bytes());
        assert!(decode_advertisement(&long_ptr).is_none());

        // Truncated / malformed packets never panic.
        for cut in 0..packet.len().min(40) {
            let _ = decode_advertisement(&packet[..cut]);
            let _ = parse_sandcastle_query(&packet[..cut]);
        }
    }
}
