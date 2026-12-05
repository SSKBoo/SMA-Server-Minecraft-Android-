use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use rand_core::OsRng;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::{SystemTime, UNIX_EPOCH};

pub const STUN_MAGIC_COOKIE: u32 = 0x2112_A442;
pub const STUN_BINDING_REQUEST: u16 = 0x0001;
pub const STUN_BINDING_RESPONSE: u16 = 0x0101;
pub const STUN_ATTR_MAPPED_ADDRESS: u16 = 0x0001;
pub const STUN_ATTR_XOR_MAPPED_ADDRESS: u16 = 0x0020;

pub const FEC_MAGIC: [u8; 6] = *b"RFFEC1";
pub const DISCO_MAX_SKEW_SECS: u64 = 120;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum NatReachability {
    #[default]
    Unknown,
    OpenDirect,
    FullConePunch,
    SymmetricRelayRequired,
}

/// Construye un datagrama STUN Binding Request RFC 5389 de 20 bytes.
pub fn build_stun_binding_request(tx_id: [u8; 12]) -> [u8; 20] {
    let mut pkt = [0u8; 20];
    pkt[0..2].copy_from_slice(&STUN_BINDING_REQUEST.to_be_bytes());
    pkt[2..4].copy_from_slice(&0u16.to_be_bytes());
    pkt[4..8].copy_from_slice(&STUN_MAGIC_COOKIE.to_be_bytes());
    pkt[8..20].copy_from_slice(&tx_id);
    pkt
}

/// Decodifica una respuesta STUN Binding Response (`XOR-MAPPED-ADDRESS` o `MAPPED-ADDRESS`) verificando `tx_id`.
pub fn parse_stun_binding_response(pkt: &[u8], expected_tx_id: &[u8; 12]) -> Option<SocketAddr> {
    if pkt.len() < 20 {
        return None;
    }
    let msg_type = u16::from_be_bytes([pkt[0], pkt[1]]);
    let msg_len = u16::from_be_bytes([pkt[2], pkt[3]]) as usize;
    let cookie = u32::from_be_bytes([pkt[4], pkt[5], pkt[6], pkt[7]]);
    if msg_type != STUN_BINDING_RESPONSE || cookie != STUN_MAGIC_COOKIE {
        return None;
    }
    if &pkt[8..20] != expected_tx_id || pkt.len() < 20 + msg_len {
        return None;
    }

    let mut pos = 20usize;
    let end = 20 + msg_len;
    while pos + 4 <= end {
        let attr_type = u16::from_be_bytes([pkt[pos], pkt[pos + 1]]);
        let attr_len = u16::from_be_bytes([pkt[pos + 2], pkt[pos + 3]]) as usize;
        pos += 4;
        if pos + attr_len > end {
            break;
        }
        let val = &pkt[pos..pos + attr_len];
        if attr_type == STUN_ATTR_XOR_MAPPED_ADDRESS && val.len() >= 8 {
            let family = val[1];
            let xport = u16::from_be_bytes([val[2], val[3]]) ^ ((STUN_MAGIC_COOKIE >> 16) as u16);
            if family == 0x01 && val.len() >= 8 {
                let raw_ip =
                    u32::from_be_bytes([val[4], val[5], val[6], val[7]]) ^ STUN_MAGIC_COOKIE;
                return Some(SocketAddr::new(IpAddr::V4(Ipv4Addr::from(raw_ip)), xport));
            } else if family == 0x02 && val.len() >= 20 {
                let mut mask = [0u8; 16];
                mask[0..4].copy_from_slice(&STUN_MAGIC_COOKIE.to_be_bytes());
                mask[4..16].copy_from_slice(expected_tx_id);
                let mut ip_bytes = [0u8; 16];
                for i in 0..16 {
                    ip_bytes[i] = val[4 + i] ^ mask[i];
                }
                return Some(SocketAddr::new(IpAddr::V6(Ipv6Addr::from(ip_bytes)), xport));
            }
        } else if attr_type == STUN_ATTR_MAPPED_ADDRESS && val.len() >= 8 && val[1] == 0x01 {
            let port = u16::from_be_bytes([val[2], val[3]]);
            let ip = Ipv4Addr::new(val[4], val[5], val[6], val[7]);
            return Some(SocketAddr::new(IpAddr::V4(ip), port));
        }
        let padded = (attr_len + 3) & !3;
        pos += padded;
    }
    None
}

