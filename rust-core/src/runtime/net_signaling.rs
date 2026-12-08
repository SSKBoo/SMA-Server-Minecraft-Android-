#![allow(unused_imports)]
use super::*;

pub fn set_mesh_role_json(config_json: &str) -> String {
    if let Ok(cfg) = serde_json::from_str::<crate::mesh_tunnel::MeshRoleConfig>(config_json) {
        if cfg.role == crate::mesh_tunnel::MeshRole::Client {
            stop_async_engine();
        }
    }
    match crate::mesh_tunnel::set_mesh_role_json(config_json) {
        Ok(snap) => serde_json::to_string(&snap).unwrap_or_else(|_| "{}".to_string()),
        Err(e) => format!("{{\"error\":{:?}}}", e),
    }
}

pub fn get_mesh_status_json() -> String {
    crate::mesh_tunnel::mesh_manager()
        .lock()
        .map(|m| serde_json::to_string(&m.status()).unwrap_or_else(|_| "{}".to_string()))
        .unwrap_or_else(|_| "{}".to_string())
}

pub fn create_mesh_invite(direct_addr: &str, relay_url: &str, room_id: &str) -> String {
    crate::mesh_tunnel::mesh_manager()
        .lock()
        .map(|m| match m.create_invite(direct_addr, relay_url, room_id) {
            Ok(inv) => inv,
            Err(e) => format!("ERR:{}", e),
        })
        .unwrap_or_else(|_| "ERR:mutex".to_string())
}

pub fn rotate_mesh_keypair() -> String {
    crate::mesh_tunnel::mesh_manager()
        .lock()
        .map(|mut m| m.rotate_keypair())
        .unwrap_or_default()
}

pub fn set_mesh_secret_key(secret: [u8; 32]) -> bool {
    if let Ok(mut m) = crate::mesh_tunnel::mesh_manager().lock() {
        m.set_secret_key(secret);
        return true;
    }
    false
}

/// Construye el string MOTD estándar de Minecraft Bedrock, sin comillas extra ni caracteres nulos.
pub fn build_bedrock_advertisement(motd_name: &str, ipv4_port: u16) -> String {
    let clean_name: String = motd_name
        .chars()
        .filter(|&c| c != ';' && c != '"' && c != '\0' && c != '\r' && c != '\n')
        .collect();
    let profile = active_engine_profile();
    let be_pack = crate::packs::active_bedrock_pack();
    let base_name = if clean_name.trim().is_empty() {
        "BedrockDroid RS"
    } else {
        clean_name.trim()
    };
    let name = format!("{}{}", base_name, be_pack.motd_suffix);
    let effective_port = if ipv4_port == 0 { 19132 } else { ipv4_port };
    let ipv6_port = effective_port.saturating_add(1);
    let sid = format!("{}", server_id());
    let profile_ver = profile.bedrock_version;
    let advertised_ver = if !be_pack.game_version.trim().is_empty()
        && be_pack.game_version.trim() != MOTD_ADVERTISED_VERSION
    {
        be_pack.game_version.clone()
    } else if profile_ver.trim().is_empty() || profile_ver.trim() == TARGET_BEDROCK_VERSION {
        MOTD_ADVERTISED_VERSION.to_string()
    } else {
        profile_ver
    };
    let max_players = be_pack.max_players.max(1);
    let proto =
        if be_pack.protocol_version > 0 && be_pack.protocol_version != TARGET_BEDROCK_PROTOCOL {
            be_pack.protocol_version
        } else {
            TARGET_BEDROCK_PROTOCOL
        };
    format!(
        "MCPE;{};{};{};0;{};{};Bedrock World;Survival;1;{};{};",
        name, proto, advertised_ver, max_players, sid, effective_port, ipv6_port
    )
}

pub(crate) fn normalize_ice_ip(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6
            .to_ipv4_mapped()
            .map(IpAddr::V4)
            .unwrap_or(IpAddr::V6(v6)),
        IpAddr::V4(v4) => IpAddr::V4(v4),
    }
}

