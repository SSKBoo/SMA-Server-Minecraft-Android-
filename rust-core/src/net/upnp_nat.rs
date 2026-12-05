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
    let (ssdp_status, igd_wan_ip, mapped_ports) = if enable_upnp {
        discover_and_map_igd(bedrock_port, java_port, force_ssdp)
    } else {
        ("UPnP desactivado".to_string(), None, Vec::new())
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
        "upnp_mapped_ports": mapped_ports,
    })
    .to_string()
}

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IgdEndpoint {
    pub addr: SocketAddr,
    pub control_path: String,
    pub service_type: String,
}

fn discover_igd_location(force: bool) -> Result<(SocketAddr, String), String> {
    let now = now_epoch_ms();
    let prev = LAST_SSDP_PROBE_MS.load(Ordering::Relaxed);
    if !force && prev > 0 && now.saturating_sub(prev) < SSDP_COOLDOWN_MS {
        return Err("ssdp_cooldown_skipped".to_string());
    }
    LAST_SSDP_PROBE_MS.store(now, Ordering::Relaxed);

    let Ok(sock) = UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0)) else {
        return Err("socket_bind_error".to_string());
    };
    let _ = sock.set_read_timeout(Some(Duration::from_millis(600)));
    let payload = b"M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 1\r\nST: urn:schemas-upnp-org:device:InternetGatewayDevice:1\r\n\r\n";
    let target = SocketAddrV4::new(Ipv4Addr::new(239, 255, 255, 250), 1900);
    if sock.send_to(payload, target).is_err() {
        return Err("ssdp_send_skipped".to_string());
    }
    let mut buf = [0u8; 2048];
    match sock.recv_from(&mut buf) {
        Ok((n, src)) if n > 0 => {
            let text = String::from_utf8_lossy(&buf[..n]);
            let loc = parse_ssdp_location(&text).ok_or_else(|| "ssdp_no_location".to_string())?;
            Ok((src, loc))
        }
        _ => Err("no_igd_or_cgnat".to_string()),
    }
}

fn discover_and_map_igd(
    bedrock_port: u16,
    java_port: u16,
    force: bool,
) -> (String, Option<String>, Vec<String>) {
    let (src, loc) = match discover_igd_location(force) {
        Ok(v) => v,
        Err(status) => return (status, None, Vec::new()),
    };
    let Some(endpoint) = resolve_igd_endpoint(&loc, src.ip()) else {
        return ("igd_untrusted_location".to_string(), None, Vec::new());
    };
    let wan_ip = query_igd_external_ip_endpoint(&endpoint);
    let mut mapped = Vec::new();
    if let Some(local_ip) = local_ipv4_for_gateway(endpoint.addr) {
        if bedrock_port > 0
            && add_port_mapping(
                &endpoint,
                bedrock_port,
                bedrock_port,
                "UDP",
                local_ip,
                "BedrockDroid Bedrock",
                3600,
            )
        {
            mapped.push(format!("UDP:{}", bedrock_port));
        }
        if java_port > 0
            && add_port_mapping(
                &endpoint,
                java_port,
                java_port,
                "TCP",
                local_ip,
                "BedrockDroid Java",
                3600,
            )
        {
            mapped.push(format!("TCP:{}", java_port));
        }
    }
    let status = if mapped.is_empty() {
        "igd_gateway_found".to_string()
    } else {
        "igd_ports_mapped".to_string()
    };
    (status, wan_ip, mapped)
}

pub fn delete_upnp_port_mappings(bedrock_port: u16, java_port: u16) -> usize {
    let Ok((src, loc)) = discover_igd_location(true) else {
        return 0;
    };
    let Some(endpoint) = resolve_igd_endpoint(&loc, src.ip()) else {
        return 0;
    };
    let mut removed = 0usize;
    if bedrock_port > 0 && delete_port_mapping(&endpoint, bedrock_port, "UDP") {
        removed += 1;
    }
    if java_port > 0 && delete_port_mapping(&endpoint, java_port, "TCP") {
        removed += 1;
    }
    removed
}

fn local_ipv4_for_gateway(gateway: SocketAddr) -> Option<Ipv4Addr> {
    let s = UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    s.connect(gateway).ok()?;
    match s.local_addr().ok()?.ip() {
        std::net::IpAddr::V4(v4) if !v4.is_unspecified() => Some(v4),
        _ => None,
    }
}

