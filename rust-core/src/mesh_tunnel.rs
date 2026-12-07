use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use rand_core::{OsRng, RngCore};
use serde::{Deserialize, Serialize};
use snow::{Builder, StatelessTransportState};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use x25519_dalek::{PublicKey, StaticSecret};

pub const NOISE_PARAMS: &str = "Noise_IKpsk2_25519_ChaChaPoly_BLAKE2s";
pub const NM2_MAGIC: [u8; 3] = [0x4E, 0x4D, 0x32]; // "NM2"
pub const REKEY_MAX_SECS: u64 = 120;
pub const REKEY_MAX_MESSAGES: u64 = 1 << 20;
pub const MAX_MESH_PEERS: usize = 32;
pub const MAX_TCP_STREAMS_PER_PEER: usize = 16;
pub const STALE_DIRECT_SECS: u64 = 5;

pub const FRAME_KIND_UDP_BEDROCK: u8 = 0x01;
pub const FRAME_KIND_TCP_STREAM: u8 = 0x02;
pub const FRAME_KIND_KEEPALIVE: u8 = 0x03;

pub const TCP_FLAG_OPEN_JAVA: u8 = 0x01;
pub const TCP_FLAG_DATA: u8 = 0x02;
pub const TCP_FLAG_CLOSE: u8 = 0x04;
pub const TCP_FLAG_OPEN_BEDROCK_SIG: u8 = 0x08;

pub const KA_FLAG_PING: u8 = 0x01;
pub const KA_FLAG_PONG: u8 = 0x02;

const PACKET_TYPE_HANDSHAKE_INIT: u8 = 0x10;
const PACKET_TYPE_HANDSHAKE_RESP: u8 = 0x11;
const PACKET_TYPE_TRANSPORT: u8 = 0x12;

const RAKNET_OFFLINE_MAGIC: [u8; 16] = [
    0x00, 0xFF, 0xFF, 0x00, 0xFE, 0xFE, 0xFE, 0xFE, 0xFD, 0xFD, 0xFD, 0xFD, 0x12, 0x34, 0x56, 0x78,
];

/// Construye `UnconnectedPong (0x1c)` en respuesta a pings RakNet `0x01`/`0x02` para aparecer en Amigos -> Partidas LAN.
pub fn build_raknet_unconnected_pong(
    ping_pkt: &[u8],
    server_guid: u64,
    motd: &str,
    local_port: u16,
) -> Option<Vec<u8>> {
    if ping_pkt.len() < 25 || (ping_pkt[0] != 0x01 && ping_pkt[0] != 0x02) {
        return None;
    }
    if ping_pkt[9..25] != RAKNET_OFFLINE_MAGIC {
        return None;
    }
    let payload = format!(
        "MCPE;{};{};1.26.60;1;10;{};BedrockDroid Mesh;Survival;1;{};{};",
        motd,
        crate::runtime::TARGET_BEDROCK_PROTOCOL,
        server_guid,
        local_port,
        local_port
    );
    let pb = payload.as_bytes();
    let mut out = Vec::with_capacity(35 + pb.len());
    out.push(0x1c);
    out.extend_from_slice(&ping_pkt[1..9]); // ping_time
    out.extend_from_slice(&server_guid.to_be_bytes());
    out.extend_from_slice(&RAKNET_OFFLINE_MAGIC);
    out.extend_from_slice(&(pb.len() as u16).to_be_bytes());
    out.extend_from_slice(pb);
    Some(out)
}