/// Construye una respuesta STUN sintética (útil para testing offline o servidor STUN ligero embebido).
pub fn build_stun_binding_response(tx_id: [u8; 12], mapped: SocketAddr) -> Vec<u8> {
    let mut attr = Vec::new();
    match mapped {
        SocketAddr::V4(v4) => {
            attr.extend_from_slice(&STUN_ATTR_XOR_MAPPED_ADDRESS.to_be_bytes());
            attr.extend_from_slice(&8u16.to_be_bytes());
            attr.push(0);
            attr.push(0x01);
            let xport = v4.port() ^ ((STUN_MAGIC_COOKIE >> 16) as u16);
            attr.extend_from_slice(&xport.to_be_bytes());
            let xip = u32::from(*v4.ip()) ^ STUN_MAGIC_COOKIE;
            attr.extend_from_slice(&xip.to_be_bytes());
        }
        SocketAddr::V6(v6) => {
            attr.extend_from_slice(&STUN_ATTR_XOR_MAPPED_ADDRESS.to_be_bytes());
            attr.extend_from_slice(&20u16.to_be_bytes());
            attr.push(0);
            attr.push(0x02);
            let xport = v6.port() ^ ((STUN_MAGIC_COOKIE >> 16) as u16);
            attr.extend_from_slice(&xport.to_be_bytes());
            let mut mask = [0u8; 16];
            mask[0..4].copy_from_slice(&STUN_MAGIC_COOKIE.to_be_bytes());
            mask[4..16].copy_from_slice(&tx_id);
            let octs = v6.ip().octets();
            for i in 0..16 {
                attr.push(octs[i] ^ mask[i]);
            }
        }
    }
    let mut out = Vec::with_capacity(20 + attr.len());
    out.extend_from_slice(&STUN_BINDING_RESPONSE.to_be_bytes());
    out.extend_from_slice(&(attr.len() as u16).to_be_bytes());
    out.extend_from_slice(&STUN_MAGIC_COOKIE.to_be_bytes());
    out.extend_from_slice(&tx_id);
    out.extend_from_slice(&attr);
    out
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DiscoBeacon {
    pub node_id: String,
    pub world_id: String,
    pub pubkey_ed25519: [u8; 32],
    pub candidates: Vec<String>,
    pub helper_role: HelperRole,
    pub timestamp_secs: u64,
    pub signature: Vec<u8>,
}

impl DiscoBeacon {
    fn canonical_payload(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"BDR-DISCO-V1|");
        out.extend_from_slice(self.node_id.as_bytes());
        out.push(b'|');
        out.extend_from_slice(self.world_id.as_bytes());
        out.push(b'|');
        out.extend_from_slice(&self.pubkey_ed25519);
        out.push(b'|');
        out.extend_from_slice(&self.timestamp_secs.to_le_bytes());
        out.push(b'|');
        out.push(self.helper_role as u8);
        for c in &self.candidates {
            out.push(b',');
            out.extend_from_slice(c.as_bytes());
        }
        out
    }
}

pub fn generate_ed25519_identity() -> SigningKey {
    SigningKey::generate(&mut OsRng)
}

pub fn sign_disco(
    signing_key: &SigningKey,
    node_id: &str,
    world_id: &str,
    candidates: Vec<String>,
    helper_role: HelperRole,
    now_secs: u64,
) -> DiscoBeacon {
    let mut beacon = DiscoBeacon {
        node_id: node_id.to_string(),
        world_id: world_id.to_string(),
        pubkey_ed25519: signing_key.verifying_key().to_bytes(),
        candidates,
        helper_role,
        timestamp_secs: now_secs,
        signature: Vec::new(),
    };
    let sig: Signature = signing_key.sign(&beacon.canonical_payload());
    beacon.signature = sig.to_bytes().to_vec();
    beacon
}

/// Verifica firma Ed25519 de descubrimiento (`verify_disco`) + ventana anti-replay de reloj (`DISCO_MAX_SKEW_SECS`).
pub fn verify_disco(beacon: &DiscoBeacon, now_secs: u64) -> Result<(), String> {
    let diff = now_secs.abs_diff(beacon.timestamp_secs);
    if diff > DISCO_MAX_SKEW_SECS {
        return Err(format!("disco expirado (skew={}s)", diff));
    }
    let vk = VerifyingKey::from_bytes(&beacon.pubkey_ed25519)
        .map_err(|_| "pubkey Ed25519 inválida".to_string())?;
    let sig_arr: [u8; 64] = beacon
        .signature
        .as_slice()
        .try_into()
        .map_err(|_| "firma Ed25519 debe medir 64 bytes".to_string())?;
    let sig = Signature::from_bytes(&sig_arr);
    vk.verify_strict(&beacon.canonical_payload(), &sig)
        .map_err(|_| "firma Ed25519 inválida en verify_disco".to_string())
}

/// Codificador/decodificador FEC XOR sobre UDP (`group_size` paquetes de datos + 1 shard XOR de paridad).
#[derive(Debug, Clone)]
pub struct FecXorPacket {
    pub group_id: u32,
    pub index: u8,
    pub data_shards: u8,
    pub orig_len: u16,
    pub is_parity: bool,
    pub payload: Vec<u8>,
}