pub fn is_private_or_loopback_ip(ip: IpAddr) -> bool {
    match normalize_ice_ip(ip) {
        IpAddr::V4(v4) => {
            v4.is_private() || v4.is_loopback() || v4.is_link_local() || v4.is_unspecified()
        }
        IpAddr::V6(v6) => v6.is_loopback() || v6.is_unspecified() || v6.is_unique_local(),
    }
}

/// Extrae líneas `a=candidate:...` de un SDP offer/answer para diagnóstico de conectividad ICE/STUN.
pub fn extract_sdp_ice_candidates(sdp: &str) -> Vec<String> {
    sdp.lines()
        .map(str::trim)
        .filter(|line| line.starts_with("a=candidate:"))
        .map(|line| line.trim_start_matches("a=candidate:").to_string())
        .collect()
}

/// Garantiza que el SDP answer incluya una línea `a=candidate:` UDP host con la IP local resuelta.
/// Si `str0m` no incluyó candidatos con esa IP, la inyecta antes de `a=end-of-candidates` (o al final).
pub fn ensure_sdp_ice_candidate(answer_sdp: &str, local_candidate: SocketAddr) -> (String, bool) {
    let target_ip = normalize_ice_ip(local_candidate.ip());
    let target_ip_str = target_ip.to_string();
    let existing = extract_sdp_ice_candidates(answer_sdp);
    if existing
        .iter()
        .any(|c| c.split_whitespace().any(|tok| tok == target_ip_str))
    {
        return (answer_sdp.to_string(), false);
    }

    let eol = if answer_sdp.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let cand_line = format!(
        "a=candidate:1 1 UDP 2130706431 {} {} typ host{}",
        target_ip_str,
        local_candidate.port(),
        eol
    );

    if let Some(pos) = answer_sdp.find("a=end-of-candidates") {
        let mut out = String::with_capacity(answer_sdp.len() + cand_line.len());
        out.push_str(&answer_sdp[..pos]);
        out.push_str(&cand_line);
        out.push_str(&answer_sdp[pos..]);
        return (out, true);
    }

    let mut out = answer_sdp.to_string();
    if !out.is_empty() && !out.ends_with('\n') {
        out.push_str(eol);
    }
    out.push_str(&cand_line);
    (out, true)
}

/// Resuelve una IP local concreta (no 0.0.0.0) normalizando direcciones IPv4-mapeadas en IPv6 para que
/// `str0m::Candidate::host` dentro de `Connection::answer` incluya un candidato ICE UDP válido en el SDP answer.
pub(crate) fn resolve_local_candidate_addr(
    preferred_ip: Option<IpAddr>,
    udp_port: u16,
) -> SocketAddr {
    let norm_preferred = preferred_ip.map(normalize_ice_ip);
    if let Some(ip) = norm_preferred {
        if !ip.is_unspecified() && !ip.is_loopback() {
            return SocketAddr::new(ip, udp_port);
        }
    }
    if let Ok(probe) = StdUdpSocket::bind("0.0.0.0:0") {
        if probe.connect("8.8.8.8:80").is_ok() {
            if let Ok(local) = probe.local_addr() {
                let norm = normalize_ice_ip(local.ip());
                if !norm.is_unspecified() && !norm.is_loopback() {
                    return SocketAddr::new(norm, udp_port);
                }
            }
        }
    }
    if let Some(ip) = norm_preferred {
        if !ip.is_unspecified() {
            return SocketAddr::new(ip, udp_port);
        }
    }
    SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), udp_port)
}

