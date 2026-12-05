use aes::cipher::{BlockEncrypt, KeyInit};
use rsa::pkcs8::EncodePublicKey;
use rsa::{Pkcs1v15Encrypt, RsaPrivateKey, RsaPublicKey};
use serde_json::json;
use sha1::{Digest, Sha1};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Mutex, OnceLock};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};

pub const JAVA_PROTOCOL_VERSION: i32 = 769; // Minecraft Java 1.21.4
pub const JAVA_VERSION_NAME: &str = "1.21.4";
pub const MAX_JAVA_PACKET_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_JAVA_STRING_BYTES: usize = 32767 * 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JavaConnState {
    Handshaking = 0,
    Status = 1,
    Login = 2,
    Configuration = 3,
    Play = 4,
}

#[derive(Debug, Clone)]
pub struct JavaPlayerInfo {
    pub entity_id: i32,
    pub username: String,
    pub uuid: [u8; 16],
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

static JAVA_PLAYERS: OnceLock<Mutex<HashMap<SocketAddr, JavaPlayerInfo>>> = OnceLock::new();

pub fn java_players() -> &'static Mutex<HashMap<SocketAddr, JavaPlayerInfo>> {
    JAVA_PLAYERS.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn java_online_count() -> usize {
    java_players().lock().map(|m| m.len()).unwrap_or(0)
}

/// Codifica un `VarInt` (1..=5 bytes).
pub fn write_varint(mut value: i32, out: &mut Vec<u8>) {
    let mut u = value as u32;
    loop {
        if (u & !0x7f) == 0 {
            out.push(u as u8);
            return;
        }
        out.push(((u & 0x7f) | 0x80) as u8);
        u >>= 7;
        let _ = &mut value;
    }
}

/// Decodifica un `VarInt` desde slice; falla cerrado si excede 5 bytes o falta longitud.
pub fn read_varint(buf: &[u8], pos: &mut usize) -> Result<i32, &'static str> {
    let mut num_read = 0usize;
    let mut result = 0u32;
    loop {
        if num_read >= 5 {
            return Err("VarInt excede 5 bytes");
        }
        let byte = *buf.get(*pos).ok_or("EOF leyendo VarInt")?;
        *pos += 1;
        let value = u32::from(byte & 0x7f);
        result |= value << (7 * num_read);
        num_read += 1;
        if (byte & 0x80) == 0 {
            return Ok(result as i32);
        }
    }
}

pub async fn async_read_varint<R: AsyncRead + Unpin>(reader: &mut R) -> Result<i32, String> {
    let mut num_read = 0usize;
    let mut result = 0u32;
    loop {
        if num_read >= 5 {
            return Err("VarInt excede 5 bytes".to_string());
        }
        let mut b = [0u8; 1];
        reader
            .read_exact(&mut b)
            .await
            .map_err(|e| format!("EOF/IO leyendo VarInt: {}", e))?;
        let byte = b[0];
        result |= u32::from(byte & 0x7f) << (7 * num_read);
        num_read += 1;
        if (byte & 0x80) == 0 {
            return Ok(result as i32);
        }
    }
}

pub fn write_string(s: &str, out: &mut Vec<u8>) {
    write_varint(s.len() as i32, out);
    out.extend_from_slice(s.as_bytes());
}

pub fn read_string(buf: &[u8], pos: &mut usize, max_bytes: usize) -> Result<String, &'static str> {
    let len = read_varint(buf, pos)?;
    if len < 0 {
        return Err("longitud de string negativa");
    }
    let ulen = len as usize;
    if ulen > max_bytes.min(MAX_JAVA_STRING_BYTES) {
        return Err("string excede límite máximo");
    }
    let slice = buf
        .get(*pos..*pos + ulen)
        .ok_or("EOF leyendo string Java")?;
    *pos += ulen;
    std::str::from_utf8(slice)
        .map(str::to_string)
        .map_err(|_| "UTF-8 inválido en string Java")
}

pub fn read_i16_be(buf: &[u8], pos: &mut usize) -> Result<i16, &'static str> {
    let slice = buf.get(*pos..*pos + 2).ok_or("EOF leyendo i16")?;
    *pos += 2;
    Ok(i16::from_be_bytes([slice[0], slice[1]]))
}

pub fn read_u16_be(buf: &[u8], pos: &mut usize) -> Result<u16, &'static str> {
    let slice = buf.get(*pos..*pos + 2).ok_or("EOF leyendo u16")?;
    *pos += 2;
    Ok(u16::from_be_bytes([slice[0], slice[1]]))
}

pub fn read_i64_be(buf: &[u8], pos: &mut usize) -> Result<i64, &'static str> {
    let slice = buf.get(*pos..*pos + 8).ok_or("EOF leyendo i64")?;
    *pos += 8;
    Ok(i64::from_be_bytes(
        slice.try_into().map_err(|_| "slice i64")?,
    ))
}

pub fn read_f64_be(buf: &[u8], pos: &mut usize) -> Result<f64, &'static str> {
    let slice = buf.get(*pos..*pos + 8).ok_or("EOF leyendo f64")?;
    *pos += 8;
    Ok(f64::from_be_bytes(
        slice.try_into().map_err(|_| "slice f64")?,
    ))
}

/// Desempaqueta una posición Java 1.21.4 (`i64`: X 26 bits | Z 26 bits | Y 12 bits).
pub fn unpack_java_block_pos(packed: i64) -> (i32, i32, i32) {
    let ux = ((packed >> 38) & 0x3FF_FFFF) as i32;
    let x = if (ux & 0x200_0000) != 0 {
        ux | !0x3FF_FFFF
    } else {
        ux
    };
    let uz = ((packed >> 12) & 0x3FF_FFFF) as i32;
    let z = if (uz & 0x200_0000) != 0 {
        uz | !0x3FF_FFFF
    } else {
        uz
    };
    let uy = (packed & 0xFFF) as i32;
    let y = if (uy & 0x800) != 0 { uy | !0xFFF } else { uy };
    (x, y, z)
}

/// Cifrador de flujo AES-128-CFB8 estándar de Minecraft Java Edition (`key = iv = shared_secret`).
#[derive(Clone)]
pub struct Aes128Cfb8Cipher {
    cipher: aes::Aes128,
    iv: [u8; 16],
}

impl Aes128Cfb8Cipher {
    pub fn new(shared_secret: [u8; 16]) -> Self {
        let cipher = aes::Aes128::new(&shared_secret.into());
        Self {
            cipher,
            iv: shared_secret,
        }
    }

    pub fn encrypt_in_place(&mut self, data: &mut [u8]) {
        for byte in data.iter_mut() {
            let mut block = self.iv.into();
            self.cipher.encrypt_block(&mut block);
            let cipher_byte = *byte ^ block[0];
            self.iv.copy_within(1..16, 0);
            self.iv[15] = cipher_byte;
            *byte = cipher_byte;
        }
    }

    pub fn decrypt_in_place(&mut self, data: &mut [u8]) {
        for byte in data.iter_mut() {
            let cipher_byte = *byte;
            let mut block = self.iv.into();
            self.cipher.encrypt_block(&mut block);
            *byte = cipher_byte ^ block[0];
            self.iv.copy_within(1..16, 0);
            self.iv[15] = cipher_byte;
        }
    }
}

struct JavaRsaKeyMaterial {
    private_key: RsaPrivateKey,
    public_key_der: Vec<u8>,
}

static JAVA_RSA_KEYPAIR: OnceLock<JavaRsaKeyMaterial> = OnceLock::new();

fn java_rsa_keypair() -> Result<&'static JavaRsaKeyMaterial, String> {
    if let Some(km) = JAVA_RSA_KEYPAIR.get() {
        return Ok(km);
    }
    let mut rng = rand_core::OsRng;
    let private_key = RsaPrivateKey::new(&mut rng, 1024)
        .map_err(|e| format!("Error generando par RSA-1024 Java: {}", e))?;
    let public_key = RsaPublicKey::from(&private_key);
    let spki = public_key
        .to_public_key_der()
        .map_err(|e| format!("Error codificando SPKI RSA-1024 Java: {}", e))?;
    let mat = JavaRsaKeyMaterial {
        private_key,
        public_key_der: spki.as_bytes().to_vec(),
    };
    let _ = JAVA_RSA_KEYPAIR.set(mat);
    JAVA_RSA_KEYPAIR
        .get()
        .ok_or_else(|| "No se pudo inicializar JAVA_RSA_KEYPAIR".to_string())
}

pub fn java_server_rsa_public_der() -> Result<Vec<u8>, String> {
    Ok(java_rsa_keypair()?.public_key_der.clone())
}

