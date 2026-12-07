use socket2::{Domain, Protocol, Socket, Type};
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

static LAST_SSDP_PROBE_MS: AtomicU64 = AtomicU64::new(0);
const SSDP_COOLDOWN_MS: u64 = 30_000;

pub fn is_cgnat_ipv4(ip: Ipv4Addr) -> bool {
    let octets = ip.octets();
    octets[0] == 100 && (octets[1] & 0b1100_0000) == 0b0100_0000
}

fn probe_kernel_ipv6_v6only() -> (bool, bool) {
    #[cfg(not(target_os = "windows"))]
    let Ok(sock) = Socket::new(Domain::IPV6, Type::DGRAM, Some(Protocol::UDP)) else {
        return (false, false);
    };
    #[cfg(not(target_os = "windows"))]
    let v6_only = sock.only_v6().unwrap_or(true);
    #[cfg(target_os = "windows")]
    let v6_only = Socket::new(Domain::IPV6, Type::DGRAM, Some(Protocol::UDP))
        .map(|_| true)
        .unwrap_or(false);
    (true, v6_only)
}

pub fn probe_local_and_wan(
    bedrock_port: u16,
    java_port: u16,
    enable_upnp: bool,
    dual_stack_ipv6: bool,
) -> String {
    probe_local_and_wan_with_bind(
        bedrock_port,
        java_port,
        enable_upnp,
        dual_stack_ipv6,
        None,
        true,
    )
}

pub fn probe_local_and_wan_with_bind(
    bedrock_port: u16,
    java_port: u16,
    enable_upnp: bool,
    requested_v6: bool,
    active_bind: Option<(String, String, bool)>,
    force_ssdp: bool,
) -> String {
    let (ssdp_status, igd_wan_ip) = if enable_upnp {
        send_ssdp_msearch(force_ssdp)
    } else {
        ("UPnP desactivado".to_string(), None)
    };

    let (bind_v4, bind_v6, real_dual_stack, real_v6_only) = match active_bind {
        Some((v4, v6, v6only)) => {
            let v6_active = v6 != "none";
            (v4, v6, v6_active, v6only)
        }
        None => {
            let (v6_supported, v6only) = probe_kernel_ipv6_v6only();
            (
                format!("0.0.0.0:{}", bedrock_port),
                if requested_v6 && v6_supported {
                    format!("[::]:{}", bedrock_port)
                } else {
                    "none".to_string()
                },
                requested_v6 && v6_supported,
                v6only,
            )
        }
    };

    serde_json::json!({
        "bedrock_port": bedrock_port,
        "java_port": java_port,
        "dual_stack_v6": real_dual_stack,
        "ipv6_v6only": real_v6_only,
        "bind_v4": bind_v4,
        "bind_v6": bind_v6,
        "upnp": ssdp_status,
        "igd_wan_ip": igd_wan_ip,
    })
    .to_string()
}

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn send_ssdp_msearch(force: bool) -> (String, Option<String>) {
    let now = now_epoch_ms();
    let prev = LAST_SSDP_PROBE_MS.load(Ordering::Relaxed);
    if !force && prev > 0 && now.saturating_sub(prev) < SSDP_COOLDOWN_MS {
        return ("ssdp_cooldown_skipped".to_string(), None);
    }
    LAST_SSDP_PROBE_MS.store(now, Ordering::Relaxed);

    let Ok(sock) = UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0)) else {
        return ("socket_bind_error".to_string(), None);
    };
    let _ = sock.set_read_timeout(Some(Duration::from_millis(600)));
    let payload = b"M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 1\r\nST: urn:schemas-upnp-org:device:InternetGatewayDevice:1\r\n\r\n";
    let target = SocketAddrV4::new(Ipv4Addr::new(239, 255, 255, 250), 1900);
    if sock.send_to(payload, target).is_err() {
        return ("ssdp_send_skipped".to_string(), None);
    }
    let mut buf = [0u8; 2048];
    match sock.recv_from(&mut buf) {
        Ok((n, src)) if n > 0 => {
            let text = String::from_utf8_lossy(&buf[..n]);
            let wan_ip =
                parse_ssdp_location(&text).and_then(|loc| query_igd_external_ip(&loc, src.ip()));
            ("igd_gateway_found".to_string(), wan_ip)
        }
        _ => ("no_igd_or_cgnat".to_string(), None),
    }
}