impl FecXorPacket {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(14 + self.payload.len());
        out.extend_from_slice(&FEC_MAGIC);
        out.extend_from_slice(&self.group_id.to_le_bytes());
        out.push(self.index);
        out.push(self.data_shards);
        out.extend_from_slice(&self.orig_len.to_le_bytes());
        out.push(if self.is_parity { 1 } else { 0 });
        out.extend_from_slice(&self.payload);
        out
    }

    pub fn decode(raw: &[u8]) -> Option<Self> {
        if raw.len() < 15 || raw[0..6] != FEC_MAGIC {
            return None;
        }
        Some(Self {
            group_id: u32::from_le_bytes(raw[6..10].try_into().ok()?),
            index: raw[10],
            data_shards: raw[11],
            orig_len: u16::from_le_bytes([raw[12], raw[13]]),
            is_parity: raw[14] != 0,
            payload: raw[15..].to_vec(),
        })
    }
}

pub fn encode_fec_xor_group(group_id: u32, packets: &[&[u8]]) -> Vec<FecXorPacket> {
    if packets.is_empty() {
        return Vec::new();
    }
    let data_shards = packets.len().min(250) as u8;
    let max_len = packets[..data_shards as usize]
        .iter()
        .map(|p| p.len())
        .max()
        .unwrap_or(0);
    let mut parity = vec![0u8; 2 + max_len];
    let mut out = Vec::with_capacity(data_shards as usize + 1);

    for (idx, pkt) in packets.iter().take(data_shards as usize).enumerate() {
        let orig_len = pkt.len() as u16;
        let len_bytes = orig_len.to_le_bytes();
        parity[0] ^= len_bytes[0];
        parity[1] ^= len_bytes[1];
        for (i, &b) in pkt.iter().enumerate() {
            parity[2 + i] ^= b;
        }
        out.push(FecXorPacket {
            group_id,
            index: idx as u8,
            data_shards,
            orig_len,
            is_parity: false,
            payload: pkt.to_vec(),
        });
    }

    out.push(FecXorPacket {
        group_id,
        index: data_shards,
        data_shards,
        orig_len: max_len as u16,
        is_parity: true,
        payload: parity,
    });
    out
}

#[derive(Default)]
pub struct FecXorDecoder {
    groups: HashMap<u32, (u8, HashMap<u8, (u16, Vec<u8>)>, Option<Vec<u8>>)>,
}