pub fn decrypt_java_rsa_pkcs1v15(
    priv_key: &RsaPrivateKey,
    ciphertext: &[u8],
) -> Result<Vec<u8>, String> {
    priv_key
        .decrypt(Pkcs1v15Encrypt, ciphertext)
        .map_err(|e| format!("Descifrado RSA PKCS1v15 fallido: {}", e))
}

struct JavaStream {
    stream: tokio::net::TcpStream,
    enc: Option<Aes128Cfb8Cipher>,
    dec: Option<Aes128Cfb8Cipher>,
}

impl JavaStream {
    fn new(stream: tokio::net::TcpStream) -> Self {
        Self {
            stream,
            enc: None,
            dec: None,
        }
    }

    fn enable_encryption(&mut self, shared_secret: [u8; 16]) {
        self.enc = Some(Aes128Cfb8Cipher::new(shared_secret));
        self.dec = Some(Aes128Cfb8Cipher::new(shared_secret));
    }

    async fn read_exact_decrypted(&mut self, buf: &mut [u8]) -> Result<(), String> {
        self.stream
            .read_exact(buf)
            .await
            .map_err(|e| format!("EOF/IO Java: {}", e))?;
        if let Some(ref mut dec) = self.dec {
            dec.decrypt_in_place(buf);
        }
        Ok(())
    }

    async fn read_varint(&mut self) -> Result<i32, String> {
        let mut num_read = 0usize;
        let mut result = 0u32;
        loop {
            if num_read >= 5 {
                return Err("VarInt excede 5 bytes".to_string());
            }
            let mut b = [0u8; 1];
            self.read_exact_decrypted(&mut b).await?;
            let byte = b[0];
            result |= u32::from(byte & 0x7f) << (7 * num_read);
            num_read += 1;
            if (byte & 0x80) == 0 {
                return Ok(result as i32);
            }
        }
    }

    async fn read_packet(&mut self) -> Result<(i32, Vec<u8>), String> {
        let len = self.read_varint().await?;
        if len <= 0 || (len as usize) > MAX_JAVA_PACKET_BYTES {
            return Err(format!("tamaño de paquete Java fuera de rango: {}", len));
        }
        let mut buf = vec![0u8; len as usize];
        self.read_exact_decrypted(&mut buf).await?;
        let mut pos = 0usize;
        let packet_id = read_varint(&buf, &mut pos).map_err(str::to_string)?;
        Ok((packet_id, buf[pos..].to_vec()))
    }

    async fn write_packet_bytes(&mut self, raw: &[u8]) -> Result<(), std::io::Error> {
        if let Some(ref mut enc) = self.enc {
            let mut encrypted = raw.to_vec();
            enc.encrypt_in_place(&mut encrypted);
            self.stream.write_all(&encrypted).await
        } else {
            self.stream.write_all(raw).await
        }
    }
}

pub fn encode_packet(packet_id: i32, payload: &[u8]) -> Vec<u8> {
    let mut id_and_body = Vec::with_capacity(5 + payload.len());
    write_varint(packet_id, &mut id_and_body);
    id_and_body.extend_from_slice(payload);

    let mut frame = Vec::with_capacity(5 + id_and_body.len());
    write_varint(id_and_body.len() as i32, &mut frame);
    frame.extend_from_slice(&id_and_body);
    frame
}

pub async fn read_packet<R: AsyncRead + Unpin>(reader: &mut R) -> Result<(i32, Vec<u8>), String> {
    let len = async_read_varint(reader).await?;
    if len <= 0 || (len as usize) > MAX_JAVA_PACKET_BYTES {
        return Err(format!("tamaño de paquete Java fuera de rango: {}", len));
    }
    let mut buf = vec![0u8; len as usize];
    reader
        .read_exact(&mut buf)
        .await
        .map_err(|e| format!("error leyendo payload Java: {}", e))?;
    let mut pos = 0usize;
    let packet_id = read_varint(&buf, &mut pos).map_err(str::to_string)?;
    Ok((packet_id, buf[pos..].to_vec()))
}

/// Genera un UUID v3 determinista para modo offline (`OfflinePlayer:<username>`).
pub fn offline_uuid_v3(username: &str) -> [u8; 16] {
    let input = format!("OfflinePlayer:{}", username);
    let mut h1: u64 = 0xcbf2_9ce4_8422_2325;
    let mut h2: u64 = 0x8422_2325_cbf2_9ce4;
    for &b in input.as_bytes() {
        h1 ^= u64::from(b);
        h1 = h1.wrapping_mul(0x0000_0100_0000_01b3);
        h2 = h2.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ u64::from(b);
    }
    let mut uuid = [0u8; 16];
    uuid[0..8].copy_from_slice(&h1.to_be_bytes());
    uuid[8..16].copy_from_slice(&h2.to_be_bytes());
    uuid[6] = (uuid[6] & 0x0f) | 0x30; // version 3
    uuid[8] = (uuid[8] & 0x3f) | 0x80; // variant RFC 4122
    uuid
}

pub fn build_status_response_packet(
    motd: &str,
    max_players: usize,
    online_players: usize,
) -> Vec<u8> {
    let status_json = json!({
        "version": {
            "name": JAVA_VERSION_NAME,
            "protocol": JAVA_PROTOCOL_VERSION
        },
        "players": {
            "max": max_players,
            "online": online_players,
            "sample": []
        },
        "description": {
            "text": motd
        }
    })
    .to_string();
    let mut payload = Vec::with_capacity(status_json.len() + 8);
    write_string(&status_json, &mut payload);
    encode_packet(0x00, &payload)
}

pub fn build_pong_packet(ping_payload: i64) -> Vec<u8> {
    encode_packet(0x01, &ping_payload.to_be_bytes())
}

pub fn build_login_finished_packet(uuid: &[u8; 16], username: &str) -> Vec<u8> {
    let mut payload = Vec::with_capacity(32 + username.len());
    payload.extend_from_slice(uuid);
    write_string(username, &mut payload);
    write_varint(0, &mut payload); // properties count = 0
    encode_packet(0x02, &payload)
}

pub fn build_brand_custom_payload_packet(brand: &str) -> Vec<u8> {
    let mut payload = Vec::with_capacity(32 + brand.len());
    write_string("minecraft:brand", &mut payload);
    write_string(brand, &mut payload);
    encode_packet(0x01, &payload)
}

pub fn build_finish_configuration_packet() -> Vec<u8> {
    encode_packet(0x03, &[])
}

fn push_nbt_be_str(out: &mut Vec<u8>, s: &str) {
    let b = s.as_bytes();
    out.extend_from_slice(&(b.len() as u16).to_be_bytes());
    out.extend_from_slice(b);
}

fn push_nbt_be_byte(out: &mut Vec<u8>, name: &str, v: i8) {
    out.push(0x01);
    push_nbt_be_str(out, name);
    out.push(v as u8);
}

fn push_nbt_be_int(out: &mut Vec<u8>, name: &str, v: i32) {
    out.push(0x03);
    push_nbt_be_str(out, name);
    out.extend_from_slice(&v.to_be_bytes());
}

fn push_nbt_be_float(out: &mut Vec<u8>, name: &str, v: f32) {
    out.push(0x05);
    push_nbt_be_str(out, name);
    out.extend_from_slice(&v.to_be_bytes());
}

fn push_nbt_be_double(out: &mut Vec<u8>, name: &str, v: f64) {
    out.push(0x06);
    push_nbt_be_str(out, name);
    out.extend_from_slice(&v.to_be_bytes());
}

fn push_nbt_be_string(out: &mut Vec<u8>, name: &str, v: &str) {
    out.push(0x08);
    push_nbt_be_str(out, name);
    push_nbt_be_str(out, v);
}

pub fn build_known_packs_packet() -> Vec<u8> {
    let mut p = Vec::with_capacity(48);
    write_varint(1, &mut p);
    write_string("minecraft", &mut p);
    write_string("core", &mut p);
    write_string(JAVA_VERSION_NAME, &mut p);
    encode_packet(0x0e, &p)
}

fn build_registry_packet(registry_id: &str, entries: &[(&str, Option<&[u8]>)]) -> Vec<u8> {
    let mut p = Vec::with_capacity(256);
    write_string(registry_id, &mut p);
    write_varint(entries.len() as i32, &mut p);
    for &(entry_id, nbt_opt) in entries {
        write_string(entry_id, &mut p);
        match nbt_opt {
            Some(nbt) => {
                p.push(1);
                p.extend_from_slice(nbt);
            }
            None => p.push(0),
        }
    }
    encode_packet(0x07, &p)
}

