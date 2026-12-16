//! Network settings: where PrintSearch listens, which Host / Origin it accepts, and what remote clients may do.
//!
//! By default the server listens on 127.0.0.1 only. `PRINTSEARCH_BIND=<ip>` (for example `0.0.0.0`) makes it reachable from
//! other computers; `PRINTSEARCH_ALLOWED_HOSTS=name1,name2` adds the host names or addresses clients use to reach it.
//! `PRINTSEARCH_LOCAL_PEERS=ip1,ip2` trusts exact peer IPs as local (for example, a Docker bridge gateway).
//! The port is fixed (the Thingiverse OAuth redirect depends on it).
//!
//! Network access can also be turned on in the settings (`Network.lan`): the server then listens on every interface, and
//! the `Host` header may be a private IP address, a `.local` name or a plain host name besides the allowed ones.
//! Which requests are accepted from other computers is decided in access.rs: they need an account (or guest search),
//! and administration stays reserved to this computer.
use anyhow::{anyhow, Result};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicBool, Ordering};

pub const PORT: u16 = 8787;

fn parse_bind(value: Option<&str>) -> Result<IpAddr> {
    match value.map(str::trim).filter(|v| !v.is_empty()) {
        None => Ok(Ipv4Addr::LOCALHOST.into()),
        Some(v) => v.parse().map_err(|_| anyhow!("PRINTSEARCH_BIND must be an IP address such as 127.0.0.1 or 0.0.0.0 (got {v:?})")),
    }
}

/// Network access turned on in the settings (the server process sets it at start-up and when the setting changes).
static LAN: AtomicBool = AtomicBool::new(false);

pub fn set_lan(on: bool) {
    LAN.store(on, Ordering::SeqCst);
}

pub fn lan() -> bool {
    LAN.load(Ordering::SeqCst)
}

/// `PRINTSEARCH_BIND` is set: the operator chose the address, the setting does not apply.
pub fn bind_from_env() -> bool {
    std::env::var("PRINTSEARCH_BIND").is_ok_and(|v| !v.trim().is_empty())
}

/// Address the server listens on: `PRINTSEARCH_BIND` when set, else every interface if network access is on in the
/// settings, else 127.0.0.1.
pub fn bind_ip() -> Result<IpAddr> {
    if !bind_from_env() && lan() {
        return Ok(Ipv4Addr::UNSPECIFIED.into());
    }
    parse_bind(std::env::var("PRINTSEARCH_BIND").ok().as_deref())
}

/// True when only this computer can reach the server.
pub fn is_loopback_only() -> bool {
    bind_ip().map_or(true, |ip| ip.is_loopback())
}

/// The specific (non-wildcard, non-loopback) address the server is bound to, if any.
pub fn specific_bind_ip() -> Option<IpAddr> {
    bind_ip().ok().filter(|ip| !ip.is_unspecified() && !ip.is_loopback())
}

fn url_for(ip: Option<IpAddr>) -> String {
    let host = match ip {
        Some(IpAddr::V6(v6)) => format!("[{v6}]"),
        Some(v4) => v4.to_string(),
        None => "localhost".into(),
    };
    format!("http://{host}:{PORT}")
}

/// Where this computer reaches the app (opening the browser, `quit`, `status`…).
pub fn url() -> String {
    url_for(specific_bind_ip())
}

/// Address used to check whether a PrintSearch is already running.
pub fn probe_addr() -> SocketAddr {
    let ip = match bind_ip() {
        Ok(ip) if ip.is_unspecified() => if ip.is_ipv6() { IpAddr::V6(std::net::Ipv6Addr::LOCALHOST) } else { Ipv4Addr::LOCALHOST.into() },
        Ok(ip) => ip,
        Err(_) => Ipv4Addr::LOCALHOST.into(),
    };
    SocketAddr::new(ip, PORT)
}

/// "http://Host.Example:8787/path" or "host.example:8787" -> "host.example" (IPv6 keeps its brackets).
pub fn normalize_host(raw: &str) -> String {
    let raw = raw.trim().to_ascii_lowercase();
    let raw = raw.strip_prefix("http://").or_else(|| raw.strip_prefix("https://")).unwrap_or(&raw);
    split_host_port(raw.split('/').next().unwrap_or("")).0
}