pub fn parse_ssdp_location(response: &str) -> Option<String> {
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

pub fn parse_http_url_host_and_path(url: &str) -> Option<(SocketAddr, String)> {
    let without_scheme = url.strip_prefix("http://")?;
    let (host_port, rest) = without_scheme
        .split_once('/')
        .unwrap_or((without_scheme, ""));
    let addr: SocketAddr = host_port.parse().ok()?;
    let path = if rest.is_empty() {
        "/".to_string()
    } else {
        format!("/{}", rest)
    };
    Some((addr, path))
}

pub fn parse_igd_service_from_xml(xml: &str) -> Option<(String, String)> {
    const SERVICE_TYPES: [&str; 3] = [
        "urn:schemas-upnp-org:service:WANIPConnection:2",
        "urn:schemas-upnp-org:service:WANIPConnection:1",
        "urn:schemas-upnp-org:service:WANPPPConnection:1",
    ];
    for svc_block in xml.split("<service>") {
        let block = svc_block.split("</service>").next().unwrap_or(svc_block);
        for st in SERVICE_TYPES {
            if block.contains(st) {
                if let Some(ctrl) = extract_xml_tag(block, "controlURL") {
                    let norm = if ctrl.starts_with('/') {
                        ctrl
                    } else {
                        format!("/{}", ctrl)
                    };
                    return Some((norm, st.to_string()));
                }
            }
        }
    }
    None
}

fn extract_xml_tag(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{}>", tag);
    let close = format!("</{}>", tag);
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&close)?;
    let val = xml[start..start + end].trim();
    if val.is_empty() {
        None
    } else {
        Some(val.to_string())
    }
}

fn resolve_igd_endpoint(location_url: &str, expected_ip: std::net::IpAddr) -> Option<IgdEndpoint> {
    let (addr, desc_path) = parse_http_url_host_and_path(location_url)?;
    if addr.ip() != expected_ip || !is_rfc1918(addr.ip()) {
        return None;
    }
    let mut endpoint = IgdEndpoint {
        addr,
        control_path: "/ctl/IPConn".to_string(),
        service_type: "urn:schemas-upnp-org:service:WANIPConnection:1".to_string(),
    };
    if let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(500)) {
        let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
        let req = format!(
            "GET {} HTTP/1.0\r\nHost: {}\r\nConnection: close\r\n\r\n",
            desc_path, addr
        );
        if stream.write_all(req.as_bytes()).is_ok() {
            let mut xml = String::new();
            let _ = stream.take(128 * 1024).read_to_string(&mut xml);
            if let Some((ctrl, st)) = parse_igd_service_from_xml(&xml) {
                endpoint.control_path = ctrl;
                endpoint.service_type = st;
            }
        }
    }
    Some(endpoint)
}

fn post_soap_action(endpoint: &IgdEndpoint, action: &str, body_inner: &str) -> Option<String> {
    let mut stream = TcpStream::connect_timeout(&endpoint.addr, Duration::from_millis(500)).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
    let soap_body = format!(
        "<?xml version=\"1.0\"?><s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body>{}</s:Body></s:Envelope>",
        body_inner
    );
    let req = format!(
        "POST {} HTTP/1.0\r\nHost: {}\r\nContent-Type: text/xml; charset=\"utf-8\"\r\nSOAPACTION: \"{}#{}\"\r\nContent-Length: {}\r\n\r\n{}",
        endpoint.control_path,
        endpoint.addr,
        endpoint.service_type,
        action,
        soap_body.len(),
        soap_body
    );
    stream.write_all(req.as_bytes()).ok()?;
    let mut resp = String::new();
    let _ = stream.take(64 * 1024).read_to_string(&mut resp);
    Some(resp)
}

fn query_igd_external_ip_endpoint(endpoint: &IgdEndpoint) -> Option<String> {
    let body = format!(
        "<u:GetExternalIPAddress xmlns:u=\"{}\"/>",
        endpoint.service_type
    );
    let resp = post_soap_action(endpoint, "GetExternalIPAddress", &body)?;
    let candidate = extract_xml_tag(&resp, "NewExternalIPAddress")?;
    if candidate.parse::<Ipv4Addr>().is_ok() {
        Some(candidate)
    } else {
        None
    }
}