/// Construye los paquetes `RegistryData (0x07)` mínimos requeridos por Minecraft Java 1.21.4 (769).
pub fn build_registry_data_packets() -> Vec<Vec<u8>> {
    // 1. minecraft:dimension_type -> minecraft:overworld
    let mut dim_nbt = Vec::with_capacity(256);
    dim_nbt.push(0x0a); // network root compound (nameless)
    push_nbt_be_byte(&mut dim_nbt, "ultrawarm", 0);
    push_nbt_be_byte(&mut dim_nbt, "natural", 1);
    push_nbt_be_double(&mut dim_nbt, "coordinate_scale", 1.0);
    push_nbt_be_byte(&mut dim_nbt, "has_skylight", 1);
    push_nbt_be_byte(&mut dim_nbt, "has_ceiling", 0);
    push_nbt_be_float(&mut dim_nbt, "ambient_light", 0.0);
    push_nbt_be_byte(&mut dim_nbt, "piglin_safe", 0);
    push_nbt_be_byte(&mut dim_nbt, "bed_works", 1);
    push_nbt_be_byte(&mut dim_nbt, "respawn_anchor_works", 0);
    push_nbt_be_byte(&mut dim_nbt, "has_raids", 1);
    push_nbt_be_int(&mut dim_nbt, "logical_height", 384);
    push_nbt_be_int(&mut dim_nbt, "min_y", -64);
    push_nbt_be_int(&mut dim_nbt, "height", 384);
    push_nbt_be_string(
        &mut dim_nbt,
        "infiniburn",
        "#minecraft:infiniburn_overworld",
    );
    push_nbt_be_string(&mut dim_nbt, "effects", "minecraft:overworld");
    push_nbt_be_int(&mut dim_nbt, "monster_spawn_light_level", 0);
    push_nbt_be_int(&mut dim_nbt, "monster_spawn_block_light_limit", 0);
    dim_nbt.push(0x00);

    // 2. minecraft:worldgen/biome -> minecraft:plains
    let mut biome_nbt = Vec::with_capacity(192);
    biome_nbt.push(0x0a);
    push_nbt_be_byte(&mut biome_nbt, "has_precipitation", 1);
    push_nbt_be_float(&mut biome_nbt, "temperature", 0.8);
    push_nbt_be_float(&mut biome_nbt, "downfall", 0.4);
    biome_nbt.push(0x0a);
    push_nbt_be_str(&mut biome_nbt, "effects");
    push_nbt_be_int(&mut biome_nbt, "sky_color", 7_907_327);
    push_nbt_be_int(&mut biome_nbt, "water_fog_color", 329_011);
    push_nbt_be_int(&mut biome_nbt, "fog_color", 12_638_463);
    push_nbt_be_int(&mut biome_nbt, "water_color", 4_159_204);
    biome_nbt.push(0x00); // end effects
    biome_nbt.push(0x00); // end biome

    // 3. minecraft:damage_type -> entradas base
    let mut dmg_nbt = Vec::with_capacity(64);
    dmg_nbt.push(0x0a);
    push_nbt_be_string(&mut dmg_nbt, "message_id", "generic");
    push_nbt_be_float(&mut dmg_nbt, "exhaustion", 0.1);
    push_nbt_be_string(&mut dmg_nbt, "scaling", "when_caused_by_living_non_player");
    dmg_nbt.push(0x00);

    // 4. minecraft:painting_variant -> minecraft:kebab
    let mut paint_nbt = Vec::with_capacity(64);
    paint_nbt.push(0x0a);
    push_nbt_be_string(&mut paint_nbt, "asset_id", "minecraft:kebab");
    push_nbt_be_int(&mut paint_nbt, "height", 1);
    push_nbt_be_int(&mut paint_nbt, "width", 1);
    paint_nbt.push(0x00);

    // 5. minecraft:wolf_variant -> minecraft:pale
    let mut wolf_nbt = Vec::with_capacity(128);
    wolf_nbt.push(0x0a);
    push_nbt_be_string(&mut wolf_nbt, "wild_texture", "minecraft:entity/wolf/wolf");
    push_nbt_be_string(
        &mut wolf_nbt,
        "tame_texture",
        "minecraft:entity/wolf/wolf_tame",
    );
    push_nbt_be_string(
        &mut wolf_nbt,
        "angry_texture",
        "minecraft:entity/wolf/wolf_angry",
    );
    push_nbt_be_string(&mut wolf_nbt, "biomes", "minecraft:plains");
    wolf_nbt.push(0x00);

    vec![
        build_registry_packet(
            "minecraft:dimension_type",
            &[("minecraft:overworld", Some(&dim_nbt))],
        ),
        build_registry_packet(
            "minecraft:worldgen/biome",
            &[("minecraft:plains", Some(&biome_nbt))],
        ),
        build_registry_packet(
            "minecraft:damage_type",
            &[
                ("minecraft:generic", Some(&dmg_nbt)),
                ("minecraft:fall", Some(&dmg_nbt)),
                ("minecraft:out_of_world", Some(&dmg_nbt)),
                ("minecraft:mob_attack", Some(&dmg_nbt)),
                ("minecraft:player_attack", Some(&dmg_nbt)),
            ],
        ),
        build_registry_packet(
            "minecraft:painting_variant",
            &[("minecraft:kebab", Some(&paint_nbt))],
        ),
        build_registry_packet(
            "minecraft:wolf_variant",
            &[("minecraft:pale", Some(&wolf_nbt))],
        ),
    ]
}

pub fn build_game_event_packet(event: u8, value: f32) -> Vec<u8> {
    let mut p = Vec::with_capacity(5);
    p.push(event);
    p.extend_from_slice(&value.to_be_bytes());
    encode_packet(0x23, &p)
}

pub fn build_set_chunk_cache_center_packet(cx: i32, cz: i32) -> Vec<u8> {
    let mut p = Vec::with_capacity(10);
    write_varint(cx, &mut p);
    write_varint(cz, &mut p);
    encode_packet(0x57, &p)
}

pub fn build_set_default_spawn_position_packet(x: i32, y: i32, z: i32) -> Vec<u8> {
    let mut p = Vec::with_capacity(12);
    p.extend_from_slice(&crate::bridge::pack_java_block_pos(x, y, z).to_be_bytes());
    p.extend_from_slice(&0.0f32.to_be_bytes());
    encode_packet(0x5a, &p)
}

/// Construye `LevelChunkWithLight (0x28)` para Java 1.21.4 (769) traduciendo las 24 secciones desde `ChunkStore`.
pub fn build_level_chunk_with_light_packet(
    cx: i32,
    cz: i32,
    store: &crate::world::ChunkStore,
) -> Vec<u8> {
    let mut chunk_data = Vec::with_capacity(8192);
    let base_x = cx * 16;
    let base_z = cz * 16;

    for sec in 0..24 {
        let base_y = -64 + sec * 16;
        let mut states = [0i32; 4096];
        let mut non_air = 0i16;
        let mut palette: Vec<i32> = Vec::new();
        let mut palette_idx: HashMap<i32, u8> = HashMap::new();

        for ly in 0..16 {
            let wy = base_y + ly;
            for lz in 0..16 {
                let wz = base_z + lz;
                for lx in 0..16 {
                    let wx = base_x + lx;
                    let be_id = store.get_block(wx, wy, wz);
                    let je_id = crate::bridge::bedrock_to_java_block(be_id);
                    if je_id != 0 {
                        non_air += 1;
                    }
                    let idx = (ly as usize) * 256 + (lz as usize) * 16 + (lx as usize);
                    states[idx] = je_id;
                    if let std::collections::hash_map::Entry::Vacant(e) = palette_idx.entry(je_id) {
                        let p_i = palette.len() as u8;
                        e.insert(p_i);
                        palette.push(je_id);
                    }
                }
            }
        }

        chunk_data.extend_from_slice(&non_air.to_be_bytes());
        if palette.len() == 1 {
            chunk_data.push(0); // bits_per_entry = 0 (single-valued)
            write_varint(palette[0], &mut chunk_data);
            write_varint(0, &mut chunk_data); // data_array_length = 0
        } else {
            chunk_data.push(8); // bits_per_entry = 8 (8 entries per u64)
            write_varint(palette.len() as i32, &mut chunk_data);
            for &pid in &palette {
                write_varint(pid, &mut chunk_data);
            }
            write_varint(512, &mut chunk_data); // 4096 / 8 = 512 longs
            for w in 0..512 {
                let mut long_val = 0u64;
                for slot in 0..8 {
                    let je_id = states[w * 8 + slot];
                    let p_idx = u64::from(*palette_idx.get(&je_id).unwrap_or(&0));
                    long_val |= p_idx << (slot * 8);
                }
                chunk_data.extend_from_slice(&long_val.to_be_bytes());
            }
        }

        // Biomes PalettedContainer: single-valued (plains = 0)
        chunk_data.push(0);
        write_varint(0, &mut chunk_data);
        write_varint(0, &mut chunk_data);
    }

    let mut p = Vec::with_capacity(chunk_data.len() + 65536);
    p.extend_from_slice(&cx.to_be_bytes());
    p.extend_from_slice(&cz.to_be_bytes());
    // Heightmaps (empty network NBT compound)
    p.push(0x0a);
    p.push(0x00);
    // Data
    write_varint(chunk_data.len() as i32, &mut p);
    p.extend_from_slice(&chunk_data);
    // Block entities = 0
    write_varint(0, &mut p);

    // Sky light mask: 26 bits set (0x03FF_FFFF)
    write_varint(1, &mut p);
    p.extend_from_slice(&0x03FF_FFFFi64.to_be_bytes());
    // Block light mask: 26 bits set (0x03FF_FFFF)
    write_varint(1, &mut p);
    p.extend_from_slice(&0x03FF_FFFFi64.to_be_bytes());
    write_varint(0, &mut p); // empty_sky_light_mask
    write_varint(0, &mut p); // empty_block_light_mask

    write_varint(26, &mut p);
    let full_light = [0xffu8; 2048];
    write_varint(2048, &mut p);
    p.extend_from_slice(&full_light);
    for sy in -4..=19 {
        let sec_light = crate::lighting::build_java_section_sky_light(store, cx, cz, sy);
        write_varint(2048, &mut p);
        p.extend_from_slice(&sec_light);
    }
    write_varint(2048, &mut p);
    p.extend_from_slice(&full_light);

    let zero_light = [0u8; 2048];
    write_varint(26, &mut p);
    write_varint(2048, &mut p);
    p.extend_from_slice(&zero_light);
    for sy in -4..=19 {
        let sec_bl = crate::lighting::build_java_section_block_light(store, cx, cz, sy);
        write_varint(2048, &mut p);
        p.extend_from_slice(&sec_bl);
    }
    write_varint(2048, &mut p);
    p.extend_from_slice(&zero_light);

    encode_packet(0x28, &p)
}