/// Construye el datagrama multicast LAN oficial de Minecraft Java (`224.0.2.60:4445`).
pub fn build_java_lan_announcement(motd: &str, tcp_port: u16) -> String {
    format!("[MOTD]{}[/MOTD][AD]{}[/AD]", motd, tcp_port)
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum MeshRole {
    #[default]
    Off,
    Host,
    Client,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum MeshRoute {
    #[default]
    DirectP2p,
    DerpNm2,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MeshKeypair {
    pub secret: [u8; 32],
    pub public: [u8; 32],
}

impl MeshKeypair {
    pub fn generate() -> Self {
        let secret = StaticSecret::random_from_rng(OsRng);
        let public = PublicKey::from(&secret);
        Self {
            secret: secret.to_bytes(),
            public: public.to_bytes(),
        }
    }

    pub fn from_secret(secret_bytes: [u8; 32]) -> Self {
        let secret = StaticSecret::from(secret_bytes);
        let public = PublicKey::from(&secret);
        Self {
            secret: secret_bytes,
            public: public.to_bytes(),
        }
    }

    pub fn public_b64(&self) -> String {
        B64.encode(self.public)
    }
}

/// Ventana deslizante anti-replay de 64 bits.
#[derive(Debug, Clone, Default)]
pub struct ReplayWindow {
    initialized: bool,
    last_seq: u64,
    bitmap: u64,
}

impl ReplayWindow {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn check(&self, seq: u64) -> bool {
        if !self.initialized {
            return true;
        }
        if seq > self.last_seq {
            return true;
        }
        let diff = self.last_seq - seq;
        if diff >= 64 {
            return false;
        }
        let mask = 1u64 << diff;
        (self.bitmap & mask) == 0
    }

    pub fn update(&mut self, seq: u64) {
        if !self.initialized {
            self.initialized = true;
            self.last_seq = seq;
            self.bitmap = 1;
            return;
        }
        if seq > self.last_seq {
            let shift = seq - self.last_seq;
            self.bitmap = if shift >= 64 {
                1
            } else {
                (self.bitmap << shift) | 1
            };
            self.last_seq = seq;
            return;
        }
        let diff = self.last_seq - seq;
        if diff < 64 {
            self.bitmap |= 1u64 << diff;
        }
    }

    pub fn check_and_update(&mut self, seq: u64) -> bool {
        if !self.check(seq) {
            return false;
        }
        self.update(seq);
        true
    }
}

/// Sesión cifrada `Noise_IKpsk2_25519_ChaChaPoly_BLAKE2s` con anti-replay y conteo de rekey.
pub struct NoiseTunnelSession {
    transport: StatelessTransportState,
    send_nonce: u64,
    replay: ReplayWindow,
    created_at: Instant,
    msg_count: u64,
}

impl NoiseTunnelSession {
    pub fn handshake_pair_for_test(
        init_keys: &MeshKeypair,
        resp_keys: &MeshKeypair,
        psk: &[u8; 32],
    ) -> Result<(Self, Self), String> {
        let mut init = Builder::new(NOISE_PARAMS.parse().map_err(|e| format!("{:?}", e))?)
            .local_private_key(&init_keys.secret)
            .map_err(|e| format!("init key: {}", e))?
            .remote_public_key(&resp_keys.public)
            .map_err(|e| format!("init remote: {}", e))?
            .psk(2, psk)
            .map_err(|e| format!("init psk: {}", e))?
            .build_initiator()
            .map_err(|e| format!("init builder: {}", e))?;

        let mut resp = Builder::new(NOISE_PARAMS.parse().map_err(|e| format!("{:?}", e))?)
            .local_private_key(&resp_keys.secret)
            .map_err(|e| format!("resp key: {}", e))?
            .psk(2, psk)
            .map_err(|e| format!("resp psk: {}", e))?
            .build_responder()
            .map_err(|e| format!("resp builder: {}", e))?;

        let mut buf1 = vec![0u8; 256];
        let len1 = init
            .write_message(&[], &mut buf1)
            .map_err(|e| format!("hs msg1 write: {}", e))?;
        let mut out1 = vec![0u8; 256];
        let _ = resp
            .read_message(&buf1[..len1], &mut out1)
            .map_err(|e| format!("hs msg1 read: {}", e))?;

        let mut buf2 = vec![0u8; 256];
        let len2 = resp
            .write_message(&[], &mut buf2)
            .map_err(|e| format!("hs msg2 write: {}", e))?;
        let mut out2 = vec![0u8; 256];
        let _ = init
            .read_message(&buf2[..len2], &mut out2)
            .map_err(|e| format!("hs msg2 read: {}", e))?;

        Ok((
            Self::from_transport(
                init.into_stateless_transport_mode()
                    .map_err(|e| format!("{}", e))?,
            ),
            Self::from_transport(
                resp.into_stateless_transport_mode()
                    .map_err(|e| format!("{}", e))?,
            ),
        ))
    }

    pub fn from_transport(transport: StatelessTransportState) -> Self {
        Self {
            transport,
            send_nonce: 0,
            replay: ReplayWindow::new(),
            created_at: Instant::now(),
            msg_count: 0,
        }
    }

    pub fn needs_rekey(&self) -> bool {
        self.msg_count >= REKEY_MAX_MESSAGES
            || self.created_at.elapsed().as_secs() >= REKEY_MAX_SECS
    }

    pub fn encrypt_frame(&mut self, plaintext: &[u8]) -> Result<Vec<u8>, String> {
        if self.needs_rekey() {
            return Err("rekey requerido: límite de mensajes o tiempo alcanzado".to_string());
        }
        let nonce = self.send_nonce;
        self.send_nonce = self.send_nonce.saturating_add(1);
        self.msg_count = self.msg_count.saturating_add(1);

        let mut out = vec![0u8; 1 + 8 + plaintext.len() + 32];
        out[0] = PACKET_TYPE_TRANSPORT;
        out[1..9].copy_from_slice(&nonce.to_be_bytes());
        let len = self
            .transport
            .write_message(nonce, plaintext, &mut out[9..])
            .map_err(|e| format!("noise encrypt: {}", e))?;
        out.truncate(9 + len);
        Ok(out)
    }

    pub fn decrypt_frame(&mut self, packet: &[u8]) -> Result<Vec<u8>, String> {
        if self.needs_rekey() {
            return Err("rekey requerido: límite de mensajes o tiempo alcanzado".to_string());
        }
        if packet.len() < 9 || packet[0] != PACKET_TYPE_TRANSPORT {
            return Err("paquete transport inválido".to_string());
        }
        let nonce = u64::from_be_bytes(packet[1..9].try_into().map_err(|_| "nonce")?);
        if !self.replay.check(nonce) {
            return Err("replay detectado".to_string());
        }
        let mut out = vec![0u8; packet.len()];
        let len = self
            .transport
            .read_message(nonce, &packet[9..], &mut out)
            .map_err(|e| format!("noise decrypt: {}", e))?;
        self.replay.update(nonce);
        self.msg_count = self.msg_count.saturating_add(1);
        out.truncate(len);
        Ok(out)
    }
}

/// Cabecera multiplexada de 6 bytes: `[kind: u8][flags: u8][stream_id: u32 BE][payload]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MuxFrame {
    pub kind: u8,
    pub flags: u8,
    pub stream_id: u32,
    pub payload: Vec<u8>,
}

impl MuxFrame {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(6 + self.payload.len());
        out.push(self.kind);
        out.push(self.flags);
        out.extend_from_slice(&self.stream_id.to_be_bytes());
        out.extend_from_slice(&self.payload);
        out
    }

    pub fn decode(data: &[u8]) -> Option<Self> {
        if data.len() < 6 {
            return None;
        }
        Some(Self {
            kind: data[0],
            flags: data[1],
            stream_id: u32::from_be_bytes([data[2], data[3], data[4], data[5]]),
            payload: data[6..].to_vec(),
        })
    }
}

/// Relay NM2: `[0x4E, 0x4D, 0x32, dst_pubkey(32B), inner_frame]`.
pub fn encode_nm2_frame(dst_pubkey: &[u8; 32], inner: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(3 + 32 + inner.len());
    out.extend_from_slice(&NM2_MAGIC);
    out.extend_from_slice(dst_pubkey);
    out.extend_from_slice(inner);
    out
}

pub fn decode_nm2_frame(pkt: &[u8]) -> Option<([u8; 32], &[u8])> {
    if pkt.len() < 35 || pkt[0..3] != NM2_MAGIC {
        return None;
    }
    let mut dst = [0u8; 32];
    dst.copy_from_slice(&pkt[3..35]);
    Some((dst, &pkt[35..]))
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MeshInvite {
    pub host_pubkey: String,
    pub psk: String,
    pub relay_url: String,
    pub direct_addr: String,
    #[serde(default)]
    pub wan_addr: String,
    pub room_id: String,
}

const STUN_MAGIC_COOKIE: [u8; 4] = [0x21, 0x12, 0xA4, 0x42];

pub fn build_stun_binding_request(txn_id: [u8; 12]) -> [u8; 20] {
    let mut pkt = [0u8; 20];
    pkt[0] = 0x00;
    pkt[1] = 0x01; // Binding Request
    pkt[2] = 0x00;
    pkt[3] = 0x00; // Length = 0
    pkt[4..8].copy_from_slice(&STUN_MAGIC_COOKIE);
    pkt[8..20].copy_from_slice(&txn_id);
    pkt
}

/// Parsea una respuesta RFC 5389 STUN Binding Response (`0x0101`) devolviendo el `SocketAddr` público (XOR-MAPPED-ADDRESS o MAPPED-ADDRESS).
pub fn parse_stun_mapped_addr(pkt: &[u8]) -> Option<SocketAddr> {
    if pkt.len() < 20 || pkt[0] != 0x01 || pkt[1] != 0x01 || pkt[4..8] != STUN_MAGIC_COOKIE {
        return None;
    }
    let msg_len = u16::from_be_bytes([pkt[2], pkt[3]]) as usize;
    let end = (20 + msg_len).min(pkt.len());
    let mut pos = 20usize;
    while pos + 4 <= end {
        let attr_type = u16::from_be_bytes([pkt[pos], pkt[pos + 1]]);
        let attr_len = u16::from_be_bytes([pkt[pos + 2], pkt[pos + 3]]) as usize;
        pos += 4;
        if pos + attr_len > end {
            break;
        }
        let val = &pkt[pos..pos + attr_len];
        if (attr_type == 0x0020 || attr_type == 0x0001) && val.len() >= 8 {
            let family = val[1];
            let raw_port = u16::from_be_bytes([val[2], val[3]]);
            let port = if attr_type == 0x0020 {
                raw_port ^ 0x2112
            } else {
                raw_port
            };
            if family == 0x01 {
                let mut ip = [val[4], val[5], val[6], val[7]];
                if attr_type == 0x0020 {
                    for i in 0..4 {
                        ip[i] ^= STUN_MAGIC_COOKIE[i];
                    }
                }
                return Some(SocketAddr::from((ip, port)));
            }
        }
        pos += (attr_len + 3) & !3;
    }
    None
}

async fn send_stun_probes(sock: &UdpSocket) {
    let txn_id = [0x42, 0x44, 0x52, 0x53, 1, 2, 3, 4, 5, 6, 7, 8];
    let req = build_stun_binding_request(txn_id);
    for server in ["stun.l.google.com:19302", "stun.cloudflare.com:3478"] {
        if let Ok(Ok(mut addrs)) =
            tokio::time::timeout(Duration::from_millis(800), tokio::net::lookup_host(server)).await
        {
            if let Some(addr) = addrs.find(|a| a.is_ipv4()) {
                let _ = sock.send_to(&req, addr).await;
            }
        }
    }
}

async fn bind_udp_with_retry(addr: &str) -> std::io::Result<UdpSocket> {
    let mut last_err = None;
    for _ in 0..10 {
        match UdpSocket::bind(addr).await {
            Ok(s) => return Ok(s),
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
                last_err = Some(e);
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            Err(e) => return Err(e),
        }
    }
    Err(last_err
        .unwrap_or_else(|| std::io::Error::new(std::io::ErrorKind::AddrInUse, "udp bind retry")))
}

async fn bind_tcp_with_retry(addr: &str) -> std::io::Result<TcpListener> {
    let mut last_err = None;
    for _ in 0..10 {
        match TcpListener::bind(addr).await {
            Ok(s) => return Ok(s),
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
                last_err = Some(e);
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            Err(e) => return Err(e),
        }
    }
    Err(last_err
        .unwrap_or_else(|| std::io::Error::new(std::io::ErrorKind::AddrInUse, "tcp bind retry")))
}

fn parse_relay_socket_addr(relay_url: &str) -> Option<SocketAddr> {
    let trimmed = relay_url
        .trim()
        .trim_start_matches("udp://")
        .trim_start_matches("nm2://");
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(sa) = trimmed.parse::<SocketAddr>() {
        return Some(sa);
    }
    std::net::ToSocketAddrs::to_socket_addrs(trimmed)
        .ok()
        .and_then(|mut it| it.find(|a| a.is_ipv4()))
}

impl MeshInvite {
    pub fn encode_base64(&self) -> Result<String, String> {
        let json = serde_json::to_vec(self).map_err(|e| format!("invite json: {}", e))?;
        Ok(B64.encode(json))
    }

    pub fn decode_base64(b64: &str) -> Result<Self, String> {
        let raw = B64
            .decode(b64.trim())
            .map_err(|e| format!("invite b64: {}", e))?;
        serde_json::from_slice(&raw).map_err(|e| format!("invite parse: {}", e))
    }

    pub fn host_pubkey_bytes(&self) -> Result<[u8; 32], String> {
        let raw = B64
            .decode(self.host_pubkey.trim())
            .map_err(|e| format!("pubkey b64: {}", e))?;
        raw.try_into()
            .map_err(|_| "host_pubkey debe medir 32 bytes".to_string())
    }

    pub fn psk_bytes(&self) -> Result<[u8; 32], String> {
        let raw = B64
            .decode(self.psk.trim())
            .map_err(|e| format!("psk b64: {}", e))?;
        raw.try_into()
            .map_err(|_| "psk debe medir 32 bytes".to_string())
    }
}

/// Valida fail-closed una invitación Mesh en Base64: Base64, JSON, host_pubkey 32B, psk 32B y al menos un endpoint válido (`direct_addr`, `wan_addr` o `relay_url`).
pub fn validate_invite_b64(b64: &str) -> Result<MeshInvite, String> {
    let inv = MeshInvite::decode_base64(b64)?;
    let _ = inv.host_pubkey_bytes()?;
    let _ = inv.psk_bytes()?;
    let direct_ok = inv.direct_addr.trim().parse::<SocketAddr>().is_ok();
    let wan_ok =
        !inv.wan_addr.trim().is_empty() && inv.wan_addr.trim().parse::<SocketAddr>().is_ok();
    let relay_ok = !inv.relay_url.trim().is_empty();
    if !direct_ok && !wan_ok && !relay_ok {
        return Err(format!("direct_addr inválido: {}", inv.direct_addr));
    }
    Ok(inv)
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct MeshRoleConfig {
    pub role: MeshRole,
    #[serde(default = "default_mesh_port")]
    pub mesh_port: u16,
    #[serde(default = "default_bedrock_port")]
    pub local_bedrock_port: u16,
    #[serde(default = "default_java_port")]
    pub local_java_port: u16,
    #[serde(default)]
    pub invite_b64: String,
    #[serde(default)]
    pub relay_url: String,
    #[serde(default)]
    pub direct_addr: String,
    #[serde(default)]
    pub room_id: String,
    #[serde(default)]
    pub lan_bridge: bool,
}

fn default_mesh_port() -> u16 {
    19150
}
fn default_bedrock_port() -> u16 {
    19140
}
fn default_java_port() -> u16 {
    25565
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct MeshStatusSnapshot {
    pub role: MeshRole,
    pub route: MeshRoute,
    pub rtt_ms: u32,
    pub connected_peers: usize,
    pub room_id: String,
    pub public_key_b64: String,
    pub mesh_port: u16,
    #[serde(default)]
    pub public_addr: String,
    #[serde(default)]
    pub upnp_mapped: bool,
}

pub struct MeshManager {
    keypair: MeshKeypair,
    psk: [u8; 32],
    status: MeshStatusSnapshot,
    cancel: Option<CancellationToken>,
}

impl Default for MeshManager {
    fn default() -> Self {
        Self::new()
    }
}

impl MeshManager {
    pub fn new() -> Self {
        let keypair = MeshKeypair::generate();
        let mut psk = [0u8; 32];
        OsRng.fill_bytes(&mut psk);
        let pub_b64 = keypair.public_b64();
        Self {
            keypair,
            psk,
            status: MeshStatusSnapshot {
                role: MeshRole::Off,
                route: MeshRoute::DirectP2p,
                rtt_ms: 0,
                connected_peers: 0,
                room_id: "bedrockdroid-room".to_string(),
                public_key_b64: pub_b64,
                mesh_port: 19150,
                public_addr: String::new(),
                upnp_mapped: false,
            },
            cancel: None,
        }
    }

    pub fn set_secret_key(&mut self, secret: [u8; 32]) {
        self.keypair = MeshKeypair::from_secret(secret);
        self.status.public_key_b64 = self.keypair.public_b64();
    }

    pub fn rotate_keypair(&mut self) -> String {
        self.keypair = MeshKeypair::generate();
        OsRng.fill_bytes(&mut self.psk);
        self.status.public_key_b64 = self.keypair.public_b64();
        self.status.public_key_b64.clone()
    }

    pub fn status(&self) -> MeshStatusSnapshot {
        self.status.clone()
    }

    pub fn create_invite(
        &self,
        direct_addr: &str,
        relay_url: &str,
        room_id: &str,
    ) -> Result<String, String> {
        let wan_addr = if !self.status.public_addr.is_empty()
            && self.status.public_addr != direct_addr.trim()
        {
            self.status.public_addr.clone()
        } else {
            String::new()
        };
        let inv = MeshInvite {
            host_pubkey: self.keypair.public_b64(),
            psk: B64.encode(self.psk),
            relay_url: relay_url.to_string(),
            direct_addr: direct_addr.to_string(),
            wan_addr,
            room_id: if room_id.is_empty() {
                self.status.room_id.clone()
            } else {
                room_id.to_string()
            },
        };
        inv.encode_base64()
    }

    pub fn stop(&mut self) {
        if let Some(c) = self.cancel.take() {
            c.cancel();
        }
        self.status.role = MeshRole::Off;
        self.status.connected_peers = 0;
        self.status.rtt_ms = 0;
    }
}

static MESH_MANAGER: OnceLock<Mutex<MeshManager>> = OnceLock::new();
static MESH_RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();

pub fn mesh_manager() -> &'static Mutex<MeshManager> {
    MESH_MANAGER.get_or_init(|| Mutex::new(MeshManager::new()))
}

fn mesh_rt() -> Result<&'static tokio::runtime::Runtime, String> {
    if let Some(rt) = MESH_RUNTIME.get() {
        return Ok(rt);
    }
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(|e| format!("mesh tokio runtime: {}", e))?;
    let _ = MESH_RUNTIME.set(rt);
    MESH_RUNTIME
        .get()
        .ok_or_else(|| "mesh tokio runtime init failed".to_string())
}

pub fn set_mesh_role_json(config_json: &str) -> Result<MeshStatusSnapshot, String> {
    let cfg: MeshRoleConfig =
        serde_json::from_str(config_json).map_err(|e| format!("mesh config json: {}", e))?;

    let (keypair, psk, cancel) = {
        let mut mgr = mesh_manager()
            .lock()
            .map_err(|_| "mesh mutex poisoned".to_string())?;
        mgr.stop();
        if cfg.role == MeshRole::Off {
            return Ok(mgr.status());
        }
        let token = CancellationToken::new();
        mgr.cancel = Some(token.clone());
        mgr.status.role = cfg.role;
        mgr.status.mesh_port = cfg.mesh_port;
        if !cfg.room_id.is_empty() {
            mgr.status.room_id = cfg.room_id.clone();
        }
        (mgr.keypair.clone(), mgr.psk, token)
    };

    match cfg.role {
        MeshRole::Off => {}
        MeshRole::Host => {
            let rt = mesh_rt()?;
            let bind_port = cfg.mesh_port;
            let sock = rt
                .block_on(bind_udp_with_retry(&format!("0.0.0.0:{}", bind_port)))
                .map_err(|e| format!("mesh host bind 0.0.0.0:{}: {}", bind_port, e))?;
            let actual_port = sock.local_addr().map(|a| a.port()).unwrap_or(bind_port);
            if let Ok(mut mgr) = mesh_manager().lock() {
                mgr.status.mesh_port = actual_port;
                mgr.status.upnp_mapped = false;
            }
            // Abrir puerto UDP del Host Mesh en el router vía UPnP IGD en segundo plano
            rt.spawn_blocking(move || {
                match crate::net::upnp_nat::add_udp_port_mapping(actual_port, "BedrockDroid Mesh") {
                    Ok(msg) => {
                        log::info!("[Mesh UPnP] {}", msg);
                        if let Ok(mut mgr) = mesh_manager().lock() {
                            mgr.status.upnp_mapped = true;
                        }
                    }
                    Err(e) => {
                        log::info!("[Mesh UPnP] Sin mapeo automático ({})", e);
                    }
                }
            });
            let relay_addr = parse_relay_socket_addr(&cfg.relay_url);
            rt.spawn(run_mesh_host_with_relay(
                Arc::new(sock),
                keypair,
                psk,
                cfg.local_bedrock_port,
                cfg.local_java_port,
                relay_addr,
                cancel,
            ));
        }
        MeshRole::Client => {
            let rt = mesh_rt()?;
            let inv = validate_invite_b64(&cfg.invite_b64)?;
            let host_pub = inv.host_pubkey_bytes()?;
            let inv_psk = inv.psk_bytes()?;
            let mut candidates: Vec<(SocketAddr, bool)> = Vec::new();
            if let Ok(sa) = inv.direct_addr.trim().parse::<SocketAddr>() {
                candidates.push((sa, false));
            }
            if let Ok(wan) = inv.wan_addr.trim().parse::<SocketAddr>() {
                if !candidates.iter().any(|(a, _)| *a == wan) {
                    candidates.push((wan, false));
                }
            }
            if let Some(relay_sa) = parse_relay_socket_addr(&inv.relay_url) {
                candidates.push((relay_sa, true));
            } else if let Some(relay_sa) = parse_relay_socket_addr(&cfg.relay_url) {
                candidates.push((relay_sa, true));
            }
            if candidates.is_empty() {
                return Err("ningún endpoint Mesh alcanzable en la invitación".to_string());
            }
            if let Ok(mut mgr) = mesh_manager().lock() {
                if !inv.room_id.is_empty() {
                    mgr.status.room_id = inv.room_id.clone();
                }
            }
            let bind_ip = if cfg.lan_bridge {
                "0.0.0.0"
            } else {
                "127.0.0.1"
            };
            let udp_proxy = rt
                .block_on(bind_udp_with_retry(&format!(
                    "{}:{}",
                    bind_ip, cfg.local_bedrock_port
                )))
                .map_err(|e| format!("client udp proxy bind: {}", e))?;
            if cfg.lan_bridge {
                let _ = udp_proxy.set_broadcast(true);
            }
            let be_tcp_proxy = rt
                .block_on(bind_tcp_with_retry(&format!(
                    "{}:{}",
                    bind_ip, cfg.local_bedrock_port
                )))
                .map_err(|e| format!("client bedrock tcp bind: {}", e))?;
            let je_tcp_proxy = rt
                .block_on(bind_tcp_with_retry(&format!(
                    "{}:{}",
                    bind_ip, cfg.local_java_port
                )))
                .map_err(|e| format!("client java tcp bind: {}", e))?;

            rt.spawn(run_mesh_client_multi(
                keypair,
                host_pub,
                inv_psk,
                candidates,
                Arc::new(udp_proxy),
                be_tcp_proxy,
                je_tcp_proxy,
                cancel,
            ));
        }
    }

    mesh_manager()
        .lock()
        .map(|m| m.status())
        .map_err(|_| "mesh mutex poisoned".to_string())
}

#[allow(dead_code)]
async fn run_mesh_host(
    mesh_sock: Arc<UdpSocket>,
    keypair: MeshKeypair,
    psk: [u8; 32],
    local_bedrock_port: u16,
    local_java_port: u16,
    cancel: CancellationToken,
) {
    run_mesh_host_with_relay(
        mesh_sock,
        keypair,
        psk,
        local_bedrock_port,
        local_java_port,
        None,
        cancel,
    )
    .await;
}

async fn run_mesh_host_with_relay(
    mesh_sock: Arc<UdpSocket>,
    keypair: MeshKeypair,
    psk: [u8; 32],
    local_bedrock_port: u16,
    local_java_port: u16,
    relay_addr: Option<SocketAddr>,
    cancel: CancellationToken,
) {
    struct HostPeer {
        session: NoiseTunnelSession,
        via_relay_key: Option<[u8; 32]>,
        udp_streams: HashMap<u32, mpsc::Sender<Vec<u8>>>,
        tcp_streams: HashMap<u32, mpsc::Sender<Vec<u8>>>,
    }

    let mut peers: HashMap<SocketAddr, HostPeer> = HashMap::new();
    let (out_tx, mut out_rx) = mpsc::channel::<(SocketAddr, MuxFrame)>(256);
    let mut recv_buf = vec![0u8; 65535];

    // Descubrimiento STUN inicial y keepalive NAT cada 25s usando el mismo socket UDP
    let stun_sock = Arc::clone(&mesh_sock);
    let stun_cancel = cancel.clone();
    let host_pub_for_relay = keypair.public;
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(15));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                _ = stun_cancel.cancelled() => break,
                _ = tick.tick() => {
                    send_stun_probes(&stun_sock).await;
                    let reg = encode_nm2_frame(&host_pub_for_relay, &[]);
                    if let Some(raddr) = relay_addr {
                        let _ = stun_sock.send_to(&reg, raddr).await;
                    }
                    // Si el Relay UDP NM2 embebido corre en este mismo dispositivo, registrarse por loopback
                    let local_relay_port = embedded_relay_slot()
                        .lock()
                        .ok()
                        .filter(|st| st.status.running)
                        .map(|st| st.status.port);
                    if let Some(lp) = local_relay_port {
                        let lo = SocketAddr::from(([127, 0, 0, 1], lp));
                        let _ = stun_sock.send_to(&reg, lo).await;
                    }
                }
            }
        }
    });

    loop {
        tokio::select! {
            _ = cancel.cancelled() => break,
            Some((peer_addr, frame)) = out_rx.recv() => {
                if let Some(peer) = peers.get_mut(&peer_addr) {
                    if let Ok(enc) = peer.session.encrypt_frame(&frame.encode()) {
                        let wire = if let Some(dst_key) = peer.via_relay_key {
                            encode_nm2_frame(&dst_key, &enc)
                        } else {
                            enc
                        };
                        let _ = mesh_sock.send_to(&wire, peer_addr).await;
                    }
                }
            }
            res = mesh_sock.recv_from(&mut recv_buf) => {
                let Ok((len, src)) = res else { continue };
                let raw_pkt = &recv_buf[..len];
                if raw_pkt.is_empty() { continue; }
                // Respuesta STUN Binding Response (RFC 5389) -> actualiza public_addr WAN real
                if let Some(mapped) = parse_stun_mapped_addr(raw_pkt) {
                    let mapped_str = mapped.to_string();
                    if let Ok(mut mgr) = mesh_manager().lock() {
                        if mgr.status.public_addr != mapped_str {
                            log::info!("[Mesh STUN] Dirección pública NAT descubierta: {}", mapped_str);
                            mgr.status.public_addr = mapped_str;
                        }
                    }
                    continue;
                }
                let (via_relay_key, pkt) = if let Some((sender_key, inner)) = decode_nm2_frame(raw_pkt) {
                    (Some(sender_key), inner)
                } else {
                    (None, raw_pkt)
                };
                if pkt.is_empty() { continue; }
                match pkt[0] {
                    PACKET_TYPE_HANDSHAKE_INIT => {
                        let Ok(params) = NOISE_PARAMS.parse() else {
                            continue;
                        };
                        let Ok(b1) = Builder::new(params).local_private_key(&keypair.secret) else {
                            continue;
                        };
                        let Ok(b2) = b1.psk(2, &psk) else {
                            continue;
                        };
                        let Ok(mut resp) = b2.build_responder() else {
                            continue;
                        };
                        let mut dummy = vec![0u8; 256];
                        if resp.read_message(&pkt[1..], &mut dummy).is_err() { continue; }
                        let mut resp_buf = vec![PACKET_TYPE_HANDSHAKE_RESP; 256];
                        let Ok(rlen) = resp.write_message(&[], &mut resp_buf[1..]) else { continue };
                        resp_buf.truncate(1 + rlen);
                        let wire_resp = if let Some(dst_key) = via_relay_key {
                            encode_nm2_frame(&dst_key, &resp_buf)
                        } else {
                            resp_buf
                        };
                        let _ = mesh_sock.send_to(&wire_resp, src).await;
                        if !peers.contains_key(&src) && peers.len() >= MAX_MESH_PEERS {
                            continue;
                        }
                        if let Ok(t) = resp.into_stateless_transport_mode() {
                            peers.insert(src, HostPeer {
                                session: NoiseTunnelSession::from_transport(t),
                                via_relay_key,
                                udp_streams: HashMap::new(),
                                tcp_streams: HashMap::new(),
                            });
                            if let Ok(mut mgr) = mesh_manager().lock() {
                                mgr.status.connected_peers = peers.len();
                            }
                        }
                    }
                    PACKET_TYPE_TRANSPORT => {
                        let Some(peer) = peers.get_mut(&src) else { continue };
                        let Ok(plain) = peer.session.decrypt_frame(pkt) else { continue };
                        let Some(frame) = MuxFrame::decode(&plain) else { continue };
                        match frame.kind {
                            FRAME_KIND_KEEPALIVE => {
                                if frame.flags == KA_FLAG_PING {
                                    let pong = MuxFrame {
                                        kind: FRAME_KIND_KEEPALIVE,
                                        flags: KA_FLAG_PONG,
                                        stream_id: 0,
                                        payload: frame.payload,
                                    };
                                    if let Ok(enc) = peer.session.encrypt_frame(&pong.encode()) {
                                        let _ = mesh_sock.send_to(&enc, src).await;
                                    }
                                }
                            }
                            FRAME_KIND_UDP_BEDROCK => {
                                let sid = frame.stream_id;
                                peer.udp_streams.retain(|_, tx| !tx.is_closed());
                                if !peer.udp_streams.contains_key(&sid) {
                                    if peer.udp_streams.len() >= MAX_MESH_PEERS {
                                        continue;
                                    }
                                    if let Ok(lsock) = UdpSocket::bind("127.0.0.1:0").await {
                                        let target =
                                            SocketAddr::from(([127, 0, 0, 1], local_bedrock_port));
                                        let lsock = Arc::new(lsock);
                                        let (tx, mut rx) = mpsc::channel::<Vec<u8>>(128);
                                        peer.udp_streams.insert(sid, tx);
                                        let out_tx_c = out_tx.clone();
                                        let lsock_r = Arc::clone(&lsock);
                                        let cancel_c = cancel.clone();
                                        tokio::spawn(async move {
                                            let mut b = vec![0u8; 65535];
                                            loop {
                                                tokio::select! {
                                                    _ = cancel_c.cancelled() => break,
                                                    Some(d) = rx.recv() => {
                                                        let _ = lsock_r.send_to(&d, target).await;
                                                    }
                                                    r = lsock_r.recv_from(&mut b) => {
                                                        if let Ok((n, _)) = r {
                                                            let _ = out_tx_c.send((src, MuxFrame {
                                                                kind: FRAME_KIND_UDP_BEDROCK,
                                                                flags: 0,
                                                                stream_id: sid,
                                                                payload: b[..n].to_vec(),
                                                            })).await;
                                                        }
                                                    }
                                                }
                                            }
                                        });
                                    }
                                }
                                if let Some(tx) = peer.udp_streams.get(&sid) {
                                    let _ = tx.try_send(frame.payload);
                                }
                            }
                            FRAME_KIND_TCP_STREAM => {
                                if (frame.flags & (TCP_FLAG_OPEN_JAVA | TCP_FLAG_OPEN_BEDROCK_SIG)) != 0 {
                                    peer.tcp_streams.retain(|_, tx| !tx.is_closed());
                                    if peer.tcp_streams.len() >= MAX_TCP_STREAMS_PER_PEER {
                                        let _ = out_tx.try_send((src, MuxFrame { kind: FRAME_KIND_TCP_STREAM, flags: TCP_FLAG_CLOSE, stream_id: frame.stream_id, payload: Vec::new() }));
                                        continue;
                                    }
                                    let port = if (frame.flags & TCP_FLAG_OPEN_BEDROCK_SIG) != 0 {
                                        local_bedrock_port
                                    } else {
                                        local_java_port
                                    };
                                    let (tx, mut rx) = mpsc::channel::<Vec<u8>>(128);
                                    peer.tcp_streams.insert(frame.stream_id, tx);
                                    let out_tx_c = out_tx.clone();
                                    let sid = frame.stream_id;
                                    let cancel_c = cancel.clone();
                                    tokio::spawn(async move {
                                        let Ok(mut stream) = TcpStream::connect(format!("127.0.0.1:{}", port)).await else {
                                            let _ = out_tx_c.send((src, MuxFrame { kind: FRAME_KIND_TCP_STREAM, flags: TCP_FLAG_CLOSE, stream_id: sid, payload: Vec::new() })).await;
                                            return;
                                        };
                                        let (mut rd, mut wr) = stream.split();
                                        let mut buf = vec![0u8; 16384];
                                        loop {
                                            tokio::select! {
                                                _ = cancel_c.cancelled() => break,
                                                Some(d) = rx.recv() => {
                                                    if d.is_empty() || wr.write_all(&d).await.is_err() { break; }
                                                }
                                                r = rd.read(&mut buf) => {
                                                    match r {
                                                        Ok(0) | Err(_) => {
                                                            let _ = out_tx_c.send((src, MuxFrame { kind: FRAME_KIND_TCP_STREAM, flags: TCP_FLAG_CLOSE, stream_id: sid, payload: Vec::new() })).await;
                                                            break;
                                                        }
                                                        Ok(n) => {
                                                            let _ = out_tx_c.send((src, MuxFrame { kind: FRAME_KIND_TCP_STREAM, flags: TCP_FLAG_DATA, stream_id: sid, payload: buf[..n].to_vec() })).await;
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    });
                                } else if (frame.flags & TCP_FLAG_DATA) != 0 {
                                    if let Some(tx) = peer.tcp_streams.get(&frame.stream_id) {
                                        let _ = tx.try_send(frame.payload);
                                    }
                                } else if (frame.flags & TCP_FLAG_CLOSE) != 0 {
                                    if let Some(tx) = peer.tcp_streams.remove(&frame.stream_id) {
                                        let _ = tx.try_send(Vec::new());
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

async fn perform_client_handshake_multi(
    mesh_sock: &UdpSocket,
    keypair: &MeshKeypair,
    host_pub: &[u8; 32],
    psk: &[u8; 32],
    candidates: &[(SocketAddr, bool)],
    cancel: &CancellationToken,
) -> Option<(NoiseTunnelSession, SocketAddr, bool)> {
    let params = NOISE_PARAMS.parse().ok()?;
    let mut init = Builder::new(params)
        .local_private_key(&keypair.secret)
        .ok()?
        .remote_public_key(host_pub)
        .ok()?
        .psk(2, psk)
        .ok()?
        .build_initiator()
        .ok()?;
    let mut hs1 = vec![PACKET_TYPE_HANDSHAKE_INIT; 256];
    let l1 = init.write_message(&[], &mut hs1[1..]).ok()?;
    hs1.truncate(1 + l1);

    // Carrera Happy-Eyeballs: enviar Handshake Init a todos los candidatos (LAN, WAN STUN, Relay NM2)
    for &(addr, use_nm2) in candidates {
        if use_nm2 {
            let wire = encode_nm2_frame(host_pub, &hs1);
            let _ = mesh_sock.send_to(&wire, addr).await;
        } else {
            let _ = mesh_sock.send_to(&hs1, addr).await;
        }
    }

    let deadline = Instant::now() + Duration::from_secs(3);
    let mut rbuf = vec![0u8; 65535];
    while Instant::now() < deadline {
        let remaining = deadline.saturating_duration_since(Instant::now());
        let recv_res = tokio::select! {
            _ = cancel.cancelled() => return None,
            r = tokio::time::timeout(remaining, mesh_sock.recv_from(&mut rbuf)) => r,
        };
        let (n, src) = match recv_res {
            Ok(Ok(pair)) => pair,
            Ok(Err(_)) => continue, // Ignorar ICMP Port Unreachable (ECONNREFUSED / WSAECONNRESET) de un candidato muerto
            Err(_) => return None,  // Timeout
        };
        let raw = &rbuf[..n];
        let (used_relay, inner) = if let Some((_, payload)) = decode_nm2_frame(raw) {
            (true, payload)
        } else {
            (false, raw)
        };
        if inner.len() < 2 || inner[0] != PACKET_TYPE_HANDSHAKE_RESP {
            continue;
        }
        let mut dummy = vec![0u8; 256];
        if init.read_message(&inner[1..], &mut dummy).is_err() {
            continue;
        }
        let t = init.into_stateless_transport_mode().ok()?;
        return Some((NoiseTunnelSession::from_transport(t), src, used_relay));
    }
    None
}

#[allow(dead_code)]
async fn perform_client_handshake(
    mesh_sock: &UdpSocket,
    keypair: &MeshKeypair,
    host_pub: &[u8; 32],
    psk: &[u8; 32],
    host_addr: SocketAddr,
    cancel: &CancellationToken,
) -> Option<NoiseTunnelSession> {
    perform_client_handshake_multi(
        mesh_sock,
        keypair,
        host_pub,
        psk,
        &[(host_addr, false)],
        cancel,
    )
    .await
    .map(|(s, _, _)| s)
}

#[allow(dead_code, clippy::too_many_arguments)]
async fn run_mesh_client(
    keypair: MeshKeypair,
    host_pub: [u8; 32],
    psk: [u8; 32],
    host_addr: SocketAddr,
    udp_proxy: Arc<UdpSocket>,
    be_tcp_proxy: TcpListener,
    je_tcp_proxy: TcpListener,
    cancel: CancellationToken,
) {
    run_mesh_client_multi(
        keypair,
        host_pub,
        psk,
        vec![(host_addr, false)],
        udp_proxy,
        be_tcp_proxy,
        je_tcp_proxy,
        cancel,
    )
    .await;
}

#[allow(clippy::too_many_arguments)]
async fn run_mesh_client_multi(
    keypair: MeshKeypair,
    host_pub: [u8; 32],
    psk: [u8; 32],
    candidates: Vec<(SocketAddr, bool)>,
    udp_proxy: Arc<UdpSocket>,
    be_tcp_proxy: TcpListener,
    je_tcp_proxy: TcpListener,
    cancel: CancellationToken,
) {
    let Ok(mesh_sock) = UdpSocket::bind("0.0.0.0:0").await else {
        return;
    };
    let mesh_sock = Arc::new(mesh_sock);

    let (mut session, mut active_addr, mut active_relay) = loop {
        if cancel.is_cancelled() {
            return;
        }
        if let Some(res) = perform_client_handshake_multi(
            &mesh_sock,
            &keypair,
            &host_pub,
            &psk,
            &candidates,
            &cancel,
        )
        .await
        {
            break res;
        }
        tokio::select! {
            _ = cancel.cancelled() => return,
            _ = tokio::time::sleep(Duration::from_secs(2)) => {}
        }
    };
    if let Ok(mut mgr) = mesh_manager().lock() {
        mgr.status.connected_peers = 1;
        mgr.status.route = if active_relay {
            MeshRoute::DerpNm2
        } else {
            MeshRoute::DirectP2p
        };
    }

    let (to_tunnel_tx, mut to_tunnel_rx) = mpsc::channel::<MuxFrame>(256);
    let mut tcp_streams: HashMap<u32, mpsc::Sender<Vec<u8>>> = HashMap::new();
    let mut udp_addr_to_sid: HashMap<SocketAddr, u32> = HashMap::new();
    let mut udp_sid_to_addr: HashMap<u32, SocketAddr> = HashMap::new();
    let mut next_udp_stream_id: u32 = 1;
    let mut next_stream_id: u32 = 1;
    let mut ping_interval = tokio::time::interval(Duration::from_secs(2));
    ping_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut last_pong = Instant::now();

    let mut udp_buf = vec![0u8; 65535];
    let mut tunnel_buf = vec![0u8; 65535];
    let local_be_port = udp_proxy.local_addr().map(|a| a.port()).unwrap_or(19132);
    let local_je_port = je_tcp_proxy.local_addr().map(|a| a.port()).unwrap_or(25565);
    let lan_cancel = cancel.clone();
    tokio::spawn(async move {
        let Ok(mcast_sock) = UdpSocket::bind("0.0.0.0:0").await else {
            return;
        };
        let target = SocketAddr::from(([224, 0, 2, 60], 4445));
        let msg = build_java_lan_announcement("BedrockDroid Mesh", local_je_port);
        let mut tick = tokio::time::interval(Duration::from_millis(1500));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                _ = lan_cancel.cancelled() => break,
                _ = tick.tick() => {
                    let _ = mcast_sock.send_to(msg.as_bytes(), target).await;
                }
            }
        }
    });

    loop {
        tokio::select! {
            _ = cancel.cancelled() => break,
            _ = ping_interval.tick() => {
                if session.needs_rekey() {
                    if let Some((new_sess, new_addr, new_relay)) = perform_client_handshake_multi(
                        &mesh_sock,
                        &keypair,
                        &host_pub,
                        &psk,
                        &candidates,
                        &cancel,
                    )
                    .await
                    {
                        session = new_sess;
                        active_addr = new_addr;
                        active_relay = new_relay;
                        last_pong = Instant::now();
                    }
                }
                if last_pong.elapsed().as_secs() > STALE_DIRECT_SECS {
                    if let Some((new_sess, new_addr, new_relay)) = perform_client_handshake_multi(
                        &mesh_sock,
                        &keypair,
                        &host_pub,
                        &psk,
                        &candidates,
                        &cancel,
                    )
                    .await
                    {
                        session = new_sess;
                        active_addr = new_addr;
                        active_relay = new_relay;
                        last_pong = Instant::now();
                        if let Ok(mut mgr) = mesh_manager().lock() {
                            mgr.status.route = if active_relay {
                                MeshRoute::DerpNm2
                            } else {
                                MeshRoute::DirectP2p
                            };
                        }
                    }
                }
                let now_ms = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(0);
                let ping = MuxFrame {
                    kind: FRAME_KIND_KEEPALIVE,
                    flags: KA_FLAG_PING,
                    stream_id: 0,
                    payload: now_ms.to_be_bytes().to_vec(),
                };
                if let Ok(enc) = session.encrypt_frame(&ping.encode()) {
                    let wire = if active_relay {
                        encode_nm2_frame(&host_pub, &enc)
                    } else {
                        enc
                    };
                    let _ = mesh_sock.send_to(&wire, active_addr).await;
                }
            }
            Some(frame) = to_tunnel_rx.recv() => {
                if session.needs_rekey() {
                    if let Some((new_sess, new_addr, new_relay)) = perform_client_handshake_multi(
                        &mesh_sock,
                        &keypair,
                        &host_pub,
                        &psk,
                        &candidates,
                        &cancel,
                    )
                    .await
                    {
                        session = new_sess;
                        active_addr = new_addr;
                        active_relay = new_relay;
                    }
                }
                if let Ok(enc) = session.encrypt_frame(&frame.encode()) {
                    let wire = if active_relay {
                        encode_nm2_frame(&host_pub, &enc)
                    } else {
                        enc
                    };
                    let _ = mesh_sock.send_to(&wire, active_addr).await;
                }
            }
            r = udp_proxy.recv_from(&mut udp_buf) => {
                if let Ok((len, caddr)) = r {
                    if let Some(pong) = build_raknet_unconnected_pong(
                        &udp_buf[..len],
                        0x4244_524D_4553_4801,
                        "BedrockDroid Mesh",
                        local_be_port,
                    ) {
                        let _ = udp_proxy.send_to(&pong, caddr).await;
                        continue;
                    }
                    let sid = if let Some(&existing) = udp_addr_to_sid.get(&caddr) {
                        existing
                    } else if udp_addr_to_sid.len() < MAX_MESH_PEERS {
                        let assigned = next_udp_stream_id;
                        next_udp_stream_id = next_udp_stream_id.wrapping_add(1).max(1);
                        udp_addr_to_sid.insert(caddr, assigned);
                        udp_sid_to_addr.insert(assigned, caddr);
                        assigned
                    } else {
                        continue;
                    };
                    let f = MuxFrame {
                        kind: FRAME_KIND_UDP_BEDROCK,
                        flags: 0,
                        stream_id: sid,
                        payload: udp_buf[..len].to_vec(),
                    };
                    if let Ok(enc) = session.encrypt_frame(&f.encode()) {
                        let wire = if active_relay {
                            encode_nm2_frame(&host_pub, &enc)
                        } else {
                            enc
                        };
                        let _ = mesh_sock.send_to(&wire, active_addr).await;
                    }
                }
            }
            acc = be_tcp_proxy.accept() => {
                if let Ok((sock, _)) = acc {
                    tcp_streams.retain(|_, tx| !tx.is_closed());
                    if tcp_streams.len() >= MAX_TCP_STREAMS_PER_PEER {
                        drop(sock);
                        continue;
                    }
                    let sid = next_stream_id;
                    next_stream_id = next_stream_id.wrapping_add(1).max(1);
                    let (tx, rx) = mpsc::channel::<Vec<u8>>(128);
                    tcp_streams.insert(sid, tx);
                    spawn_client_tcp_forwarder(sock, sid, TCP_FLAG_OPEN_BEDROCK_SIG, to_tunnel_tx.clone(), rx, cancel.clone());
                }
            }
            acc = je_tcp_proxy.accept() => {
                if let Ok((sock, _)) = acc {
                    tcp_streams.retain(|_, tx| !tx.is_closed());
                    if tcp_streams.len() >= MAX_TCP_STREAMS_PER_PEER {
                        drop(sock);
                        continue;
                    }
                    let sid = next_stream_id;
                    next_stream_id = next_stream_id.wrapping_add(1).max(1);
                    let (tx, rx) = mpsc::channel::<Vec<u8>>(128);
                    tcp_streams.insert(sid, tx);
                    spawn_client_tcp_forwarder(sock, sid, TCP_FLAG_OPEN_JAVA, to_tunnel_tx.clone(), rx, cancel.clone());
                }
            }
            r = mesh_sock.recv_from(&mut tunnel_buf) => {
                if let Ok((len, _)) = r {
                    let raw = &tunnel_buf[..len];
                    let payload_in = if let Some((_, inner)) = decode_nm2_frame(raw) {
                        inner
                    } else {
                        raw
                    };
                    let Ok(plain) = session.decrypt_frame(payload_in) else { continue };
                    let Some(frame) = MuxFrame::decode(&plain) else { continue };
                    match frame.kind {
                        FRAME_KIND_KEEPALIVE if frame.flags == KA_FLAG_PONG && frame.payload.len() == 8 => {
                            last_pong = Instant::now();
                            let sent_ms = u64::from_be_bytes(frame.payload.try_into().unwrap_or([0; 8]));
                            let now_ms = std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .map(|d| d.as_millis() as u64)
                                .unwrap_or(sent_ms);
                            if let Ok(mut mgr) = mesh_manager().lock() {
                                mgr.status.route = MeshRoute::DirectP2p;
                                mgr.status.rtt_ms = now_ms.saturating_sub(sent_ms) as u32;
                            }
                        }
                        FRAME_KIND_UDP_BEDROCK => {
                            if let Some(&caddr) = udp_sid_to_addr.get(&frame.stream_id) {
                                let _ = udp_proxy.send_to(&frame.payload, caddr).await;
                            }
                        }
                        FRAME_KIND_TCP_STREAM => {
                            if (frame.flags & TCP_FLAG_DATA) != 0 {
                                if let Some(tx) = tcp_streams.get(&frame.stream_id) {
                                    let _ = tx.try_send(frame.payload);
                                }
                            } else if (frame.flags & TCP_FLAG_CLOSE) != 0 {
                                if let Some(tx) = tcp_streams.remove(&frame.stream_id) {
                                    let _ = tx.try_send(Vec::new());
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }
}

fn spawn_client_tcp_forwarder(
    mut sock: TcpStream,
    sid: u32,
    open_flag: u8,
    to_tunnel_tx: mpsc::Sender<MuxFrame>,
    mut from_tunnel_rx: mpsc::Receiver<Vec<u8>>,
    cancel: CancellationToken,
) {
    tokio::spawn(async move {
        let _ = to_tunnel_tx
            .send(MuxFrame {
                kind: FRAME_KIND_TCP_STREAM,
                flags: open_flag,
                stream_id: sid,
                payload: Vec::new(),
            })
            .await;
        let (mut rd, mut wr) = sock.split();
        let mut buf = vec![0u8; 16384];
        loop {
            tokio::select! {
                _ = cancel.cancelled() => break,
                Some(d) = from_tunnel_rx.recv() => {
                    if d.is_empty() || wr.write_all(&d).await.is_err() { break; }
                }
                r = rd.read(&mut buf) => {
                    match r {
                        Ok(0) | Err(_) => {
                            let _ = to_tunnel_tx.send(MuxFrame { kind: FRAME_KIND_TCP_STREAM, flags: TCP_FLAG_CLOSE, stream_id: sid, payload: Vec::new() }).await;
                            break;
                        }
                        Ok(n) => {
                            let _ = to_tunnel_tx.send(MuxFrame { kind: FRAME_KIND_TCP_STREAM, flags: TCP_FLAG_DATA, stream_id: sid, payload: buf[..n].to_vec() }).await;
                        }
                    }
                }
            }
        }
    });
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct EmbeddedRelayStatus {
    pub running: bool,
    pub port: u16,
    pub public_addr: String,
    pub upnp_mapped: bool,
    pub registered_peers: usize,
    pub relayed_packets: u64,
}

struct EmbeddedRelayState {
    status: EmbeddedRelayStatus,
    cancel: Option<CancellationToken>,
}

static EMBEDDED_RELAY: OnceLock<Mutex<EmbeddedRelayState>> = OnceLock::new();

fn embedded_relay_slot() -> &'static Mutex<EmbeddedRelayState> {
    EMBEDDED_RELAY.get_or_init(|| {
        Mutex::new(EmbeddedRelayState {
            status: EmbeddedRelayStatus {
                running: false,
                port: 19151,
                public_addr: String::new(),
                upnp_mapped: false,
                registered_peers: 0,
                relayed_packets: 0,
            },
            cancel: None,
        })
    })
}

fn synth_peer_key_from_addr(addr: SocketAddr) -> [u8; 32] {
    let mut key = [0u8; 32];
    key[0..4].copy_from_slice(b"NM2P");
    match addr {
        SocketAddr::V4(v4) => {
            key[4..8].copy_from_slice(&v4.ip().octets());
            key[8..10].copy_from_slice(&v4.port().to_be_bytes());
        }
        SocketAddr::V6(v6) => {
            key[4..20].copy_from_slice(&v6.ip().octets());
            key[20..22].copy_from_slice(&v6.port().to_be_bytes());
        }
    }
    key
}

async fn run_embedded_nm2_relay(sock: Arc<UdpSocket>, cancel: CancellationToken) {
    let mut by_key: HashMap<[u8; 32], (SocketAddr, Instant)> = HashMap::new();
    let mut by_addr: HashMap<SocketAddr, [u8; 32]> = HashMap::new();
    let mut buf = vec![0u8; 65535];

    let stun_sock = Arc::clone(&sock);
    let stun_cancel = cancel.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(25));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                _ = stun_cancel.cancelled() => break,
                _ = tick.tick() => {
                    send_stun_probes(&stun_sock).await;
                }
            }
        }
    });

    let mut gc_tick = tokio::time::interval(Duration::from_secs(30));
    gc_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    loop {
        tokio::select! {
            _ = cancel.cancelled() => break,
            _ = gc_tick.tick() => {
                let cutoff = Duration::from_secs(120);
                by_key.retain(|_, (_, seen)| seen.elapsed() < cutoff);
                by_addr.retain(|_, k| by_key.contains_key(k));
                if let Ok(mut st) = embedded_relay_slot().lock() {
                    st.status.registered_peers = by_key.len();
                }
            }
            res = sock.recv_from(&mut buf) => {
                let Ok((len, src)) = res else { continue };
                let pkt = &buf[..len];
                if let Some(mapped) = parse_stun_mapped_addr(pkt) {
                    let s = mapped.to_string();
                    if let Ok(mut st) = embedded_relay_slot().lock() {
                        st.status.public_addr = s;
                    }
                    continue;
                }
                let Some((target_key, inner)) = decode_nm2_frame(pkt) else {
                    continue;
                };
                if inner.is_empty() {
                    // Registro/keepalive de nodo (Host o Cliente)
                    by_key.insert(target_key, (src, Instant::now()));
                    by_addr.insert(src, target_key);
                    if let Ok(mut st) = embedded_relay_slot().lock() {
                        st.status.registered_peers = by_key.len();
                    }
                    continue;
                }
                let sender_key = *by_addr.entry(src).or_insert_with(|| {
                    let k = synth_peer_key_from_addr(src);
                    by_key.insert(k, (src, Instant::now()));
                    k
                });
                by_key.insert(sender_key, (src, Instant::now()));
                if let Some(&(dst_addr, _)) = by_key.get(&target_key) {
                    let fwd = encode_nm2_frame(&sender_key, inner);
                    let _ = sock.send_to(&fwd, dst_addr).await;
                    if let Ok(mut st) = embedded_relay_slot().lock() {
                        st.status.registered_peers = by_key.len();
                        st.status.relayed_packets = st.status.relayed_packets.saturating_add(1);
                    }
                }
            }
        }
    }
}

pub fn start_embedded_relay_json(port: u16) -> String {
    let target_port = if port == 0 { 19151 } else { port };
    let Ok(rt) = mesh_rt() else {
        return "{\"error\":\"mesh runtime no disponible\"}".to_string();
    };
    let cancel = {
        let Ok(mut st) = embedded_relay_slot().lock() else {
            return "{\"error\":\"relay mutex poisoned\"}".to_string();
        };
        if let Some(old) = st.cancel.take() {
            old.cancel();
        }
        let token = CancellationToken::new();
        st.cancel = Some(token.clone());
        st.status.running = true;
        st.status.port = target_port;
        st.status.upnp_mapped = false;
        st.status.registered_peers = 0;
        st.status.relayed_packets = 0;
        token
    };

    let sock = match rt.block_on(bind_udp_with_retry(&format!("0.0.0.0:{}", target_port))) {
        Ok(s) => s,
        Err(e) => {
            if let Ok(mut st) = embedded_relay_slot().lock() {
                st.status.running = false;
                st.cancel = None;
            }
            return serde_json::json!({ "error": format!("relay bind 0.0.0.0:{}: {}", target_port, e) }).to_string();
        }
    };
    let actual_port = sock.local_addr().map(|a| a.port()).unwrap_or(target_port);
    if let Ok(mut st) = embedded_relay_slot().lock() {
        st.status.port = actual_port;
    }

    rt.spawn_blocking(move || {
        if crate::net::upnp_nat::add_udp_port_mapping(actual_port, "BedrockDroid NM2 Relay").is_ok()
        {
            if let Ok(mut st) = embedded_relay_slot().lock() {
                st.status.upnp_mapped = true;
            }
        }
    });
    rt.spawn(run_embedded_nm2_relay(Arc::new(sock), cancel));

    get_embedded_relay_status_json()
}

pub fn stop_embedded_relay_json() -> String {
    if let Ok(mut st) = embedded_relay_slot().lock() {
        if let Some(c) = st.cancel.take() {
            c.cancel();
        }
        st.status.running = false;
        st.status.registered_peers = 0;
    }
    get_embedded_relay_status_json()
}

pub fn get_embedded_relay_status_json() -> String {
    embedded_relay_slot()
        .lock()
        .ok()
        .and_then(|st| serde_json::to_string(&st.status).ok())
        .unwrap_or_else(|| "{}".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_ikpsk2_handshake_and_replay_window() {
        let k_init = MeshKeypair::generate();
        let k_resp = MeshKeypair::generate();
        let psk = [0x42u8; 32];

        let (mut s_init, mut s_resp) =
            NoiseTunnelSession::handshake_pair_for_test(&k_init, &k_resp, &psk).unwrap();

        let f_udp = MuxFrame {
            kind: FRAME_KIND_UDP_BEDROCK,
            flags: 0,
            stream_id: 1,
            payload: b"bedrock-pkt".to_vec(),
        };
        let f_tcp = MuxFrame {
            kind: FRAME_KIND_TCP_STREAM,
            flags: TCP_FLAG_DATA,
            stream_id: 77,
            payload: b"java-pkt".to_vec(),
        };

        let enc1 = s_init.encrypt_frame(&f_udp.encode()).unwrap();
        let enc2 = s_init.encrypt_frame(&f_tcp.encode()).unwrap();

        let dec1 = MuxFrame::decode(&s_resp.decrypt_frame(&enc1).unwrap()).unwrap();
        let dec2 = MuxFrame::decode(&s_resp.decrypt_frame(&enc2).unwrap()).unwrap();
        assert_eq!(dec1, f_udp);
        assert_eq!(dec2, f_tcp);

        // Replay del paquete enc1 debe fallar cerrado.
        assert!(s_resp.decrypt_frame(&enc1).is_err());

        // ReplayWindow fuera de ventana (>64) debe rechazarse.
        let mut rw = ReplayWindow::new();
        assert!(rw.check_and_update(100));
        assert!(!rw.check_and_update(100));
        assert!(!rw.check_and_update(10));
        assert!(rw.check_and_update(95));
    }

    #[test]
    fn nm2_relay_and_mesh_invite_roundtrip() {
        let dst = [0xABu8; 32];
        let nm2 = encode_nm2_frame(&dst, b"encrypted-payload");
        let (parsed_dst, inner) = decode_nm2_frame(&nm2).unwrap();
        assert_eq!(parsed_dst, dst);
        assert_eq!(inner, b"encrypted-payload");

        let mut mgr = MeshManager::new();
        let b64 = mgr
            .create_invite("127.0.0.1:19150", "wss://relay.example", "sala-1")
            .unwrap();
        let inv = MeshInvite::decode_base64(&b64).unwrap();
        assert_eq!(inv.room_id, "sala-1");
        assert_eq!(inv.host_pubkey_bytes().unwrap(), mgr.keypair.public);
        assert_eq!(inv.psk_bytes().unwrap(), mgr.psk);

        // Cambio limpio Host -> Client -> Host (sin panic).
        let old_pub = mgr.status().public_key_b64;
        let new_pub = mgr.rotate_keypair();
        assert_ne!(old_pub, new_pub);
        mgr.stop();
        assert_eq!(mgr.status().role, MeshRole::Off);
    }

    #[test]
    fn raknet_unconnected_pong_responds_to_0x01_and_0x02_pings() {
        for pid in [0x01u8, 0x02u8] {
            let mut ping = vec![pid];
            ping.extend_from_slice(&12345678i64.to_be_bytes());
            ping.extend_from_slice(&RAKNET_OFFLINE_MAGIC);
            let pong = build_raknet_unconnected_pong(&ping, 0x1122_3344, "MeshLAN", 19132)
                .expect("pong valido");
            assert_eq!(pong[0], 0x1c);
            assert_eq!(&pong[1..9], &12345678i64.to_be_bytes());
            assert_eq!(&pong[17..33], &RAKNET_OFFLINE_MAGIC);
            let str_len = u16::from_be_bytes([pong[33], pong[34]]) as usize;
            let text = std::str::from_utf8(&pong[35..35 + str_len]).unwrap();
            assert!(text.contains("MCPE;MeshLAN;2225;"));
            assert!(text.contains(";19132;19132;"));
        }
        assert!(build_raknet_unconnected_pong(&[0x05; 30], 1, "x", 19132).is_none());
    }

    #[test]
    fn java_lan_multicast_datagram_matches_official_format() {
        let msg = build_java_lan_announcement("BedrockDroid Mesh", 25565);
        assert_eq!(msg, "[MOTD]BedrockDroid Mesh[/MOTD][AD]25565[/AD]");
    }

    #[test]
    fn mesh_invite_validation_rejects_corrupt_b64_and_bad_lengths() {
        assert!(validate_invite_b64("!!!not-base64!!!").is_err());

        let bad_pubkey = MeshInvite {
            host_pubkey: B64.encode([1u8; 16]),
            psk: B64.encode([2u8; 32]),
            relay_url: String::new(),
            direct_addr: "127.0.0.1:19150".to_string(),
            wan_addr: String::new(),
            room_id: "sala-bad".to_string(),
        };
        assert!(validate_invite_b64(&bad_pubkey.encode_base64().unwrap()).is_err());

        let bad_psk = MeshInvite {
            host_pubkey: B64.encode([1u8; 32]),
            psk: B64.encode([2u8; 10]),
            relay_url: String::new(),
            direct_addr: "127.0.0.1:19150".to_string(),
            wan_addr: String::new(),
            room_id: "sala-bad".to_string(),
        };
        assert!(validate_invite_b64(&bad_psk.encode_base64().unwrap()).is_err());

        let bad_addr = MeshInvite {
            host_pubkey: B64.encode([1u8; 32]),
            psk: B64.encode([2u8; 32]),
            relay_url: String::new(),
            direct_addr: "not-a-socket-addr".to_string(),
            wan_addr: String::new(),
            room_id: "sala-bad".to_string(),
        };
        assert!(validate_invite_b64(&bad_addr.encode_base64().unwrap()).is_err());

        let valid = MeshInvite {
            host_pubkey: B64.encode([1u8; 32]),
            psk: B64.encode([2u8; 32]),
            relay_url: String::new(),
            direct_addr: "127.0.0.1:19150".to_string(),
            wan_addr: String::new(),
            room_id: "sala-ok".to_string(),
        };
        let parsed = validate_invite_b64(&valid.encode_base64().unwrap()).unwrap();
        assert_eq!(parsed.room_id, "sala-ok");
    }

    #[test]
    fn mesh_client_connects_to_host_and_rekeys_cleanly() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let host_kp = MeshKeypair::generate();
            let client_kp = MeshKeypair::generate();
            let psk = [0x5Au8; 32];
            let host_sock = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
            let host_addr = host_sock.local_addr().unwrap();
            let client_sock = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
            let cancel = CancellationToken::new();

            let host_cancel = cancel.clone();
            let host_sock_c = Arc::clone(&host_sock);
            let host_kp_c = host_kp.clone();
            tokio::spawn(async move {
                run_mesh_host(host_sock_c, host_kp_c, psk, 0, 0, host_cancel).await;
            });

            let mut s1 = perform_client_handshake(
                &client_sock,
                &client_kp,
                &host_kp.public,
                &psk,
                host_addr,
                &cancel,
            )
            .await
            .expect("primer handshake cliente");
            s1.msg_count = REKEY_MAX_MESSAGES;
            assert!(s1.needs_rekey());
            assert!(s1.encrypt_frame(b"stale").is_err());

            // Rekey limpio sin cerrar client_sock
            let mut s2 = perform_client_handshake(
                &client_sock,
                &client_kp,
                &host_kp.public,
                &psk,
                host_addr,
                &cancel,
            )
            .await
            .expect("rekey handshake cliente");
            assert!(!s2.needs_rekey());
            assert!(s2.encrypt_frame(b"fresh").is_ok());
            cancel.cancel();
        });
    }

    #[test]
    fn mesh_udp_multiplex_isolates_multiple_lan_console_clients() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let host_kp = MeshKeypair::generate();
            let client_kp = MeshKeypair::generate();
            let psk = [0x77u8; 32];

            // Echo server simulando el servidor Bedrock en Host
            let echo_srv = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
            let echo_port = echo_srv.local_addr().unwrap().port();
            let cancel = CancellationToken::new();
            let echo_cancel = cancel.clone();
            let echo_srv_c = Arc::clone(&echo_srv);
            tokio::spawn(async move {
                let mut buf = [0u8; 256];
                loop {
                    tokio::select! {
                        _ = echo_cancel.cancelled() => break,
                        r = echo_srv_c.recv_from(&mut buf) => {
                            if let Ok((n, src)) = r {
                                let _ = echo_srv_c.send_to(&buf[..n], src).await;
                            }
                        }
                    }
                }
            });

            let host_sock = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
            let host_addr = host_sock.local_addr().unwrap();
            tokio::spawn(run_mesh_host(
                host_sock,
                host_kp.clone(),
                psk,
                echo_port,
                0,
                cancel.clone(),
            ));

            let udp_proxy = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
            let proxy_addr = udp_proxy.local_addr().unwrap();
            let be_tcp = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let je_tcp = TcpListener::bind("127.0.0.1:0").await.unwrap();
            tokio::spawn(run_mesh_client(
                client_kp,
                host_kp.public,
                psk,
                host_addr,
                udp_proxy,
                be_tcp,
                je_tcp,
                cancel.clone(),
            ));

            tokio::time::sleep(Duration::from_millis(80)).await;

            // Dos consolas LAN distintas en paralelo
            let xbox = UdpSocket::bind("127.0.0.1:0").await.unwrap();
            let switch_c = UdpSocket::bind("127.0.0.1:0").await.unwrap();
            xbox.send_to(b"pkt-xbox", proxy_addr).await.unwrap();
            switch_c.send_to(b"pkt-switch", proxy_addr).await.unwrap();

            let mut bx = [0u8; 64];
            let mut bs = [0u8; 64];
            let (nx, _) = tokio::time::timeout(Duration::from_secs(2), xbox.recv_from(&mut bx))
                .await
                .unwrap()
                .unwrap();
            let (ns, _) = tokio::time::timeout(Duration::from_secs(2), switch_c.recv_from(&mut bs))
                .await
                .unwrap()
                .unwrap();

            assert_eq!(&bx[..nx], b"pkt-xbox");
            assert_eq!(&bs[..ns], b"pkt-switch");
            cancel.cancel();
        });
    }

    #[test]
    fn stun_xor_mapped_address_parser_extracts_public_ipv4_and_port() {
        let mut resp = vec![0u8; 32];
        resp[0] = 0x01;
        resp[1] = 0x01;
        resp[2..4].copy_from_slice(&12u16.to_be_bytes());
        resp[4..8].copy_from_slice(&STUN_MAGIC_COOKIE);
        resp[20..22].copy_from_slice(&0x0020u16.to_be_bytes());
        resp[22..24].copy_from_slice(&8u16.to_be_bytes());
        resp[25] = 0x01;
        let xport = 19150u16 ^ 0x2112;
        resp[26..28].copy_from_slice(&xport.to_be_bytes());
        let pub_ip = [203u8, 0, 113, 42];
        for i in 0..4 {
            resp[28 + i] = pub_ip[i] ^ STUN_MAGIC_COOKIE[i];
        }
        let parsed = parse_stun_mapped_addr(&resp).unwrap();
        assert_eq!(parsed, "203.0.113.42:19150".parse::<SocketAddr>().unwrap());
    }

    #[test]
    fn mesh_client_races_dead_lan_and_connects_via_wan_addr() {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let host_kp = MeshKeypair::generate();
            let client_kp = MeshKeypair::generate();
            let psk = [0x5Au8; 32];
            let cancel = CancellationToken::new();

            let host_sock = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
            let wan_addr = host_sock.local_addr().unwrap();
            tokio::spawn(run_mesh_host_with_relay(
                host_sock,
                host_kp.clone(),
                psk,
                0,
                0,
                None,
                cancel.clone(),
            ));

            let dead_lan: SocketAddr = "127.0.0.1:1".parse().unwrap();
            let client_sock = UdpSocket::bind("127.0.0.1:0").await.unwrap();
            let winner = perform_client_handshake_multi(
                &client_sock,
                &client_kp,
                &host_kp.public,
                &psk,
                &[(dead_lan, false), (wan_addr, false)],
                &cancel,
            )
            .await;
            let Some((_, matched_addr, used_relay)) = winner else {
                panic!("el cliente debió conectar por wan_addr aunque dead_lan no responda");
            };
            assert_eq!(matched_addr, wan_addr);
            assert!(!used_relay);
            cancel.cancel();
        });
    }

    #[test]
    fn embedded_nm2_relay_forwards_encrypted_handshake_between_host_and_client() {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let host_kp = MeshKeypair::generate();
            let client_kp = MeshKeypair::generate();
            let psk = [0x3Cu8; 32];
            let cancel = CancellationToken::new();

            // 1. Iniciar Relay UDP NM2 embebido en loopback
            let relay_sock = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
            let relay_addr = relay_sock.local_addr().unwrap();
            tokio::spawn(run_embedded_nm2_relay(relay_sock, cancel.clone()));

            // 2. Iniciar Host Mesh registrado en el Relay (sin conexión directa con el cliente)
            let host_sock = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
            let reg_pkt = encode_nm2_frame(&host_kp.public, &[]);
            host_sock.send_to(&reg_pkt, relay_addr).await.unwrap();
            tokio::spawn(run_mesh_host_with_relay(
                host_sock,
                host_kp.clone(),
                psk,
                0,
                0,
                Some(relay_addr),
                cancel.clone(),
            ));

            tokio::time::sleep(Duration::from_millis(80)).await;

            // 3. Cliente se conecta SOLO a través del Relay NM2 (use_nm2 = true)
            let client_sock = UdpSocket::bind("127.0.0.1:0").await.unwrap();
            let winner = perform_client_handshake_multi(
                &client_sock,
                &client_kp,
                &host_kp.public,
                &psk,
                &[(relay_addr, true)],
                &cancel,
            )
            .await;
            let Some((_, matched_addr, used_relay)) = winner else {
                panic!(
                    "el cliente debió completar el handshake Noise IKpsk2 a través del Relay NM2"
                );
            };
            assert_eq!(matched_addr, relay_addr);
            assert!(used_relay);
            cancel.cancel();
        });
    }
}