/// Abre sockets acompañantes IPv6 (`[::]:port`) para TCP (/v1/join) y UDP (WebRTC / Pong ::1)
/// devolviendo también el valor real de `IPV6_V6ONLY` leído directamente del descriptor `udp_sock`.
pub(crate) fn bind_optional_ipv6_sockets(port: u16) -> Option<(TcpListener, Arc<UdpSocket>, bool)> {
    let v6_addr = SocketAddr::new(IpAddr::V6(Ipv6Addr::UNSPECIFIED), port);

    let tcp_sock = socket2::Socket::new(
        socket2::Domain::IPV6,
        socket2::Type::STREAM,
        Some(socket2::Protocol::TCP),
    )
    .ok()?;
    let _ = tcp_sock.set_only_v6(true);
    let _ = tcp_sock.set_reuse_address(true);
    tcp_sock.set_nonblocking(true).ok()?;
    tcp_sock.bind(&v6_addr.into()).ok()?;
    tcp_sock.listen(128).ok()?;
    let std_tcp: std::net::TcpListener = tcp_sock.into();
    let tcp_v6 = TcpListener::from_std(std_tcp).ok()?;

    let udp_sock = socket2::Socket::new(
        socket2::Domain::IPV6,
        socket2::Type::DGRAM,
        Some(socket2::Protocol::UDP),
    )
    .ok()?;
    let _ = udp_sock.set_only_v6(true);
    let _ = udp_sock.set_reuse_address(true);
    #[cfg(not(target_os = "windows"))]
    let real_v6_only = udp_sock.only_v6().unwrap_or(true);
    #[cfg(target_os = "windows")]
    let real_v6_only = true;
    udp_sock.set_nonblocking(true).ok()?;
    udp_sock.bind(&v6_addr.into()).ok()?;
    let std_udp: std::net::UdpSocket = udp_sock.into();
    let udp_v6 = UdpSocket::from_std(std_udp).ok()?;

    Some((tcp_v6, Arc::new(udp_v6), real_v6_only))
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct JoinQueryParams {
    pub version: Option<String>,
    pub protocol: Option<u32>,
    pub platform: Option<String>,
    pub id: Option<u64>,
}

pub fn parse_join_query(query: &str) -> JoinQueryParams {
    let mut parsed = JoinQueryParams::default();
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        match k {
            "version" => {
                if !v.is_empty() {
                    parsed.version = Some(v.to_string());
                }
            }
            "protocol" => {
                parsed.protocol = v.parse::<u32>().ok();
            }
            "platform" => {
                if !v.is_empty() {
                    parsed.platform = Some(v.to_string());
                }
            }
            "id" => {
                parsed.id = v.parse::<u64>().ok();
            }
            _ => {}
        }
    }
    parsed
}

/// Política oficial Bedrock: si el protocolo numérico coincide (`protocol == 2225`),
/// se acepta el cliente aunque su semver difiera (ej. cliente `1.26.62` vs servidor `1.26.60`).
/// Si `via_version_enabled` está activo en `engine-profile.json`, acepta también protocolos cercanos compatibles.
pub fn is_protocol_compatible(client_protocol: Option<u32>, client_version: Option<&str>) -> bool {
    let via_enabled = active_engine_profile().via_version_enabled;
    let be_pack = crate::packs::active_bedrock_pack();
    if let Some(proto) = client_protocol {
        if proto == TARGET_BEDROCK_PROTOCOL || proto == be_pack.protocol_version {
            return true;
        }
        let min_p = be_pack.via_version_min_protocol.min(2100);
        let max_p = be_pack.via_version_max_protocol.max(2400);
        if via_enabled && (min_p..=max_p).contains(&proto) {
            log::info!(
                "[ViaVersion] Cliente Bedrock proto {} aceptado en modo multi-versión (target {})",
                proto,
                TARGET_BEDROCK_PROTOCOL
            );
            return true;
        }
        return false;
    }
    match client_version {
        None => true,
        Some(ver) => {
            ver == MOTD_ADVERTISED_VERSION
                || ver == TARGET_BEDROCK_VERSION
                || ver == active_engine_profile().bedrock_version
                || ver.starts_with("1.26.6")
                || ver.starts_with("26.6")
                || (via_enabled
                    && (ver.starts_with("1.21.")
                        || ver.starts_with("1.26.")
                        || ver.starts_with("26.")))
        }
    }
}

/// Decodificador compacto Base64/Base64URL para inspeccionar el payload JWT de `Login` sin dependencias externas.
pub(crate) fn decode_base64_segment(segment: &str) -> Option<Vec<u8>> {
    fn val(b: u8) -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' | b'-' => Some(62),
            b'/' | b'_' => Some(63),
            _ => None,
        }
    }
    let clean: Vec<u8> = segment
        .bytes()
        .filter(|&b| b != b'=' && !b.is_ascii_whitespace())
        .collect();
    if clean.len() < 4 {
        return None;
    }
    let mut out = Vec::with_capacity((clean.len() * 3) / 4);
    let mut i = 0usize;
    while i + 1 < clean.len() {
        let a = val(clean[i])?;
        let b = val(clean[i + 1])?;
        out.push((a << 2) | (b >> 4));
        if i + 2 < clean.len() {
            let c = val(clean[i + 2])?;
            out.push(((b & 0x0f) << 4) | (c >> 2));
            if i + 3 < clean.len() {
                let d = val(clean[i + 3])?;
                out.push(((c & 0x03) << 6) | d);
            }
        }
        i += 4;
    }
    Some(out)
}