pub fn build_login_play_packet(entity_id: i32, max_players: usize, view_distance: u8) -> Vec<u8> {
    let mut p = Vec::with_capacity(96);
    p.extend_from_slice(&entity_id.to_be_bytes());
    p.push(0); // is_hardcore = false
    write_varint(1, &mut p); // dimensions count
    write_string("minecraft:overworld", &mut p);
    write_varint(max_players as i32, &mut p);
    write_varint(i32::from(view_distance), &mut p);
    write_varint(i32::from(view_distance), &mut p); // simulation_distance
    p.push(0); // reduced_debug_info = false
    p.push(1); // enable_respawn_screen = true
    p.push(0); // do_limited_crafting = false
    write_varint(0, &mut p); // dimension_type
    write_string("minecraft:overworld", &mut p);
    p.extend_from_slice(&12345i64.to_be_bytes()); // hashed_seed
    p.push(0); // game_mode = survival
    p.push(0xff); // prev_game_mode = -1
    p.push(0); // is_debug = false
    p.push(0); // is_flat = false
    p.push(0); // has_death_location = false
    write_varint(0, &mut p); // portal_cooldown
    write_varint(63, &mut p); // sea_level
    p.push(0); // enforces_secure_chat = false
    encode_packet(0x2c, &p)
}

pub fn build_sync_player_position_packet(teleport_id: i32, x: f64, y: f64, z: f64) -> Vec<u8> {
    let mut p = Vec::with_capacity(64);
    write_varint(teleport_id, &mut p);
    p.extend_from_slice(&x.to_be_bytes());
    p.extend_from_slice(&y.to_be_bytes());
    p.extend_from_slice(&z.to_be_bytes());
    p.extend_from_slice(&0.0f64.to_be_bytes()); // vx
    p.extend_from_slice(&0.0f64.to_be_bytes()); // vy
    p.extend_from_slice(&0.0f64.to_be_bytes()); // vz
    p.extend_from_slice(&0.0f32.to_be_bytes()); // yaw
    p.extend_from_slice(&0.0f32.to_be_bytes()); // pitch
    p.extend_from_slice(&0i32.to_be_bytes()); // flags
    encode_packet(0x42, &p)
}

pub fn build_keep_alive_packet(id: i64) -> Vec<u8> {
    encode_packet(0x27, &id.to_be_bytes())
}

pub fn build_system_chat_packet(text: &str) -> Vec<u8> {
    let mut p = Vec::with_capacity(text.len() + 8);
    let b = text.as_bytes();
    p.push(0x08);
    p.extend_from_slice(&(b.len() as u16).to_be_bytes());
    p.extend_from_slice(b);
    p.push(0x00);
    encode_packet(0x73, &p)
}

pub fn build_block_update_packet(x: i32, y: i32, z: i32, java_state_id: i32) -> Vec<u8> {
    let mut p = Vec::with_capacity(14);
    p.extend_from_slice(&crate::bridge::pack_java_block_pos(x, y, z).to_be_bytes());
    write_varint(java_state_id, &mut p);
    encode_packet(0x09, &p)
}

pub fn build_player_info_update_add_packet(uuid: &[u8; 16], username: &str) -> Vec<u8> {
    let mut p = Vec::with_capacity(32 + username.len());
    p.push(0x01);
    write_varint(1, &mut p);
    p.extend_from_slice(uuid);
    write_string(username, &mut p);
    write_varint(0, &mut p);
    encode_packet(0x40, &p)
}

pub fn build_add_player_entity_packet(
    entity_id: i32,
    uuid: &[u8; 16],
    x: f64,
    y: f64,
    z: f64,
) -> Vec<u8> {
    let mut p = Vec::with_capacity(64);
    write_varint(entity_id, &mut p);
    p.extend_from_slice(uuid);
    write_varint(148, &mut p); // minecraft:player
    p.extend_from_slice(&x.to_be_bytes());
    p.extend_from_slice(&y.to_be_bytes());
    p.extend_from_slice(&z.to_be_bytes());
    p.push(0);
    p.push(0);
    p.push(0);
    write_varint(0, &mut p);
    p.extend_from_slice(&0i16.to_be_bytes());
    p.extend_from_slice(&0i16.to_be_bytes());
    p.extend_from_slice(&0i16.to_be_bytes());
    encode_packet(0x01, &p)
}

pub fn build_teleport_entity_packet(
    entity_id: i32,
    x: f64,
    y: f64,
    z: f64,
    yaw: f32,
    pitch: f32,
) -> Vec<u8> {
    let mut p = Vec::with_capacity(68);
    write_varint(entity_id, &mut p);
    p.extend_from_slice(&x.to_be_bytes());
    p.extend_from_slice(&y.to_be_bytes());
    p.extend_from_slice(&z.to_be_bytes());
    p.extend_from_slice(&0.0f64.to_be_bytes());
    p.extend_from_slice(&0.0f64.to_be_bytes());
    p.extend_from_slice(&0.0f64.to_be_bytes());
    p.extend_from_slice(&yaw.to_be_bytes());
    p.extend_from_slice(&pitch.to_be_bytes());
    p.push(1);
    encode_packet(0x20, &p)
}

pub fn build_remove_entities_packet(entity_id: i32) -> Vec<u8> {
    let mut p = Vec::with_capacity(12);
    write_varint(1, &mut p);
    write_varint(entity_id, &mut p);
    encode_packet(0x47, &p)
}

pub fn build_acknowledge_block_change_packet(sequence_id: i32) -> Vec<u8> {
    let mut p = Vec::with_capacity(8);
    write_varint(sequence_id, &mut p);
    encode_packet(0x05, &p)
}