fn parse_ssdp_location(response: &str) -> Option<String> {
    for line in response.lines() {
        let trimmed = line.trim();
        if trimmed.to_ascii_lowercase().starts_with("location:") {
            return Some(trimmed["location:".len()..].trim().to_string());
        }
    }
    None
}

fn is_rfc1918(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => v4.is_private(),
        std::net::IpAddr::V6(_) => false,
    }
}

fn query_igd_external_ip(location_url: &str, expected_ip: std::net::IpAddr) -> Option<String> {
    let without_scheme = location_url.strip_prefix("http://")?;
    let (host_port, _) = without_scheme
        .split_once('/')
        .unwrap_or((without_scheme, ""));
    let addr: SocketAddr = host_port.parse().ok()?;
    if addr.ip() != expected_ip || !is_rfc1918(addr.ip()) {
        return None;
    }
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(500)).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
    let soap_body = "<?xml version=\"1.0\"?><s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body><u:GetExternalIPAddress xmlns:u=\"urn:schemas-upnp-org:service:WANIPConnection:1\"/></s:Body></s:Envelope>";
    let req = format!(
        "POST /ctl/IPConn HTTP/1.0\r\nHost: {}\r\nContent-Type: text/xml; charset=\"utf-8\"\r\nSOAPACTION: \"urn:schemas-upnp-org:service:WANIPConnection:1#GetExternalIPAddress\"\r\nContent-Length: {}\r\n\r\n{}",
        host_port,
        soap_body.len(),
        soap_body
    );
    stream.write_all(req.as_bytes()).ok()?;
    let mut resp = String::new();
    let _ = stream.take(64 * 1024).read_to_string(&mut resp);
    let start_tag = "<NewExternalIPAddress>";
    let end_tag = "</NewExternalIPAddress>";
    let start = resp.find(start_tag)? + start_tag.len();
    let end = resp[start..].find(end_tag)?;
    let candidate = resp[start..start + end].trim();
    if candidate.parse::<Ipv4Addr>().is_ok() {
        Some(candidate.to_string())
    } else {
        None
    }
}

fn extract_wanip_control_url(xml: &str) -> Option<String> {
    let svc_idx = xml.find("WANIPConnection:1")?;
    let tail = &xml[svc_idx..];
    let start_tag = "<controlURL>";
    let end_tag = "</controlURL>";
    let s = tail.find(start_tag)? + start_tag.len();
    let e = tail[s..].find(end_tag)?;
    let url = tail[s..s + e].trim();
    if url.is_empty() {
        None
    } else if url.starts_with('/') {
        Some(url.to_string())
    } else {
        Some(format!("/{}", url))
    }
}

fn fetch_control_url(addr: SocketAddr, host_port: &str, path: &str) -> String {
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(500)) else {
        return "/ctl/IPConn".to_string();
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
    let req_path = if path.is_empty() { "/" } else { path };
    let req = format!(
        "GET {} HTTP/1.0\r\nHost: {}\r\nConnection: close\r\n\r\n",
        req_path, host_port
    );
    if stream.write_all(req.as_bytes()).is_err() {
        return "/ctl/IPConn".to_string();
    }
    let mut resp = String::new();
    let _ = stream.take(64 * 1024).read_to_string(&mut resp);
    extract_wanip_control_url(&resp).unwrap_or_else(|| "/ctl/IPConn".to_string())
}