#[cfg_attr(not(feature = "embedded-registries"), allow(dead_code))]
pub(crate) fn decode_zlib_b64_bytes(b64: &str) -> Option<Bytes> {
    let compressed = decode_base64_segment(b64)?;
    let mut decoder = ZlibDecoder::new(compressed.as_slice());
    let mut out = Vec::new();
    decoder.read_to_end(&mut out).ok()?;
    Some(Bytes::from(out))
}

pub(crate) fn find_json_display_name(text: &str) -> Option<String> {
    let unescaped;
    let hay = if text.contains("\\\"") {
        unescaped = text.replace("\\\"", "\"");
        unescaped.as_str()
    } else {
        text
    };
    for needle in [
        "\"displayName\"",
        "\"DisplayName\"",
        "\"ThirdPartyName\"",
        "\"thirdPartyName\"",
    ] {
        if let Some(pos) = hay.find(needle) {
            let rest = &hay[pos + needle.len()..];
            if let Some(colon_idx) = rest.find(':') {
                let after_colon = rest[colon_idx + 1..].trim_start();
                if let Some(quoted) = after_colon.strip_prefix('"') {
                    if let Some(end_quote) = quoted.find('"') {
                        let name = quoted[..end_quote].trim();
                        if !name.is_empty() && name.len() <= 32 {
                            return Some(name.to_string());
                        }
                    }
                }
            }
        }
    }
    None
}

/// Extrae el gamertag del cliente desde el cuerpo del paquete `Login` (JWT en claro o cadena Base64URL).
/// Copia/escanea de forma segura evitando decodificar tokens gigantes (>256 KB).
pub(crate) fn extract_jwt_chain_from_login(body: &[u8]) -> Option<Vec<String>> {
    let text = String::from_utf8_lossy(body);
    let idx = text.find("{\"chain\"")?;
    let slice = &text[idx..];
    let mut depth = 0i32;
    let mut end = None;
    for (i, ch) in slice.char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    end = Some(i + 1);
                    break;
                }
            }
            _ => {}
        }
    }
    let json_str = &slice[..end?];
    #[derive(serde::Deserialize)]
    struct ChainWrap {
        chain: Vec<String>,
    }
    serde_json::from_str::<ChainWrap>(json_str)
        .ok()
        .map(|c| c.chain)
}

pub fn extract_player_name_from_login(body: &[u8]) -> String {
    let text = String::from_utf8_lossy(body);
    if let Some(name) = find_json_display_name(&text) {
        return name;
    }
    for token in text.split(|c: char| {
        !(c.is_ascii_alphanumeric()
            || c == '-'
            || c == '_'
            || c == '+'
            || c == '/'
            || c == '.'
            || c == '=')
    }) {
        if token.len() < 16 || token.len() > 1_048_576 {
            continue;
        }
        let mut parts = token.splitn(4, '.');
        let _h = parts.next();
        let payload_seg = parts.next();
        let sig_seg = parts.next();
        if payload_seg.is_some() && sig_seg.is_some() && parts.next().is_none() {
            if let Some(decoded) = decode_base64_segment(payload_seg.unwrap_or_default()) {
                let payload_str = String::from_utf8_lossy(&decoded);
                if let Some(name) = find_json_display_name(&payload_str) {
                    return name;
                }
            }
        }
    }
    "Jugador Bedrock".to_string()
}