/// Maneja una sesión TCP Java completa (Handshaking -> Status/Login -> Configuration -> Play).
pub async fn handle_java_connection(
    stream: tokio::net::TcpStream,
    peer_addr: SocketAddr,
    motd: String,
    max_players: usize,
    view_distance: u8,
) {
    let _ = stream.set_nodelay(true);
    let mut jstream = JavaStream::new(stream);
    let mut state = JavaConnState::Handshaking;
    let mut username = String::new();
    let mut uuid = [0u8; 16];
    let mut login_started = false;
    let mut pending_verify_token: Option<[u8; 4]> = None;
    let mut pending_online_pubkey: Vec<u8> = Vec::new();
    let mut selected_hotbar_slot: u8 = 0;
    let entity_id_u64 = crate::bridge::allocate_player_entity_id();
    let entity_id = entity_id_u64 as i32;
    let mut bus_rx = crate::bridge::cross_play_bus().subscribe();
    let mut keepalive_tick = tokio::time::interval(std::time::Duration::from_secs(10));
    keepalive_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut chunk_tick = tokio::time::interval(std::time::Duration::from_millis(20));
    chunk_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut pending_chunks: std::collections::VecDeque<(i32, i32)> =
        std::collections::VecDeque::new();

    'conn: loop {
        if state == JavaConnState::Play {
            tokio::select! {
                _ = chunk_tick.tick(), if !pending_chunks.is_empty() => {
                    for _ in 0..4 {
                        let Some((cx, cz)) = pending_chunks.pop_front() else {
                            break;
                        };
                        let cpkt_opt = crate::runtime::world_store()
                            .lock()
                            .ok()
                            .map(|store| build_level_chunk_with_light_packet(cx, cz, &store));
                        if let Some(cpkt) = cpkt_opt {
                            if jstream.write_packet_bytes(&cpkt).await.is_err() {
                                break 'conn;
                            }
                        }
                    }
                }
                _ = keepalive_tick.tick() => {
                    let ka_id = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_millis() as i64)
                        .unwrap_or(1);
                    if jstream.write_packet_bytes(&build_keep_alive_packet(ka_id)).await.is_err() {
                        break 'conn;
                    }
                }
                bus_ev = bus_rx.recv() => {
                    if let Ok(ev) = bus_ev {
                        match ev {
                            crate::bridge::UnifiedEvent::Chat { sender, edition, message } => {
                                let prefix = match edition {
                                    crate::bridge::ClientEdition::Bedrock => "[BE]",
                                    crate::bridge::ClientEdition::Java => "[JE]",
                                };
                                let line = format!("{} <{}> {}", prefix, sender, message);
                                if jstream.write_packet_bytes(&build_system_chat_packet(&line)).await.is_err() {
                                    break 'conn;
                                }
                            }
                            crate::bridge::UnifiedEvent::BlockUpdate { x, y, z, java_state_id, .. } => {
                                if jstream.write_packet_bytes(&build_block_update_packet(x, y, z, java_state_id)).await.is_err() {
                                    break 'conn;
                                }
                            }
                            crate::bridge::UnifiedEvent::PlayerJoin { entity_id: eid, uuid: u, username: uname, x, y, z, .. } if eid != entity_id_u64 => {
                                let _ = jstream.write_packet_bytes(&build_player_info_update_add_packet(&u, &uname)).await;
                                let _ = jstream.write_packet_bytes(&build_add_player_entity_packet(eid as i32, &u, x, y, z)).await;
                            }
                            crate::bridge::UnifiedEvent::PlayerMove { entity_id: eid, x, y, z, yaw, pitch, .. } if eid != entity_id_u64 => {
                                let _ = jstream.write_packet_bytes(&build_teleport_entity_packet(eid as i32, x, y, z, yaw, pitch)).await;
                            }
                            crate::bridge::UnifiedEvent::PlayerLeave { entity_id: eid, .. } if eid != entity_id_u64 => {
                                let _ = jstream.write_packet_bytes(&build_remove_entities_packet(eid as i32)).await;
                            }
                            _ => {}
                        }
                    }
                }
                pkt_res = tokio::time::timeout(
                    std::time::Duration::from_secs(30),
                    jstream.read_packet(),
                ) => {
                    let Ok(Ok((pkt_id, payload))) = pkt_res else {
                        break 'conn;
                    };
                    let mut pos = 0usize;
                    match pkt_id {
                        0x00 => {
                            let _ = read_varint(&payload, &mut pos);
                        }
                        0x07 => {
                            if let Ok(msg) = read_string(&payload, &mut pos, 256) {
                                log::info!("[Java Play] <{}> {}", username, msg);
                                crate::bridge::cross_play_bus().publish(
                                    crate::bridge::UnifiedEvent::Chat {
                                        sender: username.clone(),
                                        edition: crate::bridge::ClientEdition::Java,
                                        message: msg,
                                    },
                                );
                            }
                        }
                        0x1a => {
                            let _ = read_i64_be(&payload, &mut pos);
                        }
                        0x1c | 0x1d => {
                            if let (Ok(x), Ok(y), Ok(z)) = (
                                read_f64_be(&payload, &mut pos),
                                read_f64_be(&payload, &mut pos),
                                read_f64_be(&payload, &mut pos),
                            ) {
                                if !x.is_finite() || !y.is_finite() || !z.is_finite() {
                                    break 'conn;
                                }
                                if let Ok(mut map) = java_players().lock() {
                                    if let Some(p) = map.get_mut(&peer_addr) {
                                        p.x = x;
                                        p.y = y;
                                        p.z = z;
                                    }
                                }
                                crate::bridge::cross_play_bus().publish(
                                    crate::bridge::UnifiedEvent::PlayerMove {
                                        entity_id: entity_id_u64,
                                        x,
                                        y,
                                        z,
                                        yaw: 0.0,
                                        pitch: 0.0,
                                        edition: crate::bridge::ClientEdition::Java,
                                    },
                                );
                            }
                        }
                        // SetCarriedItem (0x2f en 1.21.4)
                        0x2f => {
                            if let Ok(slot) = read_i16_be(&payload, &mut pos) {
                                if (0..9).contains(&slot) {
                                    selected_hotbar_slot = slot as u8;
                                }
                            }
                        }
                        // PlayerAction (0x24 en 1.21.4): ruptura de bloque
                        0x24 => {
                            if let (Ok(status), Ok(packed_pos), Ok(_face), Ok(seq_id)) = (
                                read_varint(&payload, &mut pos),
                                read_i64_be(&payload, &mut pos),
                                payload.get(pos).copied().ok_or("EOF face").map(|b| {
                                    pos += 1;
                                    b
                                }),
                                read_varint(&payload, &mut pos),
                            ) {
                                let (bx, by, bz) = unpack_java_block_pos(packed_pos);
                                if (status == 0 || status == 2) && (-64..320).contains(&by) {
                                    let air_id = crate::bridge::block_map().bedrock_air;
                                    if let Ok(mut store) = crate::runtime::world_store().lock() {
                                        store.set_block(bx, by, bz, air_id);
                                    }
                                    crate::bridge::cross_play_bus().publish(
                                        crate::bridge::UnifiedEvent::BlockUpdate {
                                            x: bx,
                                            y: by,
                                            z: bz,
                                            bedrock_id: air_id,
                                            java_state_id: 0,
                                        },
                                    );
                                    let _ = jstream
                                        .write_packet_bytes(&build_block_update_packet(bx, by, bz, 0))
                                        .await;
                                }
                                let _ = jstream
                                    .write_packet_bytes(&build_acknowledge_block_change_packet(seq_id))
                                    .await;
                            }
                        }
                        // UseItemOn (0x38 en 1.21.4): colocación de bloque adyacente según cara
                        0x38 => {
                            if let (Ok(_hand), Ok(packed_pos), Ok(face)) = (
                                read_varint(&payload, &mut pos),
                                read_i64_be(&payload, &mut pos),
                                read_varint(&payload, &mut pos),
                            ) {
                                let seq_id = if pos + 14 <= payload.len() {
                                    pos += 14;
                                    read_varint(&payload, &mut pos).unwrap_or(0)
                                } else {
                                    0
                                };
                                let (bx, by, bz) = unpack_java_block_pos(packed_pos);
                                let (dx, dy, dz) = match face {
                                    0 => (0, -1, 0),
                                    1 => (0, 1, 0),
                                    2 => (0, 0, -1),
                                    3 => (0, 0, 1),
                                    4 => (-1, 0, 0),
                                    5 => (1, 0, 0),
                                    _ => (0, 0, 0),
                                };
                                let (px, py, pz) = (bx + dx, by + dy, bz + dz);
                                if (-64..320).contains(&py) {
                                    let java_state_id = match selected_hotbar_slot {
                                        0 => 1,    // stone
                                        1 => 14,   // oak_planks
                                        2 => 9,    // grass_block
                                        3 => 10,   // dirt
                                        _ => 1,
                                    };
                                    let be_id = crate::bridge::java_to_bedrock_block(java_state_id);
                                    if let Ok(mut store) = crate::runtime::world_store().lock() {
                                        store.set_block(px, py, pz, be_id);
                                    }
                                    crate::bridge::cross_play_bus().publish(
                                        crate::bridge::UnifiedEvent::BlockUpdate {
                                            x: px,
                                            y: py,
                                            z: pz,
                                            bedrock_id: be_id,
                                            java_state_id,
                                        },
                                    );
                                    let _ = jstream
                                        .write_packet_bytes(&build_block_update_packet(
                                            px,
                                            py,
                                            pz,
                                            java_state_id,
                                        ))
                                        .await;
                                }
                                let _ = jstream
                                    .write_packet_bytes(&build_acknowledge_block_change_packet(seq_id))
                                    .await;
                            }
                        }
                        _ => {}
                    }
                }
            }
            continue;
        }

        let Ok(Ok((pkt_id, payload))) =
            tokio::time::timeout(std::time::Duration::from_secs(30), jstream.read_packet()).await
        else {
            break 'conn;
        };
        let mut pos = 0usize;

        match state {
            JavaConnState::Handshaking => {
                if pkt_id != 0x00 {
                    break;
                }
                let Ok(_proto) = read_varint(&payload, &mut pos) else {
                    break;
                };
                let Ok(_addr) = read_string(&payload, &mut pos, 255) else {
                    break;
                };
                let Ok(_port) = read_u16_be(&payload, &mut pos) else {
                    break;
                };
                let Ok(next_state) = read_varint(&payload, &mut pos) else {
                    break;
                };
                match next_state {
                    1 => state = JavaConnState::Status,
                    2 => state = JavaConnState::Login,
                    _ => break,
                }
            }
            JavaConnState::Status => match pkt_id {
                0x00 => {
                    let online = java_online_count();
                    let resp = build_status_response_packet(&motd, max_players, online);
                    if jstream.write_packet_bytes(&resp).await.is_err() {
                        break;
                    }
                }
                0x01 => {
                    let Ok(ts) = read_i64_be(&payload, &mut pos) else {
                        break;
                    };
                    let _ = jstream.write_packet_bytes(&build_pong_packet(ts)).await;
                    break;
                }
                _ => break,
            },
            JavaConnState::Login => match pkt_id {
                0x00 => {
                    let Ok(name) = read_string(&payload, &mut pos, 64) else {
                        break 'conn;
                    };
                    let (allow_enabled, cfg_max, online_mode) = crate::runtime::server_config()
                        .lock()
                        .map(|c| (c.allow_list, c.max_players, c.online_mode))
                        .unwrap_or((false, max_players, false));
                    let effective_max = cfg_max.min(max_players).max(1);
                    let allowed = !allow_enabled
                        || crate::runtime::allow_list()
                            .lock()
                            .map(|al| al.is_allowed(&name))
                            .unwrap_or(false);
                    if !allowed || java_online_count() >= effective_max {
                        let reason = if !allowed {
                            r#"{"text":"No estás en la allowlist del servidor."}"#
                        } else {
                            r#"{"text":"Servidor lleno."}"#
                        };
                        let mut dp = Vec::with_capacity(reason.len() + 8);
                        write_string(reason, &mut dp);
                        let _ = jstream.write_packet_bytes(&encode_packet(0x00, &dp)).await;
                        break 'conn;
                    }
                    let valid_name = (3..=16).contains(&name.len())
                        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
                    if online_mode && !valid_name {
                        let reason =
                            r#"{"text":"Nombre de usuario Java inválido para online_mode."}"#;
                        let mut dp = Vec::with_capacity(reason.len() + 8);
                        write_string(reason, &mut dp);
                        let _ = jstream.write_packet_bytes(&encode_packet(0x00, &dp)).await;
                        break 'conn;
                    }
                    username = name;
                    uuid = offline_uuid_v3(&username);
                    if online_mode {
                        let Ok(pub_der) = java_server_rsa_public_der() else {
                            break 'conn;
                        };
                        let mut tok = [0u8; 4];
                        rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut tok);
                        pending_verify_token = Some(tok);
                        pending_online_pubkey = pub_der.clone();
                        let req = EncryptionRequest {
                            server_id: String::new(),
                            public_key_der: pub_der,
                            verify_token: tok.to_vec(),
                            should_authenticate: true,
                        };
                        if jstream.write_packet_bytes(&req.encode()).await.is_err() {
                            break 'conn;
                        }
                    } else {
                        login_started = true;
                        let resp = build_login_finished_packet(&uuid, &username);
                        if jstream.write_packet_bytes(&resp).await.is_err() {
                            break 'conn;
                        }
                    }
                }
                0x01 => {
                    let Some(expected_tok) = pending_verify_token.take() else {
                        break 'conn;
                    };
                    let Ok(enc_resp) = EncryptionResponse::decode_body(&payload) else {
                        break 'conn;
                    };
                    let Ok(km) = java_rsa_keypair() else {
                        break 'conn;
                    };
                    let dec_secret =
                        decrypt_java_rsa_pkcs1v15(&km.private_key, &enc_resp.shared_secret);
                    let dec_token =
                        decrypt_java_rsa_pkcs1v15(&km.private_key, &enc_resp.verify_token);
                    let (Ok(secret_bytes), Ok(tok_bytes)) = (dec_secret, dec_token) else {
                        let reason = r#"{"text":"Descifrado RSA de sesión Java fallido."}"#;
                        let mut dp = Vec::with_capacity(reason.len() + 8);
                        write_string(reason, &mut dp);
                        let _ = jstream.write_packet_bytes(&encode_packet(0x00, &dp)).await;
                        break 'conn;
                    };
                    if tok_bytes != expected_tok || secret_bytes.len() != 16 {
                        let reason = r#"{"text":"Verificación de token/secreto Java fallida."}"#;
                        let mut dp = Vec::with_capacity(reason.len() + 8);
                        write_string(reason, &mut dp);
                        let _ = jstream.write_packet_bytes(&encode_packet(0x00, &dp)).await;
                        break 'conn;
                    }
                    if verify_mojang_online_mode_hook(
                        true,
                        &username,
                        "",
                        &secret_bytes,
                        &pending_online_pubkey,
                    )
                    .is_err()
                    {
                        break 'conn;
                    }
                    let mut k = [0u8; 16];
                    k.copy_from_slice(&secret_bytes);
                    // El cifrado AES-128-CFB8 entra en vigor inmediatamente antes de LoginFinished (0x02).
                    jstream.enable_encryption(k);
                    login_started = true;
                    let resp = build_login_finished_packet(&uuid, &username);
                    if jstream.write_packet_bytes(&resp).await.is_err() {
                        break 'conn;
                    }
                }
                0x03 => {
                    if !login_started || username.is_empty() {
                        break 'conn;
                    }
                    state = JavaConnState::Configuration;
                    if jstream
                        .write_packet_bytes(&build_brand_custom_payload_packet("BedrockDroid-RS"))
                        .await
                        .is_err()
                    {
                        break 'conn;
                    }
                    if jstream
                        .write_packet_bytes(&build_known_packs_packet())
                        .await
                        .is_err()
                    {
                        break 'conn;
                    }
                    for reg_pkt in build_registry_data_packets() {
                        if jstream.write_packet_bytes(&reg_pkt).await.is_err() {
                            break 'conn;
                        }
                    }
                    if jstream
                        .write_packet_bytes(&build_finish_configuration_packet())
                        .await
                        .is_err()
                    {
                        break 'conn;
                    }
                }
                _ => break 'conn,
            },
            JavaConnState::Configuration => {
                if pkt_id == 0x03 {
                    state = JavaConnState::Play;
                    if let Ok(mut map) = java_players().lock() {
                        map.insert(
                            peer_addr,
                            JavaPlayerInfo {
                                entity_id,
                                username: username.clone(),
                                uuid,
                                x: 0.0,
                                y: 64.0,
                                z: 0.0,
                            },
                        );
                    }
                    if jstream
                        .write_packet_bytes(&build_login_play_packet(
                            entity_id,
                            max_players,
                            view_distance,
                        ))
                        .await
                        .is_err()
                    {
                        break;
                    }
                    if jstream
                        .write_packet_bytes(&build_sync_player_position_packet(1, 0.0, 64.0, 0.0))
                        .await
                        .is_err()
                    {
                        break;
                    }
                    if jstream
                        .write_packet_bytes(&build_keep_alive_packet(1))
                        .await
                        .is_err()
                    {
                        break;
                    }
                    let _ = jstream
                        .write_packet_bytes(&build_game_event_packet(13, 0.0))
                        .await;
                    let _ = jstream
                        .write_packet_bytes(&build_set_chunk_cache_center_packet(0, 0))
                        .await;
                    let _ = jstream
                        .write_packet_bytes(&build_set_default_spawn_position_packet(0, 64, 0))
                        .await;
                    for cx in -2..=2 {
                        for cz in -2..=2 {
                            pending_chunks.push_back((cx, cz));
                        }
                    }
                    for existing in crate::bridge::list_online_players() {
                        if existing.entity_id != entity_id_u64 {
                            let _ = jstream
                                .write_packet_bytes(&build_player_info_update_add_packet(
                                    &existing.uuid,
                                    &existing.username,
                                ))
                                .await;
                            let _ = jstream
                                .write_packet_bytes(&build_add_player_entity_packet(
                                    existing.entity_id as i32,
                                    &existing.uuid,
                                    existing.x,
                                    existing.y,
                                    existing.z,
                                ))
                                .await;
                        }
                    }
                    let snap = crate::bridge::OnlinePlayerSnapshot {
                        entity_id: entity_id_u64,
                        uuid,
                        username: username.clone(),
                        x: 0.0,
                        y: 64.0,
                        z: 0.0,
                        edition: crate::bridge::ClientEdition::Java,
                    };
                    crate::bridge::register_online_player(snap);
                    crate::bridge::cross_play_bus().publish(
                        crate::bridge::UnifiedEvent::PlayerJoin {
                            entity_id: entity_id_u64,
                            uuid,
                            username: username.clone(),
                            x: 0.0,
                            y: 64.0,
                            z: 0.0,
                            edition: crate::bridge::ClientEdition::Java,
                        },
                    );
                }
            }
            JavaConnState::Play => {}
        }
    }

    if let Ok(mut map) = java_players().lock() {
        map.remove(&peer_addr);
    }
    if state == JavaConnState::Play {
        crate::bridge::unregister_online_player(entity_id_u64);
        crate::bridge::cross_play_bus().publish(crate::bridge::UnifiedEvent::PlayerLeave {
            entity_id: entity_id_u64,
            uuid,
            edition: crate::bridge::ClientEdition::Java,
        });
    }
}