impl FecXorDecoder {
    pub fn push(&mut self, pkt: FecXorPacket) -> Option<Vec<Vec<u8>>> {
        if pkt.data_shards == 0 {
            return None;
        }
        let k = pkt.data_shards;
        let entry = self
            .groups
            .entry(pkt.group_id)
            .or_insert_with(|| (k, HashMap::new(), None));
        if pkt.is_parity {
            entry.2 = Some(pkt.payload);
        } else if pkt.index < k {
            entry.1.insert(pkt.index, (pkt.orig_len, pkt.payload));
        }

        let complete_no_fec = entry.1.len() == k as usize;
        let recoverable_with_fec = entry.1.len() + 1 == k as usize && entry.2.is_some();
        if !complete_no_fec && !recoverable_with_fec {
            return None;
        }

        let (_, mut shards, parity_opt) = self.groups.remove(&pkt.group_id)?;
        if !complete_no_fec {
            let parity = parity_opt?;
            let missing_idx = (0..k).find(|i| !shards.contains_key(i))?;
            let mut rec_len_bytes = [
                parity.first().copied().unwrap_or(0),
                parity.get(1).copied().unwrap_or(0),
            ];
            let payload_cap = parity.len().saturating_sub(2);
            let mut rec_payload = vec![0u8; payload_cap];
            rec_payload.copy_from_slice(&parity[2..2 + payload_cap]);

            for (orig_len, data) in shards.values() {
                let lb = orig_len.to_le_bytes();
                rec_len_bytes[0] ^= lb[0];
                rec_len_bytes[1] ^= lb[1];
                for (i, &b) in data.iter().enumerate() {
                    if i < rec_payload.len() {
                        rec_payload[i] ^= b;
                    }
                }
            }
            let rec_len = (u16::from_le_bytes(rec_len_bytes) as usize).min(rec_payload.len());
            rec_payload.truncate(rec_len);
            shards.insert(missing_idx, (rec_len as u16, rec_payload));
        }

        let mut ordered = Vec::with_capacity(k as usize);
        for i in 0..k {
            if let Some((_, d)) = shards.remove(&i) {
                ordered.push(d);
            }
        }
        Some(ordered)
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum HelperRole {
    #[default]
    None,
    ChunkHelper,
    RelayHelper,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostWorldPolicy {
    pub require_signed_disco: bool,
    pub allow_remote_helpers: bool,
    pub max_remote_peers: usize,
    pub per_peer_kbps_quota: u32,
    pub whitelist_pubkeys: HashSet<[u8; 32]>,
    pub banned_pubkeys: HashSet<[u8; 32]>,
}

impl Default for HostWorldPolicy {
    fn default() -> Self {
        Self {
            require_signed_disco: true,
            allow_remote_helpers: true,
            max_remote_peers: 16,
            per_peer_kbps_quota: 2048,
            whitelist_pubkeys: HashSet::new(),
            banned_pubkeys: HashSet::new(),
        }
    }
}

impl HostWorldPolicy {
    pub fn evaluate_join(
        &self,
        beacon: &DiscoBeacon,
        current_peers: usize,
        now_secs: u64,
    ) -> Result<(), String> {
        if self.banned_pubkeys.contains(&beacon.pubkey_ed25519) {
            return Err("peer bloqueado por HostWorldPolicy".to_string());
        }
        if !self.whitelist_pubkeys.is_empty()
            && !self.whitelist_pubkeys.contains(&beacon.pubkey_ed25519)
        {
            return Err("peer no está en whitelist de HostWorldPolicy".to_string());
        }
        if current_peers >= self.max_remote_peers {
            return Err("cupo máximo de peers remotos alcanzado".to_string());
        }
        if beacon.helper_role != HelperRole::None && !self.allow_remote_helpers {
            return Err("nodos ayudantes deshabilitados por HostWorldPolicy".to_string());
        }
        if self.require_signed_disco {
            verify_disco(beacon, now_secs)?;
        }
        Ok(())
    }

    pub fn ban_pubkey(&mut self, pubkey: [u8; 32]) {
        self.banned_pubkeys.insert(pubkey);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DelegatedChunkResult {
    pub cx: i32,
    pub cz: i32,
    pub payload: Vec<u8>,
    pub blake3_hex: String,
    pub helper_node_id: String,
}

impl DelegatedChunkResult {
    pub fn build(cx: i32, cz: i32, payload: Vec<u8>, helper_node_id: &str) -> Self {
        let blake3_hex = blake3::hash(&payload).to_hex().to_string();
        Self {
            cx,
            cz,
            payload,
            blake3_hex,
            helper_node_id: helper_node_id.to_string(),
        }
    }

    pub fn verify_digest(&self) -> bool {
        blake3::hash(&self.payload).to_hex().as_str() == self.blake3_hex
    }
}

pub fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stun_binding_ed25519_verify_disco_fec_and_policy_work() {
        // STUN request/response XOR-MAPPED-ADDRESS
        let tx = [0x12u8; 12];
        let req = build_stun_binding_request(tx);
        assert_eq!(req.len(), 20);
        let mapped: SocketAddr = "198.51.100.42:49152".parse().unwrap();
        let resp = build_stun_binding_response(tx, mapped);
        assert_eq!(parse_stun_binding_response(&resp, &tx), Some(mapped));

        // Ed25519 verify_disco + HostWorldPolicy
        let sk = generate_ed25519_identity();
        let now = 1_750_000_000u64;
        let beacon = sign_disco(
            &sk,
            "helper-1",
            "exp_world",
            vec!["198.51.100.42:49152".to_string()],
            HelperRole::ChunkHelper,
            now,
        );
        assert!(verify_disco(&beacon, now + 5).is_ok());
        assert!(verify_disco(&beacon, now + 500).is_err());

        let mut policy = HostWorldPolicy::default();
        assert!(policy.evaluate_join(&beacon, 0, now + 5).is_ok());
        policy.ban_pubkey(beacon.pubkey_ed25519);
        assert!(policy.evaluate_join(&beacon, 0, now + 5).is_err());

        // FEC XOR recupera 1 paquete perdido del grupo de 4
        let pkts: [&[u8]; 4] = [b"chunk-0", b"chunk-111", b"chunk-22", b"chunk-3333"];
        let shards = encode_fec_xor_group(99, &pkts);
        assert_eq!(shards.len(), 5);
        let mut dec = FecXorDecoder::default();
        assert!(dec.push(shards[0].clone()).is_none());
        assert!(dec.push(shards[2].clone()).is_none()); // saltamos shard 1
        assert!(dec.push(shards[3].clone()).is_none());
        let recovered = dec
            .push(shards[4].clone())
            .expect("fec recovers missing #1");
        assert_eq!(recovered[0], pkts[0]);
        assert_eq!(recovered[1], pkts[1]);
        assert_eq!(recovered[2], pkts[2]);
        assert_eq!(recovered[3], pkts[3]);

        // Delegated ChunkHelper integrity
        let dc = DelegatedChunkResult::build(3, -2, vec![1, 2, 3, 4], "helper-1");
        assert!(dc.verify_digest());
    }
}