fn split_host_port(value: &str) -> (String, Option<u16>) {
    let v = value.trim();
    if let Some(rest) = v.strip_prefix('[') {
        if let Some((host, tail)) = rest.split_once(']') {
            return (format!("[{}]", host.to_ascii_lowercase()), tail.strip_prefix(':').and_then(|p| p.parse().ok()));
        }
    }
    match v.rsplit_once(':') {
        Some((h, p)) if !h.contains(':') => (h.to_ascii_lowercase(), p.parse().ok()),
        _ => (v.to_ascii_lowercase(), None),
    }
}

/// Host names accepted in the `Host` header: this computer, the bound address, `PRINTSEARCH_ALLOWED_HOSTS` and the
/// extra names of the settings.
pub fn allowed_hosts(extra_settings: &[String]) -> Vec<String> {
    let mut hosts: Vec<String> = ["localhost", "127.0.0.1", "[::1]"].map(String::from).to_vec();
    match specific_bind_ip() {
        Some(IpAddr::V6(v6)) => hosts.push(format!("[{v6}]")),
        Some(v4) => hosts.push(v4.to_string()),
        None => {}
    }
    let env = std::env::var("PRINTSEARCH_ALLOWED_HOSTS").unwrap_or_default();
    for h in env.split(',').chain(extra_settings.iter().map(String::as_str)).map(normalize_host).filter(|h| !h.is_empty()) {
        if !hosts.contains(&h) {
            hosts.push(h);
        }
    }
    hosts
}

/// With network access on: the names a computer of the local network uses to reach this one without any configuration.
/// A private or link-local IP address, a `.local` name, or a plain name without dots. A public name is never accepted
/// this way (a hostile web page could make its own name point at this computer: "DNS rebinding").
pub fn is_lan_host(host: &str) -> bool {
    let h = host.trim_start_matches('[').trim_end_matches(']');
    if let Ok(ip) = h.parse::<IpAddr>() {
        return match ip.to_canonical() {
            IpAddr::V4(v4) => v4.is_private() || v4.is_link_local() || v4.is_loopback(),
            IpAddr::V6(v6) => v6.is_loopback() || (v6.segments()[0] & 0xfe00) == 0xfc00 || (v6.segments()[0] & 0xffc0) == 0xfe80,
        };
    }
    let name = h.trim_end_matches('.');
    !name.is_empty()
        && name.len() <= 63
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
        && (name.ends_with(".local") || !name.contains('.'))
}

/// This computer's address on the local network (the one used to reach other computers), if it has one.
/// Nothing is sent: connecting a UDP socket only makes the system choose the interface.
pub fn primary_lan_ip() -> Option<IpAddr> {
    let sock = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect("192.0.2.1:9").ok()?;
    let ip = sock.local_addr().ok()?.ip();
    (!ip.is_loopback() && !ip.is_unspecified()).then_some(ip)
}

/// Host names typed in the settings: at most 10, each reduced to its bare name (no scheme, port or path), letters, digits,
/// dots, hyphens and underscores (or a bracketed IPv6 address).
pub fn clean_extra_hosts(list: &[String]) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    for raw in list {
        let h = normalize_host(raw);
        if h.is_empty() {
            continue;
        }
        if h.len() > 100 || !h.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '[' | ']' | ':')) {
            return Err(format!("invalid host name: {raw}"));
        }
        if !out.contains(&h) {
            out.push(h);
        }
    }
    if out.len() > 10 {
        return Err("at most 10 host names".into());
    }
    Ok(out)
}

/// Is this `Host` header value one of ours? (the port, when present, must be ours too). `lan`: network access is on,
/// so the names of a local network are accepted too (see `is_lan_host`).
pub fn host_ok(value: &str, hosts: &[String], port: u16, lan: bool) -> bool {
    let (host, p) = split_host_port(value);
    (hosts.contains(&host) || (lan && is_lan_host(&host))) && p.is_none_or(|p| p == port)
}