/// Atiende una conexión TCP entrante del servidor de señalización HTTP NetherNet (`/v1/join`).
#[allow(clippy::too_many_arguments)]
pub(crate) async fn handle_http_signaling_stream(
    mut stream: TcpStream,
    peer_addr: SocketAddr,
    udp_port: u16,
    network_id: u64,
    motd_string: String,
    host_key: SigningKey,
    peers: Arc<Mutex<HashMap<u64, PeerSession>>>,
    udp_socket: Arc<UdpSocket>,
) {
    let local_tcp_ip = stream.local_addr().ok().map(|a| a.ip());
    let mut buf = Vec::with_capacity(4096);
    let mut temp = [0u8; 4096];

    loop {
        match tokio::time::timeout(Duration::from_secs(5), stream.read(&mut temp)).await {
            Ok(Ok(0)) => return,
            Ok(Ok(n)) => {
                buf.extend_from_slice(&temp[..n]);
                // Los clientes Bedrock 26.60+ intentan primero un ClientHello TLS (0x16 0x03 ...).
                // Respondemos con http::TLS_REFUSAL para que reintenten de inmediato en HTTP plano.
                if http::is_tls(&buf) {
                    log::info!(
                        "Señalización HTTP recibida: ClientHello TLS desde {} -> enviando TLS_REFUSAL para downgrade a HTTP",
                        peer_addr
                    );
                    let _ = stream.write_all(&http::TLS_REFUSAL).await;
                    return;
                }
                if http::request_complete(&buf) {
                    break;
                }
                if buf.len() > http::MAX_MESSAGE {
                    log::warn!("Señalización HTTP excedió MAX_MESSAGE desde {}", peer_addr);
                    return;
                }
            }
            Ok(Err(err)) => {
                log::warn!(
                    "Error leyendo señalización HTTP desde {}: {}",
                    peer_addr,
                    err
                );
                return;
            }
            Err(_) => {
                log::warn!("Timeout leyendo señalización HTTP desde {}", peer_addr);
                return;
            }
        }
    }

    let req = match http::parse_request(&buf) {
        Ok(r) => r,
        Err(err) => {
            log::warn!(
                "Error parseando petición HTTP NetherNet de {}: {}",
                peer_addr,
                err
            );
            let resp = http::response(400, "text/plain", "Bad Request");
            let _ = stream.write_all(&resp).await;
            return;
        }
    };

    log::info!(
        "Señalización HTTP recibida: {} {} desde {} ({} bytes body)",
        req.method,
        req.path,
        peer_addr,
        req.body.len()
    );

    let (path_only, query_str) = req.path.split_once('?').unwrap_or((req.path, ""));

    // Fase 6: endpoint Prometheus en el mismo puerto HTTP de señalización.
    if req.method.eq_ignore_ascii_case("GET") && path_only == "/metrics" {
        let (connected, spawned, packets, bytes) = if let Ok(guard) = peers.lock() {
            (
                guard.len(),
                guard.values().filter(|p| p.progress.spawn_init).count(),
                guard
                    .values()
                    .map(|p| p.progress.outbound_packets_sent)
                    .sum::<u64>(),
                guard
                    .values()
                    .map(|p| p.progress.outbound_bytes_sent)
                    .sum::<u64>(),
            )
        } else {
            (0, 0, 0, 0)
        };
        let overrides = world_store()
            .lock()
            .map(|s| s.overrides_map().len())
            .unwrap_or(0);
        let uptime = current_engine_ctx()
            .map(|c| c.started_at.elapsed().as_secs())
            .unwrap_or(0);
        let body = format!(
            "# TYPE bedrockdroid_connected_peers gauge\n\
             bedrockdroid_connected_peers {}\n\
             # TYPE bedrockdroid_players_spawned gauge\n\
             bedrockdroid_players_spawned {}\n\
             # TYPE bedrockdroid_world_overrides gauge\n\
             bedrockdroid_world_overrides {}\n\
             # TYPE bedrockdroid_uptime_seconds gauge\n\
             bedrockdroid_uptime_seconds {}\n\
             # TYPE bedrockdroid_outbound_packets counter\n\
             bedrockdroid_outbound_packets {}\n\
             # TYPE bedrockdroid_outbound_bytes counter\n\
             bedrockdroid_outbound_bytes {}\n",
            connected, spawned, overrides, uptime, packets, bytes
        );
        let resp = http::response(200, "text/plain; version=0.0.4", &body);
        let _ = stream.write_all(&resp).await;
        return;
    }

    let query_params = parse_join_query(query_str);
    let proto_ok = is_protocol_compatible(query_params.protocol, query_params.version.as_deref());

    let expected_join_prefix = format!("{}/", PROBE_PATH);
    if req.method.eq_ignore_ascii_case("GET")
        && (path_only == PROBE_PATH
            || path_only == join_path(network_id)
            || path_only.starts_with(&expected_join_prefix))
    {
        if !proto_ok {
            let err_json = format!(
                r#"{{"error":"protocol_mismatch","expected_protocol":{},"got_protocol":{}}}"#,
                TARGET_BEDROCK_PROTOCOL,
                query_params.protocol.unwrap_or(0)
            );
            let resp = http::response(426, "application/json", &err_json);
            let _ = stream.write_all(&resp).await;
            return;
        }
        if let Some(ref client_ver) = query_params.version {
            log::info!(
                "Cliente NetherNet compatible (client_ver={} client_proto={:?} -> protocol_match=true)",
                client_ver,
                query_params.protocol
            );
        }
        let probe_json = format!(
            r#"{{"network_id":{},"protocol":{},"version":"{}","motd":"{}","client_compatible":true}}"#,
            network_id, TARGET_BEDROCK_PROTOCOL, MOTD_ADVERTISED_VERSION, motd_string
        );
        let resp = http::response(200, "application/json", &probe_json);
        let _ = stream.write_all(&resp).await;
    } else if req.method.eq_ignore_ascii_case("POST")
        && (path_only == PROBE_PATH
            || path_only == join_path(network_id)
            || path_only.starts_with(&expected_join_prefix))
    {
        if !proto_ok {
            let resp = http::response(426, "text/plain", "Protocol version mismatch");
            let _ = stream.write_all(&resp).await;
            return;
        }
        let offer_sdp = match std::str::from_utf8(req.body) {
            Ok(s) => s,
            Err(_) => {
                let resp = http::response(400, "text/plain", "Invalid UTF-8 SDP offer");
                let _ = stream.write_all(&resp).await;
                return;
            }
        };

        let local_candidate = resolve_local_candidate_addr(local_tcp_ip, udp_port);
        log::info!(
            "[NetherNet ICE] IP local utilizada para candidatos ICE: {} (preferred_tcp_ip={:?})",
            local_candidate,
            local_tcp_ip
        );
        let offer_candidates = extract_sdp_ice_candidates(offer_sdp);
        if !is_private_or_loopback_ip(peer_addr.ip())
            && is_private_or_loopback_ip(local_candidate.ip())
        {
            log::warn!(
                "[NetherNet ICE] Cliente externo {} recibirá candidato privado {} (detrás de NAT, verifica STUN/port-forwarding UDP {})",
                peer_addr,
                local_candidate,
                udp_port
            );
        }
        let now = Instant::now();
        let answer_res = if is_crash_protection_enabled() {
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                Connection::answer(offer_sdp, local_candidate, &host_key, now)
            })) {
                Ok(r) => r,
                Err(payload) => {
                    let bt = std::backtrace::Backtrace::force_capture();
                    let panic_msg = format!(
                        "[Rust Panic] Connection::answer HTTP desde {}: {}\n--- Rust Backtrace ---\n{}",
                        peer_addr,
                        panic_payload_to_string(payload),
                        bt
                    );
                    report_rust_crash(&panic_msg);
                    let resp = http::response(
                        500,
                        "text/plain",
                        "Internal Rust panic during WebRTC answer",
                    );
                    let _ = stream.write_all(&resp).await;
                    return;
                }
            }
        } else {
            Connection::answer(offer_sdp, local_candidate, &host_key, now)
        };
        match answer_res {
            Ok((mut conn, raw_answer_sdp)) => {
                let (answer_sdp, injected_fallback) =
                    ensure_sdp_ice_candidate(&raw_answer_sdp, local_candidate);
                let answer_candidates = extract_sdp_ice_candidates(&answer_sdp);
                log::info!(
                    "Señalización HTTP recibida: SDP offer procesado para {} (candidato ICE local={} | offer_cands={} | answer_cands={} | injected_fallback={} | client_ver={:?})",
                    peer_addr,
                    local_candidate,
                    offer_candidates.len(),
                    answer_candidates.len(),
                    injected_fallback,
                    query_params.version
                );
                log::info!(
                    "[NetherNet SDP] Respuesta SDP completa para {} (candidatos={:?}):\n{}",
                    peer_addr,
                    answer_candidates,
                    answer_sdp
                );

                while let Some(tx) = conn.poll_transmit() {
                    let _ = udp_socket.send_to(&tx.contents, tx.destination).await;
                }

                let session_id = next_unique_session_id();
                let _ = query_params.id;
                let _ = network_id;

                let mut server_busy = false;
                if let Ok(mut guard) = peers.lock() {
                    if guard.len() >= MAX_ACTIVE_PEERS {
                        server_busy = true;
                    } else {
                        let init_progress = SessionProgress {
                            local_ice_candidate: local_candidate.to_string(),
                            ..Default::default()
                        };
                        guard.insert(
                            session_id,
                            PeerSession {
                                conn,
                                session: ServerConnection::nethernet(host_key.clone()),
                                remote_addr: peer_addr,
                                progress: init_progress,
                            },
                        );
                    }
                }
                if server_busy {
                    let resp = http::response(503, "text/plain", "server busy");
                    let _ = stream.write_all(&resp).await;
                    return;
                }

                let resp = http::response(200, "application/sdp", &answer_sdp);
                let _ = stream.write_all(&resp).await;
            }
            Err(err) => {
                log::warn!(
                    "Error en Connection::answer para oferta WebRTC de {}: {}",
                    peer_addr,
                    err
                );
                let resp = http::response(500, "text/plain", &err.to_string());
                let _ = stream.write_all(&resp).await;
            }
        }
    } else {
        let resp = http::response(404, "text/plain", "Not Found");
        let _ = stream.write_all(&resp).await;
    }
}