/// Abre un puerto UDP en el router doméstico vía UPnP IGD `AddPortMapping` (sin root, best-effort).
pub fn add_udp_port_mapping(port: u16, description: &str) -> Result<String, String> {
    let sock = UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0))
        .map_err(|e| format!("upnp bind: {}", e))?;
    let _ = sock.set_read_timeout(Some(Duration::from_millis(800)));
    let payload = b"M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 1\r\nST: urn:schemas-upnp-org:device:InternetGatewayDevice:1\r\n\r\n";
    let target = SocketAddrV4::new(Ipv4Addr::new(239, 255, 255, 250), 1900);
    sock.send_to(payload, target)
        .map_err(|e| format!("upnp ssdp send: {}", e))?;

    let mut buf = [0u8; 2048];
    let (n, src) = sock
        .recv_from(&mut buf)
        .map_err(|_| "no_igd_gateway".to_string())?;
    let text = String::from_utf8_lossy(&buf[..n]);
    let location = parse_ssdp_location(&text).ok_or_else(|| "no_ssdp_location".to_string())?;
    let without_scheme = location
        .strip_prefix("http://")
        .ok_or_else(|| "unsupported_igd_scheme".to_string())?;
    let (host_port, desc_path) = match without_scheme.split_once('/') {
        Some((hp, p)) => (hp, format!("/{}", p)),
        None => (without_scheme, "/".to_string()),
    };
    let addr: SocketAddr = host_port
        .parse()
        .map_err(|_| "invalid_igd_addr".to_string())?;
    if addr.ip() != src.ip() || !is_rfc1918(addr.ip()) {
        return Err("igd_ip_mismatch".to_string());
    }

    // Descubrir nuestra IP LAN hacia el gateway
    let probe_udp = UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0))
        .map_err(|e| format!("lan probe bind: {}", e))?;
    probe_udp
        .connect(addr)
        .map_err(|e| format!("lan probe connect: {}", e))?;
    let local_ip = probe_udp
        .local_addr()
        .map_err(|e| format!("lan local_addr: {}", e))?
        .ip()
        .to_string();

    let ctrl_url = fetch_control_url(addr, host_port, &desc_path);
    let clean_desc: String = description
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == ' ' || *c == '-' || *c == '_')
        .take(48)
        .collect();
    let soap_body = format!(
        "<?xml version=\"1.0\"?><s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body><u:AddPortMapping xmlns:u=\"urn:schemas-upnp-org:service:WANIPConnection:1\"><NewRemoteHost></NewRemoteHost><NewExternalPort>{}</NewExternalPort><NewProtocol>UDP</NewProtocol><NewInternalPort>{}</NewInternalPort><NewInternalClient>{}</NewInternalClient><NewEnabled>1</NewEnabled><NewPortMappingDescription>{}</NewPortMappingDescription><NewLeaseDuration>3600</NewLeaseDuration></u:AddPortMapping></s:Body></s:Envelope>",
        port, port, local_ip, clean_desc
    );
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(600))
        .map_err(|e| format!("igd connect: {}", e))?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(800)));
    let req = format!(
        "POST {} HTTP/1.0\r\nHost: {}\r\nContent-Type: text/xml; charset=\"utf-8\"\r\nSOAPACTION: \"urn:schemas-upnp-org:service:WANIPConnection:1#AddPortMapping\"\r\nContent-Length: {}\r\n\r\n{}",
        ctrl_url,
        host_port,
        soap_body.len(),
        soap_body
    );
    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("igd write: {}", e))?;
    let mut resp = String::new();
    let _ = stream.take(32 * 1024).read_to_string(&mut resp);
    if resp.contains("200 OK") || resp.contains("AddPortMappingResponse") {
        Ok(format!("UDP {} -> {}:{} mapped", port, local_ip, port))
    } else {
        Err("igd_add_port_mapping_rejected".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_carrier_grade_nat_range() {
        assert!(is_cgnat_ipv4(Ipv4Addr::new(100, 64, 12, 5)));
        assert!(is_cgnat_ipv4(Ipv4Addr::new(100, 127, 255, 1)));
        assert!(!is_cgnat_ipv4(Ipv4Addr::new(192, 168, 1, 10)));
    }

    #[test]
    fn extracts_wanip_control_url_from_igd_xml() {
        let xml = "<service><serviceType>urn:schemas-upnp-org:service:WANIPConnection:1</serviceType><controlURL>/upnp/control/WANIPConn1</controlURL></service>";
        assert_eq!(
            extract_wanip_control_url(xml).as_deref(),
            Some("/upnp/control/WANIPConn1")
        );
    }
}