/// Paquete `EncryptionRequest (0x01)` en estado Login de Minecraft Java 1.21.4.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncryptionRequest {
    pub server_id: String,
    pub public_key_der: Vec<u8>,
    pub verify_token: Vec<u8>,
    pub should_authenticate: bool,
}

impl EncryptionRequest {
    pub fn encode(&self) -> Vec<u8> {
        let mut body = Vec::with_capacity(32 + self.public_key_der.len() + self.verify_token.len());
        write_string(&self.server_id, &mut body);
        write_varint(self.public_key_der.len() as i32, &mut body);
        body.extend_from_slice(&self.public_key_der);
        write_varint(self.verify_token.len() as i32, &mut body);
        body.extend_from_slice(&self.verify_token);
        body.push(u8::from(self.should_authenticate));
        encode_packet(0x01, &body)
    }

    pub fn decode_body(body: &[u8]) -> Result<Self, &'static str> {
        let mut pos = 0;
        let server_id = read_string(body, &mut pos, 64)?;
        let pk_len = read_varint(body, &mut pos)?;
        if pk_len < 0 || (pk_len as usize) > 4096 {
            return Err("public_key_der length invalid");
        }
        let pk_end = pos
            .checked_add(pk_len as usize)
            .filter(|&e| e <= body.len())
            .ok_or("EOF reading public_key_der")?;
        let public_key_der = body[pos..pk_end].to_vec();
        pos = pk_end;