/// Is this `Origin` header value one of ours?
pub fn origin_ok(origin: &str, hosts: &[String], port: u16, lan: bool) -> bool {
    origin
        .strip_prefix("http://")
        .or_else(|| origin.strip_prefix("https://"))
        .is_some_and(|rest| host_ok(rest.trim_end_matches('/'), hosts, port, lan))
}

/// Does this peer count as "this computer"? (loopback, the machine's own bound address, or an explicitly trusted address).
pub fn is_local_peer(peer: IpAddr, bound: Option<IpAddr>, trusted: &[IpAddr]) -> bool {
    let peer = peer.to_canonical();
    peer.is_loopback()
        || bound.is_some_and(|b| b.to_canonical() == peer)
        || trusted.iter().any(|ip| ip.to_canonical() == peer)
}

/// Exact additional peer addresses treated as local (for example, the Docker bridge gateway).
pub fn trusted_local_peers() -> Vec<IpAddr> {
    std::env::var("PRINTSEARCH_LOCAL_PEERS")
        .unwrap_or_default()
        .split(',')
        .filter_map(|value| value.trim().parse().ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hosts(extra: &[&str]) -> Vec<String> {
        let mut v: Vec<String> = ["localhost", "127.0.0.1", "[::1]"].map(String::from).to_vec();
        v.extend(extra.iter().map(|s| s.to_string()));
        v
    }

    #[test]
    fn bind_defaults_to_loopback_and_validates() {
        assert_eq!(parse_bind(None).unwrap(), IpAddr::from(Ipv4Addr::LOCALHOST));
        assert_eq!(parse_bind(Some("  ")).unwrap(), IpAddr::from(Ipv4Addr::LOCALHOST));
        assert_eq!(parse_bind(Some("0.0.0.0")).unwrap(), IpAddr::from(Ipv4Addr::UNSPECIFIED));
        assert!(parse_bind(Some("::")).unwrap().is_unspecified());
        assert!(parse_bind(Some("my-server")).is_err());
        assert!(parse_bind(Some("300.1.1.1")).is_err());
    }

    #[test]
    fn urls_follow_the_bound_address() {
        assert_eq!(url_for(None), "http://localhost:8787");
        assert_eq!(url_for(Some("192.168.1.10".parse().unwrap())), "http://192.168.1.10:8787");
        assert_eq!(url_for(Some("fd00::5".parse().unwrap())), "http://[fd00::5]:8787");
    }

    #[test]
    fn host_header_is_checked_with_its_port() {
        let h = hosts(&["printsearch.lan"]);
        assert!(host_ok("localhost:8787", &h, 8787, false));
        assert!(host_ok("LOCALHOST:8787", &h, 8787, false));
        assert!(host_ok("127.0.0.1:8787", &h, 8787, false));
        assert!(host_ok("[::1]:8787", &h, 8787, false));
        assert!(host_ok("printsearch.lan:8787", &h, 8787, false));
        assert!(host_ok("printsearch.lan", &h, 8787, false)); // behind a proxy on the default port
        assert!(!host_ok("printsearch.lan:9999", &h, 8787, false));
        assert!(!host_ok("evil.example:8787", &h, 8787, false));
        assert!(!host_ok("evil.example", &h, 8787, false));
        assert!(!host_ok("", &h, 8787, false));
        assert!(!host_ok("localhost.evil.example:8787", &h, 8787, false));
    }

    #[test]
    fn origin_is_checked_like_host() {
        let h = hosts(&["printsearch.lan"]);
        assert!(origin_ok("http://localhost:8787", &h, 8787, false));
        assert!(origin_ok("http://printsearch.lan:8787", &h, 8787, false));
        assert!(origin_ok("https://printsearch.lan", &h, 8787, false));
        assert!(!origin_ok("http://evil.example", &h, 8787, false));
        assert!(!origin_ok("null", &h, 8787, false));
        assert!(!origin_ok("file://localhost", &h, 8787, false));
    }

    #[test]
    fn allowed_host_entries_are_normalized() {
        assert_eq!(normalize_host("  HTTP://Printsearch.LAN:8787/path "), "printsearch.lan");
        assert_eq!(normalize_host("192.168.1.10:8787"), "192.168.1.10");
        assert_eq!(normalize_host("[FD00::5]:8787"), "[fd00::5]");
        assert_eq!(normalize_host(""), "");
    }

    #[test]
    fn lan_names_are_accepted_only_when_network_access_is_on() {
        let h = hosts(&[]);
        for ok in ["192.168.1.20:8787", "10.0.0.5:8787", "172.16.3.4:8787", "169.254.1.1:8787", "[fd00::5]:8787", "[fe80::1]:8787", "printbox:8787", "printbox.local:8787", "PrintBox.LOCAL"] {
            assert!(host_ok(ok, &h, 8787, true), "{ok} with network access");
            assert!(!host_ok(ok, &h, 8787, false) || ok.contains("127.0.0.1"), "{ok} without");
        }
        for bad in ["8.8.8.8:8787", "evil.example:8787", "printbox.local.evil.example:8787", "192.168.1.20:9999", "[2001:db8::1]:8787", "1.2.3.4.nip.io:8787", "", "a b", "-.local-x.com"] {
            assert!(!host_ok(bad, &h, 8787, true), "{bad} must stay refused");
        }
        assert!(origin_ok("http://192.168.1.20:8787", &h, 8787, true) && !origin_ok("http://192.168.1.20:8787", &h, 8787, false));
        assert!(!origin_ok("http://evil.example", &h, 8787, true));
        assert!(is_lan_host("172.31.255.255") && !is_lan_host("172.32.0.1") && !is_lan_host("100.64.0.1"));
    }

    #[test]
    fn settings_hosts_are_added_to_the_allowed_ones() {
        let h = allowed_hosts(&["  HTTP://Printsearch.Home.Lan:8787/ ".to_string(), "".to_string(), "localhost".to_string()]);
        assert!(h.contains(&"printsearch.home.lan".to_string()) && h.contains(&"localhost".to_string()));
        assert_eq!(h.iter().filter(|x| *x == "localhost").count(), 1, "no duplicate");
    }

    #[test]
    fn extra_host_names_are_cleaned() {
        let v = |l: &[&str]| clean_extra_hosts(&l.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(v(&["  HTTP://PrintBox.Home.Lan:8787/ ", "", "printbox.home.lan", "192.168.1.5"]).unwrap(), ["printbox.home.lan", "192.168.1.5"]);
        assert!(v(&["bad name"]).is_err() && v(&["a b/c"]).is_err() && v(&["évil.example"]).is_err());
        assert!(v(&[&"x".repeat(101)]).is_err());
        let many: Vec<String> = (0..11).map(|i| format!("h{i}.lan")).collect();
        assert!(clean_extra_hosts(&many).is_err());
    }

    #[test]
    fn network_access_setting_changes_the_bound_address() {
        // (the environment variable is not set in the tests)
        set_lan(false);
        assert!(bind_ip().unwrap().is_loopback());
        set_lan(true);
        assert!(bind_ip().unwrap().is_unspecified());
        assert!(!is_loopback_only());
        set_lan(false);
    }

    #[test]
    fn local_peers() {
        let lan: IpAddr = "192.168.1.10".parse().unwrap();
        let other: IpAddr = "192.168.1.77".parse().unwrap();
        let gateway: IpAddr = "172.30.0.1".parse().unwrap();
        assert!(is_local_peer("127.0.0.1".parse().unwrap(), None, &[]));
        assert!(is_local_peer("::1".parse().unwrap(), None, &[]));
        assert!(is_local_peer("::ffff:127.0.0.1".parse().unwrap(), None, &[]));
        assert!(!is_local_peer(other, None, &[]));
        assert!(is_local_peer(lan, Some(lan), &[])); // this machine reaching itself through its own LAN address
        assert!(!is_local_peer(other, Some(lan), &[]));
        assert!(is_local_peer(gateway, None, &[gateway])); // trusted Docker bridge gateway
        assert!(!is_local_peer(other, None, &[gateway]));
    }
}