pub fn build_add_port_mapping_soap(
    service_type: &str,
    ext_port: u16,
    int_port: u16,
    protocol: &str,
    internal_client: Ipv4Addr,
    description: &str,
    lease_secs: u32,
) -> String {
    let proto_clean = if protocol.eq_ignore_ascii_case("TCP") {
        "TCP"
    } else {
        "UDP"
    };
    let desc_clean: String = description
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == ' ' || *c == '-' || *c == '_')
        .take(48)
        .collect();
    format!(
        "<u:AddPortMapping xmlns:u=\"{}\"><NewRemoteHost></NewRemoteHost><NewExternalPort>{}</NewExternalPort><NewProtocol>{}</NewProtocol><NewInternalPort>{}</NewInternalPort><NewInternalClient>{}</NewInternalClient><NewEnabled>1</NewEnabled><NewPortMappingDescription>{}</NewPortMappingDescription><NewLeaseDuration>{}</NewLeaseDuration></u:AddPortMapping>",
        service_type, ext_port, proto_clean, int_port, internal_client, desc_clean, lease_secs
    )
}

pub fn build_delete_port_mapping_soap(service_type: &str, ext_port: u16, protocol: &str) -> String {
    let proto_clean = if protocol.eq_ignore_ascii_case("TCP") {
        "TCP"
    } else {
        "UDP"
    };
    format!(
        "<u:DeletePortMapping xmlns:u=\"{}\"><NewRemoteHost></NewRemoteHost><NewExternalPort>{}</NewExternalPort><NewProtocol>{}</NewProtocol></u:DeletePortMapping>",
        service_type, ext_port, proto_clean
    )
}

fn add_port_mapping(
    endpoint: &IgdEndpoint,
    ext_port: u16,
    int_port: u16,
    protocol: &str,
    internal_client: Ipv4Addr,
    description: &str,
    lease_secs: u32,
) -> bool {
    let body = build_add_port_mapping_soap(
        &endpoint.service_type,
        ext_port,
        int_port,
        protocol,
        internal_client,
        description,
        lease_secs,
    );
    post_soap_action(endpoint, "AddPortMapping", &body)
        .is_some_and(|r| r.contains("200 OK") && !r.contains("UPnPError"))
}

fn delete_port_mapping(endpoint: &IgdEndpoint, ext_port: u16, protocol: &str) -> bool {
    let body = build_delete_port_mapping_soap(&endpoint.service_type, ext_port, protocol);
    post_soap_action(endpoint, "DeletePortMapping", &body)
        .is_some_and(|r| r.contains("200 OK") && !r.contains("UPnPError"))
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
    fn parses_igd_control_url_and_builds_soap_port_mappings() {
        let sample_xml = r#"
            <root><device><serviceList><service>
                <serviceType>urn:schemas-upnp-org:service:WANIPConnection:1</serviceType>
                <controlURL>/upnp/control/WANIPConn1</controlURL>
            </service></serviceList></device></root>
        "#;
        let (ctrl, st) = parse_igd_service_from_xml(sample_xml).expect("parse igd service");
        assert_eq!(ctrl, "/upnp/control/WANIPConn1");
        assert_eq!(st, "urn:schemas-upnp-org:service:WANIPConnection:1");

        let add_soap = build_add_port_mapping_soap(
            &st,
            19132,
            19132,
            "UDP",
            Ipv4Addr::new(192, 168, 1, 55),
            "BedrockDroid<evil>",
            3600,
        );
        assert!(add_soap.contains("<NewExternalPort>19132</NewExternalPort>"));
        assert!(add_soap.contains("<NewProtocol>UDP</NewProtocol>"));
        assert!(add_soap.contains("<NewInternalClient>192.168.1.55</NewInternalClient>"));
        assert!(!add_soap.contains("<evil>"));

        let del_soap = build_delete_port_mapping_soap(&st, 25565, "TCP");
        assert!(del_soap.contains("<NewExternalPort>25565</NewExternalPort>"));
        assert!(del_soap.contains("<NewProtocol>TCP</NewProtocol>"));
    }
}