/// Verifica que el servidor de señalización HTTP NetherNet responde en `127.0.0.1:<port>` (TCP `GET /v1/join`).
pub fn send_ping_command(bedrock_port: u16) -> String {
    let target_port = if bedrock_port == 0 {
        19132
    } else {
        bedrock_port
    };
    let target_addr: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), target_port);
    let host_header = format!("127.0.0.1:{}", target_port);

    let started = Instant::now();
    let mut stream = match StdTcpStream::connect_timeout(&target_addr, Duration::from_secs(2)) {
        Ok(s) => s,
        Err(e) => {
            let msg = format!(
                "[PING] Sin respuesta del servidor (timeout) en TCP {}: {}",
                target_addr, e
            );
            log::warn!("{}", msg);
            return msg;
        }
    };

    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));

    let req_bytes = http::probe_request(&host_header);
    if let Err(e) = stream.write_all(&req_bytes) {
        let msg = format!(
            "[PING] Error enviando petición HTTP GET {} a {}: {}",
            PROBE_PATH, target_addr, e
        );
        log::warn!("{}", msg);
        return msg;
    }

    let mut resp_buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 512];
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                resp_buf.extend_from_slice(&chunk[..n]);
                if http::response_complete(&resp_buf) {
                    break;
                }
            }
            Err(_) => break,
        }
    }

    match http::parse_response(&resp_buf) {
        Ok((200, body)) => {
            let rtt_ms = started.elapsed().as_secs_f64() * 1000.0;
            let body_str = String::from_utf8_lossy(body).to_string();
            log::info!(
                "[PING] Servidor responde ({:.2} ms, NetherNet HTTP /v1/join): {}",
                rtt_ms,
                body_str
            );
            format!("[PING] Servidor responde ({:.2} ms): {}", rtt_ms, body_str)
        }
        Ok((status, _)) => {
            let msg = format!(
                "[PING] Respuesta HTTP inesperada (status={}) en {}",
                status, target_addr
            );
            log::warn!("{}", msg);
            "[PING] Sin respuesta del servidor (timeout).".to_string()
        }
        Err(_) => {
            log::warn!("[PING] Sin respuesta del servidor (timeout).");
            "[PING] Sin respuesta del servidor (timeout).".to_string()
        }
    }
}