        let tok_len = read_varint(body, &mut pos)?;
        if tok_len < 0 || (tok_len as usize) > 256 {
            return Err("verify_token length invalid");
        }
        let tok_end = pos
            .checked_add(tok_len as usize)
            .filter(|&e| e <= body.len())
            .ok_or("EOF reading verify_token")?;
        let verify_token = body[pos..tok_end].to_vec();
        pos = tok_end;

        let should_authenticate = *body.get(pos).ok_or("EOF reading should_authenticate")? != 0;
        Ok(Self {
            server_id,
            public_key_der,
            verify_token,
            should_authenticate,
        })
    }
}

/// Paquete `EncryptionResponse (0x01)` en estado Login de Minecraft Java 1.21.4.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncryptionResponse {
    pub shared_secret: Vec<u8>,
    pub verify_token: Vec<u8>,
}

impl EncryptionResponse {
    pub fn encode(&self) -> Vec<u8> {
        let mut body = Vec::with_capacity(16 + self.shared_secret.len() + self.verify_token.len());
        write_varint(self.shared_secret.len() as i32, &mut body);
        body.extend_from_slice(&self.shared_secret);
        write_varint(self.verify_token.len() as i32, &mut body);
        body.extend_from_slice(&self.verify_token);
        encode_packet(0x01, &body)
    }

    pub fn decode_body(body: &[u8]) -> Result<Self, &'static str> {
        let mut pos = 0;
        let ss_len = read_varint(body, &mut pos)?;
        if ss_len < 0 || (ss_len as usize) > 1024 {
            return Err("shared_secret length invalid");
        }
        let ss_end = pos
            .checked_add(ss_len as usize)
            .filter(|&e| e <= body.len())
            .ok_or("EOF reading shared_secret")?;
        let shared_secret = body[pos..ss_end].to_vec();
        pos = ss_end;

        let tok_len = read_varint(body, &mut pos)?;
        if tok_len < 0 || (tok_len as usize) > 1024 {
            return Err("verify_token length invalid");
        }
        let tok_end = pos
            .checked_add(tok_len as usize)
            .filter(|&e| e <= body.len())
            .ok_or("EOF reading verify_token")?;
        let verify_token = body[pos..tok_end].to_vec();
        Ok(Self {
            shared_secret,
            verify_token,
        })
    }
}

/// Convierte un digest SHA-1 de 20 bytes al formato hexadecimal con signo de Minecraft.
pub fn format_minecraft_sha1_hex(digest: [u8; 20]) -> String {
    let negative = (digest[0] & 0x80) != 0;
    let mut bytes = digest;
    if negative {
        let mut carry = 1u16;
        for b in bytes.iter_mut().rev() {
            let v = u16::from(!*b) + carry;
            *b = (v & 0xff) as u8;
            carry = v >> 8;
        }
    }
    let mut hex = String::with_capacity(41);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(hex, "{:02x}", b);
    }
    let trimmed = hex.trim_start_matches('0');
    let core = if trimmed.is_empty() { "0" } else { trimmed };
    if negative {
        format!("-{}", core)
    } else {
        core.to_string()
    }
}

/// Calcula el hash SHA-1 con signo estilo Minecraft: `SHA-1(server_id || shared_secret || pubkey_der)`.
pub fn minecraft_sha1_server_hash(
    server_id: &str,
    shared_secret: &[u8],
    pubkey_der: &[u8],
) -> String {
    let mut hasher = Sha1::new();
    hasher.update(server_id.as_bytes());
    hasher.update(shared_secret);
    hasher.update(pubkey_der);
    let digest: [u8; 20] = hasher.finalize().into();
    format_minecraft_sha1_hex(digest)
}

/// Construye la URL de verificación contra `sessionserver.mojang.com`.
pub fn build_mojang_has_joined_url(username: &str, server_hash: &str) -> String {
    format!(
        "https://sessionserver.mojang.com/session/minecraft/hasJoined?username={}&serverId={}",
        username, server_hash
    )
}

/// Gancho opcional de `online_mode` para Java: devuelve `None` en modo offline (UUID v3)
/// o la URL de verificación Mojang en `online_mode == true`.
pub fn verify_mojang_online_mode_hook(
    online_mode: bool,
    username: &str,
    server_id: &str,
    shared_secret: &[u8],
    pubkey_der: &[u8],
) -> Result<Option<String>, String> {
    if !online_mode {
        return Ok(None);
    }
    if username.trim().is_empty() || shared_secret.is_empty() || pubkey_der.is_empty() {
        return Err("Parámetros de handshake Java incompletos para online_mode".to_string());
    }
    let hash = minecraft_sha1_server_hash(server_id, shared_secret, pubkey_der);
    Ok(Some(build_mojang_has_joined_url(username, &hash)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn varint_roundtrip_and_rejects_over_5_bytes() {
        for v in [0, 1, 127, 128, 769, 25565, i32::MAX, -1] {
            let mut buf = Vec::new();
            write_varint(v, &mut buf);
            assert!(buf.len() <= 5);
            let mut pos = 0;
            assert_eq!(read_varint(&buf, &mut pos).unwrap(), v);
            assert_eq!(pos, buf.len());
        }
        let too_long = [0x80, 0x80, 0x80, 0x80, 0x80, 0x01];
        let mut pos = 0;
        assert!(read_varint(&too_long, &mut pos).is_err());
    }

    #[test]
    fn status_json_and_login_offline_uuid_are_deterministic() {
        let pkt = build_status_response_packet("BedrockDroid Java", 10, 2);
        let mut pos = 0;
        let _len = read_varint(&pkt, &mut pos).unwrap();
        let pid = read_varint(&pkt, &mut pos).unwrap();
        assert_eq!(pid, 0x00);
        let json_str = read_string(&pkt, &mut pos, 4096).unwrap();
        let val: serde_json::Value = serde_json::from_str(&json_str).unwrap();
        assert_eq!(val["version"]["protocol"], JAVA_PROTOCOL_VERSION);
        assert_eq!(val["players"]["online"], 2);
        assert_eq!(val["description"]["text"], "BedrockDroid Java");

        let u1 = offline_uuid_v3("Steve");
        let u2 = offline_uuid_v3("Steve");
        assert_eq!(u1, u2);
        assert_eq!(u1[6] >> 4, 3);
        assert_eq!(u1[8] >> 6, 2);
    }

    #[tokio::test]
    async fn tcp_handshake_status_login_config_play_flow() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        tokio::spawn(async move {
            for _ in 0..2 {
                if let Ok((sock, peer)) = listener.accept().await {
                    tokio::spawn(handle_java_connection(
                        sock,
                        peer,
                        "JavaTest".to_string(),
                        10,
                        4,
                    ));
                }
            }
        });

        // 1. Status + Ping
        let mut c1 = tokio::net::TcpStream::connect(addr).await.unwrap();
        let mut hs1 = Vec::new();
        write_varint(JAVA_PROTOCOL_VERSION, &mut hs1);
        write_string("127.0.0.1", &mut hs1);
        hs1.extend_from_slice(&25565u16.to_be_bytes());
        write_varint(1, &mut hs1);
        c1.write_all(&encode_packet(0x00, &hs1)).await.unwrap();
        c1.write_all(&encode_packet(0x00, &[])).await.unwrap();
        let (sid, spayload) = read_packet(&mut c1).await.unwrap();
        assert_eq!(sid, 0x00);
        let mut spos = 0;
        let sjson = read_string(&spayload, &mut spos, 4096).unwrap();
        assert!(sjson.contains("JavaTest"));
        c1.write_all(&encode_packet(0x01, &987654321i64.to_be_bytes()))
            .await
            .unwrap();
        let (pid, ppayload) = read_packet(&mut c1).await.unwrap();
        assert_eq!(pid, 0x01);
        assert_eq!(i64::from_be_bytes(ppayload.try_into().unwrap()), 987654321);

        // 2. Login -> Configuration -> Play
        let mut c2 = tokio::net::TcpStream::connect(addr).await.unwrap();
        let mut hs2 = Vec::new();
        write_varint(JAVA_PROTOCOL_VERSION, &mut hs2);
        write_string("127.0.0.1", &mut hs2);
        hs2.extend_from_slice(&25565u16.to_be_bytes());
        write_varint(2, &mut hs2);
        c2.write_all(&encode_packet(0x00, &hs2)).await.unwrap();

        let mut hello = Vec::new();
        write_string("JavaTester", &mut hello);
        hello.extend_from_slice(&[0u8; 16]);
        c2.write_all(&encode_packet(0x00, &hello)).await.unwrap();

        let (lid, _) = read_packet(&mut c2).await.unwrap();
        assert_eq!(lid, 0x02); // LoginFinished
        c2.write_all(&encode_packet(0x03, &[])).await.unwrap(); // LoginAcknowledged

        let (brand_id, _) = read_packet(&mut c2).await.unwrap();
        assert_eq!(brand_id, 0x01);
        let mut fin_id = read_packet(&mut c2).await.unwrap().0;
        while fin_id == 0x0e || fin_id == 0x07 {
            fin_id = read_packet(&mut c2).await.unwrap().0;
        }
        assert_eq!(fin_id, 0x03);
        c2.write_all(&encode_packet(0x03, &[])).await.unwrap(); // AcknowledgeFinishConfiguration

        let (play_id, _) = read_packet(&mut c2).await.unwrap();
        assert_eq!(play_id, 0x2c); // LoginPlay
        let (pos_id, _) = read_packet(&mut c2).await.unwrap();
        assert_eq!(pos_id, 0x42); // SynchronizePlayerPosition
    }

    #[test]
    fn registry_data_packets_encode_core_1_21_4_registries() {
        let regs = build_registry_data_packets();
        assert_eq!(regs.len(), 5);
        for r in &regs {
            let mut pos = 0;
            let _len = read_varint(r, &mut pos).unwrap();
            let pid = read_varint(r, &mut pos).unwrap();
            assert_eq!(pid, 0x07);
        }
    }

    #[test]
    fn level_chunk_with_light_encodes_24_sections_from_chunk_store() {
        let store = crate::world::ChunkStore::flat_for_test(0, 1, 2);
        let pkt = build_level_chunk_with_light_packet(0, 0, &store);
        let mut pos = 0;
        let _len = read_varint(&pkt, &mut pos).unwrap();
        let pid = read_varint(&pkt, &mut pos).unwrap();
        assert_eq!(pid, 0x28);
        assert!(pkt.len() > 50_000); // 26 * 2048 sky light + chunk sections
    }

    #[test]
    fn java_encryption_request_response_and_mojang_sha1_hash() {
        let req = EncryptionRequest {
            server_id: String::new(),
            public_key_der: vec![0x30, 0x81, 0x9f, 0x01, 0x02],
            verify_token: vec![0xaa, 0xbb, 0xcc, 0xdd],
            should_authenticate: true,
        };
        let encoded_req = req.encode();
        let mut pos = 0;
        let _len = read_varint(&encoded_req, &mut pos).unwrap();
        let pid = read_varint(&encoded_req, &mut pos).unwrap();
        assert_eq!(pid, 0x01);
        let decoded_req = EncryptionRequest::decode_body(&encoded_req[pos..]).unwrap();
        assert_eq!(decoded_req, req);

        let resp = EncryptionResponse {
            shared_secret: vec![0x11; 16],
            verify_token: vec![0xaa, 0xbb, 0xcc, 0xdd],
        };
        let encoded_resp = resp.encode();
        let mut rpos = 0;
        let _rlen = read_varint(&encoded_resp, &mut rpos).unwrap();
        let rpid = read_varint(&encoded_resp, &mut rpos).unwrap();
        assert_eq!(rpid, 0x01);
        let decoded_resp = EncryptionResponse::decode_body(&encoded_resp[rpos..]).unwrap();
        assert_eq!(decoded_resp, resp);

        // Vector oficial conocido de Minecraft SHA-1: SHA1("jeb_")
        let jeb_hash = minecraft_sha1_server_hash("jeb_", &[], &[]);
        assert_eq!(jeb_hash, "-7c9d5b0044c130109a5d7b5fb5c317c02b4e28c1");

        // Offline mode mantiene None (UUID v3); online_mode genera URL sessionserver
        assert_eq!(
            verify_mojang_online_mode_hook(false, "Steve", "", &[0x11; 16], &[0x30, 0x01]).unwrap(),
            None
        );
        let url =
            verify_mojang_online_mode_hook(true, "Steve", "", &[0x11; 16], &[0x30, 0x01]).unwrap();
        assert!(url.as_deref().is_some_and(|u| u.starts_with(
            "https://sessionserver.mojang.com/session/minecraft/hasJoined?username=Steve&serverId="
        )));
    }

    #[tokio::test]
    async fn java_login_acknowledged_without_login_start_is_rejected() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let srv = tokio::spawn(async move {
            if let Ok((stream, peer)) = listener.accept().await {
                handle_java_connection(stream, peer, "Test".into(), 10, 4).await;
            }
        });

        let mut client = tokio::net::TcpStream::connect(addr).await.unwrap();
        let mut hs = Vec::new();
        write_varint(JAVA_PROTOCOL_VERSION, &mut hs);
        write_string("127.0.0.1", &mut hs);
        hs.extend_from_slice(&25565u16.to_be_bytes());
        write_varint(2, &mut hs);
        client.write_all(&encode_packet(0x00, &hs)).await.unwrap();
        // Enviar LoginAcknowledged (0x03) saltándose LoginStart (0x00)
        client.write_all(&encode_packet(0x03, &[])).await.unwrap();
        let res = read_packet(&mut client).await;
        assert!(res.is_err(), "debe cerrar la conexión sin pasar a Play");
        let _ = srv.await;
    }

    #[test]
    fn rsa_pkcs1v15_and_aes128_cfb8_stream_roundtrip() {
        let priv_key = RsaPrivateKey::new(&mut rand_core::OsRng, 1024).unwrap();
        let pub_key = RsaPublicKey::from(&priv_key);
        let secret = [0x42u8; 16];
        let enc_secret = pub_key
            .encrypt(&mut rand_core::OsRng, Pkcs1v15Encrypt, &secret)
            .unwrap();
        let dec_secret = decrypt_java_rsa_pkcs1v15(&priv_key, &enc_secret).unwrap();
        assert_eq!(dec_secret, secret);

        let mut enc = Aes128Cfb8Cipher::new(secret);
        let mut dec = Aes128Cfb8Cipher::new(secret);
        let msg = b"BedrockDroid Java AES-128-CFB8 stream check!";
        let mut buf = msg.to_vec();
        enc.encrypt_in_place(&mut buf);
        assert_ne!(&buf[..], &msg[..]);
        dec.decrypt_in_place(&mut buf);
        assert_eq!(&buf[..], &msg[..]);
    }
}
