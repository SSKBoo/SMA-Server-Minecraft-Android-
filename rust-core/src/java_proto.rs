use aes::cipher::{BlockEncrypt, KeyInit};
use serde_json::json;
use sha1::{Digest, Sha1};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Mutex, OnceLock};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};

/// Cifrado de stream AES-128-CFB8 conforme al protocolo oficial de Minecraft Java.
#[derive(Clone)]
pub struct JavaCfb8Cipher {
    cipher: aes::Aes128,
    enc_iv: [u8; 16],
    dec_iv: [u8; 16],
}

impl JavaCfb8Cipher {
    pub fn new(shared_secret: [u8; 16]) -> Self {
        Self {
            cipher: aes::Aes128::new(&shared_secret.into()),
            enc_iv: shared_secret,
            dec_iv: shared_secret,
        }
    }

    pub fn encrypt_in_place(&mut self, data: &mut [u8]) {
        for b in data.iter_mut() {
            let mut block = aes::Block::from(self.enc_iv);
            self.cipher.encrypt_block(&mut block);
            let c = *b ^ block[0];
            self.enc_iv.copy_within(1..16, 0);
            self.enc_iv[15] = c;
            *b = c;
        }
    }

    pub fn decrypt_in_place(&mut self, data: &mut [u8]) {
        for b in data.iter_mut() {
            let mut block = aes::Block::from(self.dec_iv);
            self.cipher.encrypt_block(&mut block);
            let c = *b;
            let p = c ^ block[0];
            self.dec_iv.copy_within(1..16, 0);
            self.dec_iv[15] = c;
            *b = p;
        }
    }
}

struct JavaTcpReader {
    inner: tokio::net::tcp::OwnedReadHalf,
    cipher: Option<JavaCfb8Cipher>,
}

impl JavaTcpReader {
    async fn read_into(&mut self, rx_buf: &mut Vec<u8>) -> std::io::Result<usize> {
        let mut tmp = [0u8; 4096];
        let n = self.inner.read(&mut tmp).await?;
        if n > 0 {
            if let Some(ref mut c) = self.cipher {
                c.decrypt_in_place(&mut tmp[..n]);
            }
            rx_buf.extend_from_slice(&tmp[..n]);
        }
        Ok(n)
    }
}

struct JavaTcpWriter {
    inner: tokio::net::tcp::OwnedWriteHalf,
    cipher: Option<JavaCfb8Cipher>,
}

impl JavaTcpWriter {
    async fn write_all(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        if let Some(ref mut c) = self.cipher {
            let mut buf = bytes.to_vec();
            c.encrypt_in_place(&mut buf);
            self.inner.write_all(&buf).await
        } else {
            self.inner.write_all(bytes).await
        }
    }
}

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
    pub yaw: f32,
    pub pitch: f32,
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

pub fn read_f32_be(buf: &[u8], pos: &mut usize) -> Result<f32, &'static str> {
    let slice = buf.get(*pos..*pos + 4).ok_or("EOF leyendo f32")?;
    *pos += 4;
    Ok(f32::from_be_bytes(
        slice.try_into().map_err(|_| "slice f32")?,
    ))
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
    let profile = crate::runtime::active_engine_profile();
    let jpack = crate::packs::active_java_pack();
    let brand = if !jpack.brand.trim().is_empty() {
        jpack.brand.as_str()
    } else {
        profile.java_flavor_label()
    };
    let ver = if !jpack.game_version.trim().is_empty() {
        jpack.game_version.as_str()
    } else {
        profile.java_version.as_str()
    };
    let version_label = format!("{} {}", brand, ver);
    let effective_motd = if !jpack.motd_description.trim().is_empty() {
        jpack.motd_description.as_str()
    } else {
        motd
    };
    let effective_max = if jpack.max_players > 0 {
        jpack.max_players
    } else {
        max_players
    };
    let status_json = json!({
        "version": {
            "name": version_label,
            "protocol": jpack.protocol_version.max(1)
        },
        "players": {
            "max": effective_max,
            "online": online_players,
            "sample": []
        },
        "description": {
            "text": effective_motd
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
    // 1.21.4 (769): "Update View Position" = 0x58 (0x57 es Camera).
    encode_packet(0x58, &p)
}

pub fn build_set_default_spawn_position_packet(x: i32, y: i32, z: i32) -> Vec<u8> {
    let mut p = Vec::with_capacity(12);
    p.extend_from_slice(&crate::bridge::pack_java_block_pos(x, y, z).to_be_bytes());
    p.extend_from_slice(&0.0f32.to_be_bytes());
    // 1.21.4 (769): "Set Default Spawn Position" = 0x5b (0x5a es Set Cursor Item).
    encode_packet(0x5b, &p)
}

/// `Unload Chunk (0x22)` en 1.21.4: chunkZ (i32 BE) y chunkX (i32 BE).
pub fn build_forget_level_chunk_packet(cx: i32, cz: i32) -> Vec<u8> {
    let mut p = Vec::with_capacity(8);
    p.extend_from_slice(&cz.to_be_bytes());
    p.extend_from_slice(&cx.to_be_bytes());
    encode_packet(0x22, &p)
}

/// `Acknowledge Player Digging / BlockChangedAck (0x05)`: sequence VarInt.
pub fn build_block_changed_ack_packet(sequence: i32) -> Vec<u8> {
    let mut p = Vec::with_capacity(5);
    write_varint(sequence, &mut p);
    encode_packet(0x05, &p)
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
        let sec_bl = if let Ok(le) =
            crate::runtime::light_engine_for_dim(crate::dimensions::DimensionId::Overworld)
                .try_lock()
        {
            le.build_java_section_block_light_cached(store, cx, cz, sy)
        } else {
            crate::lighting::build_java_section_block_light(store, cx, cz, sy)
        };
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
    build_add_player_entity_packet_rot(entity_id, uuid, x, y, z, 0.0, 0.0, 0.0)
}

/// `AddEntity (0x01)` 1.21.4 con rotacion real (angulos i8 en pasos 256/360).
#[allow(clippy::too_many_arguments)]
pub fn build_add_player_entity_packet_rot(
    entity_id: i32,
    uuid: &[u8; 16],
    x: f64,
    y: f64,
    z: f64,
    yaw: f32,
    pitch: f32,
    head_yaw: f32,
) -> Vec<u8> {
    let mut p = Vec::with_capacity(64);
    write_varint(entity_id, &mut p);
    p.extend_from_slice(uuid);
    write_varint(148, &mut p); // minecraft:player en 1.21.4
    p.extend_from_slice(&x.to_be_bytes());
    p.extend_from_slice(&y.to_be_bytes());
    p.extend_from_slice(&z.to_be_bytes());
    p.push(java_angle(pitch));
    p.push(java_angle(yaw));
    p.push(java_angle(head_yaw));
    write_varint(0, &mut p); // object data
    p.extend_from_slice(&0i16.to_be_bytes());
    p.extend_from_slice(&0i16.to_be_bytes());
    p.extend_from_slice(&0i16.to_be_bytes());
    encode_packet(0x01, &p)
}

/// Convierte grados a angulo i8 de Minecraft (pasos de 256/360).
fn java_angle(degrees: f32) -> u8 {
    let normalized = if degrees.is_finite() {
        degrees.rem_euclid(360.0)
    } else {
        0.0
    };
    // Los angulos de Minecraft son i8 con wrap; el cast directo saturaria 128->127.
    let steps = (normalized * 256.0 / 360.0).round() as i32;
    (steps & 0xFF) as u8
}

pub fn build_teleport_entity_packet(
    entity_id: i32,
    x: f64,
    y: f64,
    z: f64,
    yaw: f32,
    pitch: f32,
) -> Vec<u8> {
    build_teleport_entity_packet_ex(entity_id, x, y, z, yaw, pitch, true)
}

/// `EntityTeleport (0x77)` 1.21.4: posicion + delta + rotacion + flags(u32) + on_ground.
pub fn build_teleport_entity_packet_ex(
    entity_id: i32,
    x: f64,
    y: f64,
    z: f64,
    yaw: f32,
    pitch: f32,
    on_ground: bool,
) -> Vec<u8> {
    let mut p = Vec::with_capacity(72);
    write_varint(entity_id, &mut p);
    p.extend_from_slice(&x.to_be_bytes());
    p.extend_from_slice(&y.to_be_bytes());
    p.extend_from_slice(&z.to_be_bytes());
    p.extend_from_slice(&0.0f64.to_be_bytes());
    p.extend_from_slice(&0.0f64.to_be_bytes());
    p.extend_from_slice(&0.0f64.to_be_bytes());
    p.extend_from_slice(&yaw.to_be_bytes());
    p.extend_from_slice(&pitch.to_be_bytes());
    p.extend_from_slice(&0u32.to_be_bytes()); // flags: todos absolutos
    p.push(u8::from(on_ground));
    encode_packet(0x77, &p)
}

/// `SetHeadRotation (0x4d)` 1.21.4: entity_id + head_yaw (i8 angle).
pub fn build_set_head_rotation_packet(entity_id: i32, head_yaw: f32) -> Vec<u8> {
    let mut p = Vec::with_capacity(8);
    write_varint(entity_id, &mut p);
    p.push(java_angle(head_yaw));
    encode_packet(0x4d, &p)
}

/// `PlayerInfoRemove (0x3f)` 1.21.4: array de UUIDs.
pub fn build_player_info_remove_packet(uuid: &[u8; 16]) -> Vec<u8> {
    let mut p = Vec::with_capacity(20);
    write_varint(1, &mut p);
    p.extend_from_slice(uuid);
    encode_packet(0x3f, &p)
}

pub fn build_remove_entities_packet(entity_id: i32) -> Vec<u8> {
    let mut p = Vec::with_capacity(12);
    write_varint(1, &mut p);
    write_varint(entity_id, &mut p);
    encode_packet(0x47, &p)
}

/// Paleta de 9 bloques de construccion para colocar desde Java (slot 0..=8).
///
/// Cada entrada usa las propiedades NBTX exactas registradas en `CanonicalBlockMap`
/// (`pillar_axis = "y"` en `oak_log`, `torch_facing_direction = "top"` en `torch`).
const JAVA_HOTBAR_SPECS: [(&str, &[crate::redstone::NbtProp<'_>]); 9] = [
    ("minecraft:cobblestone", &[]),
    ("minecraft:oak_planks", &[]),
    ("minecraft:dirt", &[]),
    ("minecraft:stone", &[]),
    ("minecraft:glass", &[]),
    (
        "minecraft:oak_log",
        &[crate::redstone::NbtProp::Str("pillar_axis", "y")],
    ),
    ("minecraft:sandstone", &[]),
    ("minecraft:bricks", &[]),
    (
        "minecraft:torch",
        &[crate::redstone::NbtProp::Str(
            "torch_facing_direction",
            "top",
        )],
    ),
];

fn java_hotbar_bedrock_id(slot: u8) -> u32 {
    let (name, props) = JAVA_HOTBAR_SPECS[(slot as usize).min(JAVA_HOTBAR_SPECS.len() - 1)];
    if crate::block_catalog::is_known_block_name(name) {
        crate::redstone::block_state_hash_nbtx_props(name, props)
    } else {
        crate::redstone::block_state_hash_nbtx_props("minecraft:stone", &[])
    }
}

/// Aplica un cambio Java en el Overworld respetando el orden world_store -> light_engine
/// y devuelve el `java_state_id` equivalente.
fn apply_java_block_change(x: i32, y: i32, z: i32, bedrock_id: u32) -> i32 {
    if let Ok(mut store) = crate::runtime::world_store().lock() {
        let previous = store.get_block(x, y, z);
        store.set_block(x, y, z, bedrock_id);
        if let Ok(mut light) =
            crate::runtime::light_engine_for_dim(crate::dimensions::DimensionId::Overworld).lock()
        {
            light.on_block_changed(&store, (x, y, z), previous, bedrock_id);
        }
    }
    if let Ok(mut cache) = crate::runtime::chunk_payload_cache().lock() {
        cache.invalidate_block(0, x, z);
    }
    crate::bridge::bedrock_to_java_block(bedrock_id)
}

/// Estado Java real del bloque en `world_store` (para resincronizar al cliente).
fn java_state_at(x: i32, y: i32, z: i32) -> i32 {
    crate::runtime::world_store()
        .lock()
        .map(|s| crate::bridge::bedrock_to_java_block(s.get_block(x, y, z)))
        .unwrap_or(1)
}

/// Bloques sobre los que Java puede colocar (aire y reemplazables basicos).
fn java_block_is_replaceable(bedrock_id: u32) -> bool {
    let air = crate::runtime::air_block_runtime_id();
    if bedrock_id == 0 || bedrock_id == air {
        return true;
    }
    let water = crate::redstone::block_state_hash_nbtx_props(
        "minecraft:water",
        &[crate::redstone::NbtProp::Int("liquid_depth", 0)],
    );
    let lava = crate::redstone::block_state_hash_nbtx_props(
        "minecraft:lava",
        &[crate::redstone::NbtProp::Int("liquid_depth", 0)],
    );
    let short_grass = crate::redstone::block_state_hash_nbtx_props("minecraft:short_grass", &[]);
    let tallgrass = crate::redstone::block_state_hash_nbtx_props("minecraft:tallgrass", &[]);
    let snow_layer = crate::redstone::block_state_hash_nbtx_props("minecraft:snow_layer", &[]);
    bedrock_id == water
        || bedrock_id == lava
        || bedrock_id == short_grass
        || bedrock_id == tallgrass
        || bedrock_id == snow_layer
}

/// Nivel OP del jugador Java segun ops.json del mundo activo.
fn java_command_level(username: &str) -> u8 {
    let base = crate::runtime::current_world_base();
    let ops = crate::config::OpList::load(&base);
    ops.entries()
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(username))
        .map(|(_, level)| *level)
        .unwrap_or(0)
}

fn dispatch_java_command(cmd: &str, username: &str) -> String {
    let required = crate::config::required_op_level_for_command(cmd);
    if required > 0 {
        let level = java_command_level(username);
        if level < required {
            let head = cmd.split_whitespace().next().unwrap_or(cmd);
            return format!(
                "No tienes permisos (nivel {} requerido) para {}.",
                required, head
            );
        }
    }
    crate::runtime::execute_console_command(cmd)
}

fn java_block_in_reach(px: f64, py: f64, pz: f64, x: i32, y: i32, z: i32) -> bool {
    let dx = px - (f64::from(x) + 0.5);
    let dy = (py + 0.9) - (f64::from(y) + 0.5);
    let dz = pz - (f64::from(z) + 0.5);
    dx * dx + dy * dy + dz * dz <= 64.0
}

fn java_player_intersects_block(px: f64, py: f64, pz: f64, x: i32, y: i32, z: i32) -> bool {
    let min_x = f64::from(x);
    let min_y = f64::from(y);
    let min_z = f64::from(z);
    px + 0.3 > min_x
        && px - 0.3 < min_x + 1.0
        && py + 1.8 > min_y
        && py < min_y + 1.0
        && pz + 0.3 > min_z
        && pz - 0.3 < min_z + 1.0
}

fn enqueue_java_chunk_square(
    center_cx: i32,
    center_cz: i32,
    radius: i32,
    loaded: &std::collections::HashSet<(i32, i32)>,
    pending: &mut std::collections::VecDeque<(i32, i32)>,
    pending_set: &mut std::collections::HashSet<(i32, i32)>,
) {
    let mut coords = Vec::new();
    for dx in -radius..=radius {
        for dz in -radius..=radius {
            let c = (center_cx + dx, center_cz + dz);
            if !loaded.contains(&c) && !pending_set.contains(&c) {
                coords.push(c);
            }
        }
    }
    coords.sort_by_key(|&(cx, cz)| {
        let dx = cx - center_cx;
        let dz = cz - center_cz;
        (dx * dx + dz * dz, cx.abs(), cz.abs())
    });
    for c in coords {
        pending_set.insert(c);
        pending.push_back(c);
    }
}

/// Decodifica incrementalmente un frame `[VarInt len][VarInt pkt_id][payload]` desde `buf`.
/// Devuelve `Ok(None)` sin consumir bytes si el paquete aún está incompleto (100% cancel-safe).
pub fn try_decode_packet(buf: &mut Vec<u8>) -> Result<Option<(i32, Vec<u8>)>, String> {
    let mut pos = 0usize;
    let mut len_val = 0i32;
    let mut shift = 0u32;
    loop {
        let Some(&b) = buf.get(pos) else {
            return Ok(None);
        };
        pos += 1;
        len_val |= i32::from(b & 0x7F) << shift;
        if (b & 0x80) == 0 {
            break;
        }
        shift += 7;
        if shift >= 32 {
            return Err("VarInt de longitud Java > 32 bits".to_string());
        }
    }
    if len_val <= 0 || len_val as usize > MAX_JAVA_PACKET_BYTES {
        return Err(format!("Longitud de paquete Java inválida: {}", len_val));
    }
    let total_len = pos + (len_val as usize);
    if buf.len() < total_len {
        return Ok(None);
    }
    let frame = &buf[pos..total_len];
    let mut fpos = 0usize;
    let pkt_id = read_varint(frame, &mut fpos)?;
    let payload = frame[fpos..].to_vec();
    buf.drain(..total_len);
    Ok(Some((pkt_id, payload)))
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
    let (raw_read, raw_write) = stream.into_split();
    let mut read_half = JavaTcpReader {
        inner: raw_read,
        cipher: None,
    };
    let mut write_half = JavaTcpWriter {
        inner: raw_write,
        cipher: None,
    };
    let mut rx_buf: Vec<u8> = Vec::with_capacity(4096);
    let mut state = JavaConnState::Handshaking;
    let mut username = String::new();
    let mut uuid = [0u8; 16];
    let mut login_started = false;
    let mut pending_verify_token: Option<[u8; 4]> = None;
    let pending_online_pubkey: Vec<u8> = Vec::new();
    let entity_id_u64 = crate::bridge::allocate_player_entity_id();
    let entity_id = entity_id_u64 as i32;
    let mut bus_rx = crate::bridge::cross_play_bus().subscribe();
    let mut keepalive_tick = tokio::time::interval(std::time::Duration::from_secs(10));
    keepalive_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut chunk_tick = tokio::time::interval(std::time::Duration::from_millis(20));
    chunk_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut pending_chunks: std::collections::VecDeque<(i32, i32)> =
        std::collections::VecDeque::new();
    let chunk_radius = i32::from(view_distance.clamp(2, 6));
    let mut center_cx: i32 = 0;
    let mut center_cz: i32 = 0;
    let mut loaded_chunks: std::collections::HashSet<(i32, i32)> = std::collections::HashSet::new();
    let mut pending_set: std::collections::HashSet<(i32, i32)> = std::collections::HashSet::new();
    let mut selected_hotbar_slot: u8 = 0;
    let mut player_pos: (f64, f64, f64) = (0.0, 64.0, 0.0);
    let mut player_yaw: f32 = 0.0;
    let mut player_pitch: f32 = 0.0;

    'conn: loop {
        if state == JavaConnState::Play {
            while let Ok(Some((pkt_id, payload))) = try_decode_packet(&mut rx_buf) {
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
                    0x05 | 0x06 => {
                        // ChatCommand / ChatCommandSigned: el comando es el primer string.
                        if let Ok(raw_cmd) = read_string(&payload, &mut pos, 256) {
                            let trimmed = raw_cmd.trim();
                            if !trimmed.is_empty() {
                                let cmd = if trimmed.starts_with('/') {
                                    trimmed.to_string()
                                } else {
                                    format!("/{}", trimmed)
                                };
                                let reply = std::panic::catch_unwind(|| {
                                    dispatch_java_command(&cmd, &username)
                                })
                                .unwrap_or_else(|_| {
                                    "Error interno ejecutando el comando.".to_string()
                                });
                                for line in reply.lines() {
                                    let _ =
                                        write_half.write_all(&build_system_chat_packet(line)).await;
                                }
                            }
                        }
                    }
                    0x1a => {
                        let _ = read_i64_be(&payload, &mut pos);
                    }
                    0x1c..=0x1e => {
                        let mut new_pos = player_pos;
                        let mut new_yaw = player_yaw;
                        let mut new_pitch = player_pitch;
                        let mut valid = true;
                        if pkt_id == 0x1e {
                            match (
                                read_f32_be(&payload, &mut pos),
                                read_f32_be(&payload, &mut pos),
                            ) {
                                (Ok(yaw), Ok(pitch)) if yaw.is_finite() && pitch.is_finite() => {
                                    new_yaw = yaw;
                                    new_pitch = pitch;
                                }
                                _ => valid = false,
                            }
                        } else {
                            match (
                                read_f64_be(&payload, &mut pos),
                                read_f64_be(&payload, &mut pos),
                                read_f64_be(&payload, &mut pos),
                            ) {
                                (Ok(x), Ok(y), Ok(z))
                                    if x.is_finite() && y.is_finite() && z.is_finite() =>
                                {
                                    new_pos = (x, y, z);
                                }
                                _ => valid = false,
                            }
                            if valid && pkt_id == 0x1d {
                                match (
                                    read_f32_be(&payload, &mut pos),
                                    read_f32_be(&payload, &mut pos),
                                ) {
                                    (Ok(yaw), Ok(pitch))
                                        if yaw.is_finite() && pitch.is_finite() =>
                                    {
                                        new_yaw = yaw;
                                        new_pitch = pitch;
                                    }
                                    _ => valid = false,
                                }
                            }
                        }
                        if valid {
                            player_pos = new_pos;
                            player_yaw = new_yaw;
                            player_pitch = new_pitch;
                            if let Ok(mut map) = java_players().lock() {
                                if let Some(p) = map.get_mut(&peer_addr) {
                                    p.x = new_pos.0;
                                    p.y = new_pos.1;
                                    p.z = new_pos.2;
                                    p.yaw = new_yaw;
                                    p.pitch = new_pitch;
                                }
                            }
                            crate::bridge::cross_play_bus().publish(
                                crate::bridge::UnifiedEvent::PlayerMove {
                                    entity_id: entity_id_u64,
                                    x: new_pos.0,
                                    y: new_pos.1,
                                    z: new_pos.2,
                                    yaw: new_yaw,
                                    pitch: new_pitch,
                                    edition: crate::bridge::ClientEdition::Java,
                                },
                            );
                            let new_cx = (new_pos.0.floor() as i32).div_euclid(16);
                            let new_cz = (new_pos.2.floor() as i32).div_euclid(16);
                            if new_cx != center_cx || new_cz != center_cz {
                                center_cx = new_cx;
                                center_cz = new_cz;
                                let _ = write_half
                                    .write_all(&build_set_chunk_cache_center_packet(new_cx, new_cz))
                                    .await;
                                let old_pending = std::mem::take(&mut pending_chunks);
                                for c in old_pending {
                                    if (c.0 - new_cx).abs() <= chunk_radius + 1
                                        && (c.1 - new_cz).abs() <= chunk_radius + 1
                                    {
                                        pending_set.insert(c);
                                        pending_chunks.push_back(c);
                                    } else {
                                        pending_set.remove(&c);
                                    }
                                }
                                enqueue_java_chunk_square(
                                    new_cx,
                                    new_cz,
                                    chunk_radius,
                                    &loaded_chunks,
                                    &mut pending_chunks,
                                    &mut pending_set,
                                );
                                let mut to_forget = Vec::new();
                                for &(cx, cz) in loaded_chunks.iter() {
                                    if (cx - new_cx).abs() > chunk_radius + 1
                                        || (cz - new_cz).abs() > chunk_radius + 1
                                    {
                                        to_forget.push((cx, cz));
                                    }
                                }
                                for (cx, cz) in to_forget {
                                    let _ = write_half
                                        .write_all(&build_forget_level_chunk_packet(cx, cz))
                                        .await;
                                    loaded_chunks.remove(&(cx, cz));
                                }
                            }
                        }
                    }
                    0x27 => {
                        // Serverbound PlayerAction (block_dig): status, location, face, sequence.
                        let status = read_varint(&payload, &mut pos).ok();
                        let packed = read_i64_be(&payload, &mut pos).ok();
                        let _face = payload.get(pos).copied();
                        pos = pos.saturating_add(1);
                        let sequence = read_varint(&payload, &mut pos).ok();
                        if let (Some(status), Some(packed), Some(sequence)) =
                            (status, packed, sequence)
                        {
                            let (x, y, z) = crate::bridge::unpack_java_block_pos(packed);
                            let accepted = matches!(status, 0 | 2)
                                && (-63..=319).contains(&y)
                                && java_block_in_reach(
                                    player_pos.0,
                                    player_pos.1,
                                    player_pos.2,
                                    x,
                                    y,
                                    z,
                                );
                            if accepted {
                                let air = crate::runtime::air_block_runtime_id();
                                let java_state_id = apply_java_block_change(x, y, z, air);
                                crate::bridge::cross_play_bus().publish(
                                    crate::bridge::UnifiedEvent::BlockUpdate {
                                        x,
                                        y,
                                        z,
                                        bedrock_id: air,
                                        java_state_id,
                                        origin: crate::bridge::ClientEdition::Java,
                                        actor_entity_id: Some(entity_id_u64),
                                    },
                                );
                                let _ = write_half
                                    .write_all(&build_block_update_packet(x, y, z, java_state_id))
                                    .await;
                                let _ = write_half
                                    .write_all(&build_block_changed_ack_packet(sequence))
                                    .await;
                            } else if (0..=2).contains(&status) {
                                // Cancel dig / fuera de rango / fuera de alcance: resincronizar.
                                // status 3/4/5 (drop/swap) no tocan bloques: sin resync.
                                let java_state_id = java_state_at(x, y, z);
                                let _ = write_half
                                    .write_all(&build_block_update_packet(x, y, z, java_state_id))
                                    .await;
                                let _ = write_half
                                    .write_all(&build_block_changed_ack_packet(sequence))
                                    .await;
                            }
                        }
                    }
                    0x33 => {
                        // Serverbound SetCarriedItem (held_item_slot): i16 BE.
                        if let Ok(raw) = read_u16_be(&payload, &mut pos) {
                            selected_hotbar_slot = (raw as i16).clamp(0, 8) as u8;
                        }
                    }
                    0x3c => {
                        // Serverbound UseItemOn (block_place).
                        let hand = read_varint(&payload, &mut pos).ok();
                        let packed = read_i64_be(&payload, &mut pos).ok();
                        let face = read_varint(&payload, &mut pos).ok();
                        let _cursor_x = read_f32_be(&payload, &mut pos);
                        let _cursor_y = read_f32_be(&payload, &mut pos);
                        let _cursor_z = read_f32_be(&payload, &mut pos);
                        let _inside_block = payload.get(pos).copied();
                        pos = pos.saturating_add(1);
                        let _world_border_hit = payload.get(pos).copied();
                        pos = pos.saturating_add(1);
                        let sequence = read_varint(&payload, &mut pos).ok();
                        if let (Some(hand), Some(packed), Some(face), Some(sequence)) =
                            (hand, packed, face, sequence)
                        {
                            let (bx, by, bz) = crate::bridge::unpack_java_block_pos(packed);
                            let face_ok = (0..=5).contains(&face);
                            let (tx, ty, tz) = if face_ok {
                                match face {
                                    0 => (bx, by - 1, bz),
                                    1 => (bx, by + 1, bz),
                                    2 => (bx, by, bz - 1),
                                    3 => (bx, by, bz + 1),
                                    4 => (bx - 1, by, bz),
                                    5 => (bx + 1, by, bz),
                                    _ => (bx, by, bz),
                                }
                            } else {
                                (bx, by, bz)
                            };
                            let target_id = crate::runtime::world_store()
                                .lock()
                                .map(|s| s.get_block(tx, ty, tz))
                                .unwrap_or(0);
                            let accepted = face_ok
                                && (-64..=319).contains(&ty)
                                && java_block_in_reach(
                                    player_pos.0,
                                    player_pos.1,
                                    player_pos.2,
                                    tx,
                                    ty,
                                    tz,
                                )
                                && !java_player_intersects_block(
                                    player_pos.0,
                                    player_pos.1,
                                    player_pos.2,
                                    tx,
                                    ty,
                                    tz,
                                )
                                && java_block_is_replaceable(target_id);
                            if hand != 0 {
                                // Mano secundaria: no se coloca nada; solo se confirma el sequence.
                                let _ = write_half
                                    .write_all(&build_block_changed_ack_packet(sequence))
                                    .await;
                            } else if accepted {
                                let bedrock_id = java_hotbar_bedrock_id(selected_hotbar_slot);
                                let java_state_id = apply_java_block_change(tx, ty, tz, bedrock_id);
                                crate::bridge::cross_play_bus().publish(
                                    crate::bridge::UnifiedEvent::BlockUpdate {
                                        x: tx,
                                        y: ty,
                                        z: tz,
                                        bedrock_id,
                                        java_state_id,
                                        origin: crate::bridge::ClientEdition::Java,
                                        actor_entity_id: Some(entity_id_u64),
                                    },
                                );
                                let _ = write_half
                                    .write_all(&build_block_update_packet(
                                        tx,
                                        ty,
                                        tz,
                                        java_state_id,
                                    ))
                                    .await;
                                let _ = write_half
                                    .write_all(&build_block_changed_ack_packet(sequence))
                                    .await;
                            } else {
                                // Cara invalida, destino ocupado o fuera de alcance:
                                // resincronizar el bloque real y confirmar el sequence.
                                let (rx, ry, rz) =
                                    if face_ok { (tx, ty, tz) } else { (bx, by, bz) };
                                let java_state_id = java_state_at(rx, ry, rz);
                                let _ = write_half
                                    .write_all(&build_block_update_packet(
                                        rx,
                                        ry,
                                        rz,
                                        java_state_id,
                                    ))
                                    .await;
                                let _ = write_half
                                    .write_all(&build_block_changed_ack_packet(sequence))
                                    .await;
                            }
                        }
                    }
                    _ => {}
                }
            }
            tokio::select! {
                _ = chunk_tick.tick(), if !pending_chunks.is_empty() => {
                    for _ in 0..4 {
                        let Some((cx, cz)) = pending_chunks.pop_front() else {
                            break;
                        };
                        let cpkt_opt = crate::runtime::chunk_payload_cache()
                            .lock()
                            .ok()
                            .and_then(|mut c| {
                                c.get(0, cx, cz, crate::world::ChunkCacheFormat::Java)
                            })
                            .or_else(|| {
                                let built = crate::runtime::world_store()
                                    .lock()
                                    .ok()
                                    .map(|store| build_level_chunk_with_light_packet(cx, cz, &store));
                                if let Some(ref bytes) = built {
                                    if let Ok(mut c) = crate::runtime::chunk_payload_cache().lock() {
                                        c.insert(
                                            0,
                                            cx,
                                            cz,
                                            crate::world::ChunkCacheFormat::Java,
                                            bytes.clone(),
                                        );
                                    }
                                }
                                built
                            });
                        if let Some(cpkt) = cpkt_opt {
                            if write_half.write_all(&cpkt).await.is_err() {
                                break 'conn;
                            }
                            loaded_chunks.insert((cx, cz));
                            pending_set.remove(&(cx, cz));
                        }
                    }
                }
                _ = keepalive_tick.tick() => {
                    let ka_id = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_millis() as i64)
                        .unwrap_or(1);
                    if write_half.write_all(&build_keep_alive_packet(ka_id)).await.is_err() {
                        break;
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
                                if write_half.write_all(&build_system_chat_packet(&line)).await.is_err() {
                                    break;
                                }
                            }
                            crate::bridge::UnifiedEvent::BlockUpdate { x, y, z, java_state_id, actor_entity_id, .. } => {
                                if actor_entity_id != Some(entity_id_u64)
                                    && write_half.write_all(&build_block_update_packet(x, y, z, java_state_id)).await.is_err()
                                {
                                    break;
                                }
                            }
                            crate::bridge::UnifiedEvent::PlayerJoin { entity_id: eid, uuid: u, username: uname, x, y, z, .. } if eid != entity_id_u64 => {
                                let _ = write_half.write_all(&build_player_info_update_add_packet(&u, &uname)).await;
                                let _ = write_half.write_all(&build_add_player_entity_packet(eid as i32, &u, x, y, z)).await;
                            }
                            crate::bridge::UnifiedEvent::PlayerMove { entity_id: eid, x, y, z, yaw, pitch, .. } if eid != entity_id_u64 => {
                                let _ = write_half.write_all(&build_teleport_entity_packet(eid as i32, x, y, z, yaw, pitch)).await;
                                let _ = write_half.write_all(&build_set_head_rotation_packet(eid as i32, yaw)).await;
                            }
                            crate::bridge::UnifiedEvent::PlayerLeave { entity_id: eid, uuid: leaver, .. } if eid != entity_id_u64 => {
                                let _ = write_half.write_all(&build_remove_entities_packet(eid as i32)).await;
                                let _ = write_half.write_all(&build_player_info_remove_packet(&leaver)).await;
                            }
                            _ => {}
                        }
                    }
                }
                read_res = tokio::time::timeout(
                    std::time::Duration::from_secs(30),
                    read_half.read_into(&mut rx_buf),
                ) => {
                    match read_res {
                        Ok(Ok(n)) if n > 0 => {}
                        _ => break 'conn,
                    }
                }
            }
            continue;
        }

        let (pkt_id, payload) = loop {
            match try_decode_packet(&mut rx_buf) {
                Ok(Some(pkt)) => break pkt,
                Ok(None) => {
                    let Ok(Ok(n)) = tokio::time::timeout(
                        std::time::Duration::from_secs(30),
                        read_half.read_into(&mut rx_buf),
                    )
                    .await
                    else {
                        break 'conn;
                    };
                    if n == 0 {
                        break 'conn;
                    }
                }
                Err(_) => break 'conn,
            }
        };
        let mut pos = 0usize;

        match state {
            JavaConnState::Handshaking => {
                if pkt_id != 0x00 {
                    break;
                }
                let Ok(proto) = read_varint(&payload, &mut pos) else {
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
                if next_state == 2 && proto != JAVA_PROTOCOL_VERSION {
                    let profile = crate::runtime::active_engine_profile();
                    if profile.via_version_enabled {
                        log::info!(
                            "[ViaVersion] Cliente Java proto {} aceptado (servidor {} {})",
                            proto,
                            profile.java_flavor_label(),
                            profile.java_version
                        );
                    } else {
                        log::warn!(
                            "[JavaLogin] Cliente proto {} rechazado (esperado {}, ViaVersion desactivado)",
                            proto,
                            JAVA_PROTOCOL_VERSION
                        );
                        break;
                    }
                }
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
                    if write_half.write_all(&resp).await.is_err() {
                        break;
                    }
                }
                0x01 => {
                    let Ok(ts) = read_i64_be(&payload, &mut pos) else {
                        break;
                    };
                    let _ = write_half.write_all(&build_pong_packet(ts)).await;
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
                        let _ = write_half.write_all(&encode_packet(0x00, &dp)).await;
                        break 'conn;
                    }
                    let valid_name = (3..=16).contains(&name.len())
                        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
                    if online_mode && !valid_name {
                        let reason =
                            r#"{"text":"Nombre de usuario Java inválido para online_mode."}"#;
                        let mut dp = Vec::with_capacity(reason.len() + 8);
                        write_string(reason, &mut dp);
                        let _ = write_half.write_all(&encode_packet(0x00, &dp)).await;
                        break 'conn;
                    }
                    username = name;
                    uuid = offline_uuid_v3(&username);
                    if online_mode {
                        log::warn!(
                            "[Java Auth] online_mode rechazado (fail-closed): handshake RSA/AES-CFB8 completo requerido para {}",
                            username
                        );
                        let reason = r#"{"text":"online_mode Java requiere handshake RSA/AES-CFB8 completo."}"#;
                        let mut dp = Vec::with_capacity(reason.len() + 8);
                        write_string(reason, &mut dp);
                        let _ = write_half.write_all(&encode_packet(0x00, &dp)).await;
                        break 'conn;
                    } else {
                        login_started = true;
                        let resp = build_login_finished_packet(&uuid, &username);
                        if write_half.write_all(&resp).await.is_err() {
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
                    if enc_resp.verify_token != expected_tok || enc_resp.shared_secret.len() != 16 {
                        let reason = r#"{"text":"Verificación de cifrado Java fallida."}"#;
                        let mut dp = Vec::with_capacity(reason.len() + 8);
                        write_string(reason, &mut dp);
                        let _ = write_half.write_all(&encode_packet(0x00, &dp)).await;
                        break 'conn;
                    }
                    if verify_mojang_online_mode_hook(
                        true,
                        &username,
                        "",
                        &enc_resp.shared_secret,
                        &pending_online_pubkey,
                    )
                    .is_err()
                    {
                        break 'conn;
                    }
                    let mut k = [0u8; 16];
                    k.copy_from_slice(&enc_resp.shared_secret);
                    let cipher = JavaCfb8Cipher::new(k);
                    read_half.cipher = Some(cipher.clone());
                    write_half.cipher = Some(cipher);
                    login_started = true;
                    let resp = build_login_finished_packet(&uuid, &username);
                    if write_half.write_all(&resp).await.is_err() {
                        break 'conn;
                    }
                }
                0x03 => {
                    if !login_started || username.is_empty() {
                        break 'conn;
                    }
                    state = JavaConnState::Configuration;
                    let profile = crate::runtime::active_engine_profile();
                    let jpack = crate::packs::active_java_pack();
                    let brand_lbl = if !jpack.brand.trim().is_empty() {
                        jpack.brand.as_str()
                    } else {
                        profile.java_flavor_label()
                    };
                    let ver_lbl = if !jpack.game_version.trim().is_empty() {
                        jpack.game_version.as_str()
                    } else {
                        profile.java_version.as_str()
                    };
                    let brand = format!(
                        "BedrockDroid-RS Java Native Beta 1.21.4 (proto {}) ({} {})",
                        JAVA_PROTOCOL_VERSION, brand_lbl, ver_lbl
                    );
                    if write_half
                        .write_all(&build_brand_custom_payload_packet(&brand))
                        .await
                        .is_err()
                    {
                        break 'conn;
                    }
                    if write_half
                        .write_all(&build_known_packs_packet())
                        .await
                        .is_err()
                    {
                        break 'conn;
                    }
                    for reg_pkt in build_registry_data_packets() {
                        if write_half.write_all(&reg_pkt).await.is_err() {
                            break 'conn;
                        }
                    }
                    if write_half
                        .write_all(&build_finish_configuration_packet())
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
                    let spawn_y = crate::runtime::world_io::current_world_spawn_y();
                    player_pos = (0.0, f64::from(spawn_y), 0.0);
                    if let Ok(mut map) = java_players().lock() {
                        map.insert(
                            peer_addr,
                            JavaPlayerInfo {
                                entity_id,
                                username: username.clone(),
                                uuid,
                                x: 0.0,
                                y: f64::from(spawn_y),
                                z: 0.0,
                                yaw: 0.0,
                                pitch: 0.0,
                            },
                        );
                    }
                    if write_half
                        .write_all(&build_login_play_packet(
                            entity_id,
                            max_players,
                            view_distance,
                        ))
                        .await
                        .is_err()
                    {
                        break;
                    }
                    if write_half
                        .write_all(&build_sync_player_position_packet(
                            1,
                            0.0,
                            f64::from(spawn_y),
                            0.0,
                        ))
                        .await
                        .is_err()
                    {
                        break;
                    }
                    if write_half
                        .write_all(&build_keep_alive_packet(1))
                        .await
                        .is_err()
                    {
                        break;
                    }
                    let _ = write_half
                        .write_all(&build_game_event_packet(13, 0.0))
                        .await;
                    let _ = write_half
                        .write_all(&build_set_chunk_cache_center_packet(0, 0))
                        .await;
                    let _ = write_half
                        .write_all(&build_set_default_spawn_position_packet(0, spawn_y - 1, 0))
                        .await;
                    enqueue_java_chunk_square(
                        0,
                        0,
                        chunk_radius,
                        &loaded_chunks,
                        &mut pending_chunks,
                        &mut pending_set,
                    );
                    for existing in crate::bridge::list_online_players() {
                        if existing.entity_id != entity_id_u64 {
                            let _ = write_half
                                .write_all(&build_player_info_update_add_packet(
                                    &existing.uuid,
                                    &existing.username,
                                ))
                                .await;
                            let _ = write_half
                                .write_all(&build_add_player_entity_packet(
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
                        y: f64::from(spawn_y),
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
                            y: f64::from(spawn_y),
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

/// Valida estructura ASN.1 DER X.509 `SubjectPublicKeyInfo` para clave RSA-1024+ (rechaza stubs).
pub fn validate_rsa_1024_spki_der(der: &[u8]) -> Result<(), String> {
    // Mínimo ~150 bytes para RSA-1024 SPKI DER (header 24 bytes + modulus 128 bytes + exponent)
    if der.len() < 150 || der[0] != 0x30 {
        return Err("X.509 SPKI DER RSA inválido o demasiado corto (<1024 bits)".to_string());
    }
    // OID rsaEncryption: 1.2.840.113549.1.1.1 -> 06 09 2a 86 48 86 f7 0d 01 01 01
    const RSA_OID: [u8; 11] = [
        0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01,
    ];
    if !der.windows(RSA_OID.len()).any(|w| w == RSA_OID) {
        return Err("X.509 SPKI DER sin OID rsaEncryption".to_string());
    }
    if !der.contains(&0x03) {
        return Err("X.509 SPKI DER sin BIT STRING de clave pública".to_string());
    }
    Ok(())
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
    if username.trim().is_empty() || shared_secret.len() != 16 || pubkey_der.is_empty() {
        return Err("Parámetros de handshake Java incompletos para online_mode".to_string());
    }
    validate_rsa_1024_spki_der(pubkey_der)?;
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

        // Offline mode mantiene None (UUID v3); online_mode rechaza stubs de 2 bytes y acepta SPKI RSA-1024+
        assert_eq!(
            verify_mojang_online_mode_hook(false, "Steve", "", &[0x11; 16], &[0x30, 0x01]).unwrap(),
            None
        );
        assert!(
            verify_mojang_online_mode_hook(true, "Steve", "", &[0x11; 16], &[0x30, 0x01]).is_err()
        );

        let mut spki_rsa1024 = vec![
            0x30, 0x81, 0x9f, 0x30, 0x0d, 0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01,
            0x01, 0x01, 0x05, 0x00, 0x03, 0x81, 0x8d, 0x00,
        ];
        spki_rsa1024.resize(162, 0xab);
        let url =
            verify_mojang_online_mode_hook(true, "Steve", "", &[0x11; 16], &spki_rsa1024).unwrap();
        assert!(url.as_deref().is_some_and(|u| u.starts_with(
            "https://sessionserver.mojang.com/session/minecraft/hasJoined?username=Steve&serverId="
        )));

        // JavaCfb8Cipher roundtrip byte-by-byte y multi-bloque
        let key = [0x42u8; 16];
        let mut enc = JavaCfb8Cipher::new(key);
        let mut dec = JavaCfb8Cipher::new(key);
        let msg = b"Minecraft Java 1.21.4 AES-128-CFB8 stream cipher payload 1234567890!";
        let mut buf = msg.to_vec();
        enc.encrypt_in_place(&mut buf);
        assert_ne!(buf.as_slice(), msg.as_slice());
        dec.decrypt_in_place(&mut buf);
        assert_eq!(buf.as_slice(), msg.as_slice());
    }

    #[allow(clippy::await_holding_lock)]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn java_dynamic_chunk_streaming_loads_new_chunks_and_forgets_distant() {
        let _guard = crate::runtime::tests::GLOBAL_WORLD_TEST_MUTEX
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let srv = tokio::spawn(async move {
            if let Ok((sock, peer)) = listener.accept().await {
                handle_java_connection(sock, peer, "ChunkTest".into(), 10, 2).await;
            }
        });

        let mut c = join_java_play(addr).await;

        // Drenar el anillo inicial (radio 2 => hasta 25 chunks); 9 bastan para luego olvidar.
        let mut initial_chunks = 0usize;
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(90);
        while initial_chunks < 9 && tokio::time::Instant::now() < deadline {
            let Ok(Ok((id, _))) =
                tokio::time::timeout(std::time::Duration::from_secs(20), read_packet(&mut c)).await
            else {
                break;
            };
            if id == 0x28 {
                initial_chunks += 1;
            }
        }
        assert!(
            initial_chunks >= 9,
            "no llegaron chunks iniciales suficientes"
        );

        // Caminar 10 chunks en X: MovePlayerPos (0x1c).
        let mut mv = Vec::new();
        mv.extend_from_slice(&160.0f64.to_be_bytes());
        mv.extend_from_slice(&64.0f64.to_be_bytes());
        mv.extend_from_slice(&0.0f64.to_be_bytes());
        mv.push(1); // on_ground
        c.write_all(&encode_packet(0x1c, &mv)).await.unwrap();

        let mut saw_center = false;
        let mut saw_new_outside = false;
        let mut forgotten: Vec<(i32, i32)> = Vec::new();
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(90);
        while (!saw_center || forgotten.is_empty() || !saw_new_outside)
            && tokio::time::Instant::now() < deadline
        {
            let Ok(Ok((id, payload))) =
                tokio::time::timeout(std::time::Duration::from_secs(20), read_packet(&mut c)).await
            else {
                break;
            };
            match id {
                0x58 => {
                    let mut p = 0;
                    let cx = read_varint(&payload, &mut p).unwrap_or(i32::MIN);
                    let cz = read_varint(&payload, &mut p).unwrap_or(i32::MIN);
                    if cx == 10 && cz == 0 {
                        saw_center = true;
                    }
                }
                0x22 => {
                    if payload.len() >= 8 {
                        let cz = i32::from_be_bytes(payload[0..4].try_into().unwrap());
                        let cx = i32::from_be_bytes(payload[4..8].try_into().unwrap());
                        forgotten.push((cx, cz));
                    }
                }
                0x28 if payload.len() >= 8 => {
                    let cx = i32::from_be_bytes(payload[0..4].try_into().unwrap());
                    let cz = i32::from_be_bytes(payload[4..8].try_into().unwrap());
                    if cx.abs() > 2 || cz.abs() > 2 {
                        saw_new_outside = true;
                    }
                }
                _ => {}
            }
        }

        assert!(saw_center, "falto SetChunkCacheCenter (0x58) con cx=10");
        assert!(
            saw_new_outside,
            "no llegaron LevelChunkWithLight fuera del 5x5 inicial"
        );
        assert!(
            !forgotten.is_empty(),
            "no llego ForgetLevelChunk (0x22) al alejarse"
        );
        assert!(
            forgotten.iter().any(|&(cx, _cz)| (cx - 10).abs() > 3),
            "los chunks olvidados no estan fuera de radius+1: {:?}",
            forgotten
        );
        drop(c);
        let _ = srv.await;
    }

    #[allow(clippy::await_holding_lock)]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn java_break_and_place_block_updates_world_store_and_publishes_cross_play_event() {
        let _guard = crate::runtime::tests::GLOBAL_WORLD_TEST_MUTEX
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let srv = tokio::spawn(async move {
            if let Ok((sock, peer)) = listener.accept().await {
                handle_java_connection(sock, peer, "BlockTest".into(), 10, 2).await;
            }
        });

        let spawn_y = crate::runtime::world_io::current_world_spawn_y();
        let (bx, by, bz) = (2i32, spawn_y - 1, 0i32);
        let (px, py, pz) = (bx, spawn_y, bz);
        let original_break = crate::runtime::world_store()
            .lock()
            .map(|s| s.get_block(bx, by, bz))
            .unwrap_or(0);
        let original_place = crate::runtime::world_store()
            .lock()
            .map(|s| s.get_block(px, py, pz))
            .unwrap_or(0);

        let mut c = join_java_play(addr).await;
        let mut rx = crate::bridge::cross_play_bus().subscribe();

        // Romper: PlayerAction (0x27) status=0, pos=(2,spawn_y-1,0), face=1, sequence=77.
        let mut brk = Vec::new();
        write_varint(0, &mut brk);
        brk.extend_from_slice(&crate::bridge::pack_java_block_pos(bx, by, bz).to_be_bytes());
        brk.push(1);
        write_varint(77, &mut brk);
        c.write_all(&encode_packet(0x27, &brk)).await.unwrap();

        let mut saw_break_ack = false;
        let mut saw_break_update = false;
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(90);
        while (!saw_break_ack || !saw_break_update) && tokio::time::Instant::now() < deadline {
            let Ok(Ok((id, payload))) =
                tokio::time::timeout(std::time::Duration::from_secs(20), read_packet(&mut c)).await
            else {
                break;
            };
            if id == 0x05 {
                let mut p = 0;
                if read_varint(&payload, &mut p).ok() == Some(77) {
                    saw_break_ack = true;
                }
            } else if id == 0x09 && payload.len() >= 9 {
                let packed = i64::from_be_bytes(payload[0..8].try_into().unwrap());
                if crate::bridge::unpack_java_block_pos(packed) == (bx, by, bz) {
                    saw_break_update = true;
                }
            }
        }
        assert!(
            saw_break_ack,
            "falto BlockChangedAck (0x05) con sequence 77"
        );
        assert!(saw_break_update, "falto BlockUpdate (0x09) del bloque roto");
        let air = crate::runtime::air_block_runtime_id();
        assert_eq!(
            crate::runtime::world_store()
                .lock()
                .map(|s| s.get_block(bx, by, bz))
                .unwrap_or(u32::MAX),
            air,
            "world_store no refleja el bloque roto"
        );
        let mut bus_break = false;
        while let Ok(ev) = rx.try_recv() {
            if let crate::bridge::UnifiedEvent::BlockUpdate {
                x, y, z, origin, ..
            } = ev
            {
                if (x, y, z) == (bx, by, bz) && origin == crate::bridge::ClientEdition::Java {
                    bus_break = true;
                }
            }
        }
        assert!(
            bus_break,
            "no se publico UnifiedEvent::BlockUpdate del break"
        );

        // Colocar: SetCarriedItem slot 0 (cobblestone) + UseItemOn sobre la cara superior del hueco.
        let mut slot = Vec::new();
        slot.extend_from_slice(&0i16.to_be_bytes());
        c.write_all(&encode_packet(0x33, &slot)).await.unwrap();
        let mut place = Vec::new();
        write_varint(0, &mut place); // hand
        place.extend_from_slice(&crate::bridge::pack_java_block_pos(bx, by, bz).to_be_bytes());
        write_varint(1, &mut place); // face = +Y
        place.extend_from_slice(&0.5f32.to_be_bytes());
        place.extend_from_slice(&0.5f32.to_be_bytes());
        place.extend_from_slice(&0.5f32.to_be_bytes());
        place.push(0); // inside_block
        place.push(0); // world_border_hit
        write_varint(78, &mut place);
        c.write_all(&encode_packet(0x3c, &place)).await.unwrap();

        let mut saw_place_ack = false;
        let mut saw_place_update = false;
        let mut place_ids: Vec<i32> = Vec::new();
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(90);
        while (!saw_place_ack || !saw_place_update) && tokio::time::Instant::now() < deadline {
            let Ok(Ok((id, payload))) =
                tokio::time::timeout(std::time::Duration::from_secs(20), read_packet(&mut c)).await
            else {
                break;
            };
            place_ids.push(id);
            if id == 0x05 {
                let mut p = 0;
                if read_varint(&payload, &mut p).ok() == Some(78) {
                    saw_place_ack = true;
                }
            } else if id == 0x09 && payload.len() >= 9 {
                let packed = i64::from_be_bytes(payload[0..8].try_into().unwrap());
                if crate::bridge::unpack_java_block_pos(packed) == (px, py, pz) {
                    saw_place_update = true;
                }
            }
        }
        assert!(
            saw_place_ack,
            "falto BlockChangedAck (0x05) con sequence 78; ids={:?} srv_finished={}",
            place_ids,
            srv.is_finished()
        );
        assert!(
            saw_place_update,
            "falto BlockUpdate (0x09) del bloque colocado"
        );

        let cobble = crate::redstone::block_state_hash_nbtx_props("minecraft:cobblestone", &[]);
        assert_eq!(
            crate::runtime::world_store()
                .lock()
                .map(|s| s.get_block(px, py, pz))
                .unwrap_or(u32::MAX),
            cobble,
            "world_store no refleja el bloque colocado"
        );
        let mut bus_place = false;
        while let Ok(ev) = rx.try_recv() {
            if let crate::bridge::UnifiedEvent::BlockUpdate {
                x, y, z, origin, ..
            } = ev
            {
                if (x, y, z) == (px, py, pz) && origin == crate::bridge::ClientEdition::Java {
                    bus_place = true;
                }
            }
        }
        assert!(
            bus_place,
            "no se publico UnifiedEvent::BlockUpdate del place"
        );

        // Rechazo: romper bedrock en y=-64 debe responder Ack 79 + resync, sin mutar el mundo.
        let bedrock = crate::runtime::world_store()
            .lock()
            .map(|s| s.get_block(0, -64, 0))
            .unwrap_or(0);
        let mut bad = Vec::new();
        write_varint(0, &mut bad);
        bad.extend_from_slice(&crate::bridge::pack_java_block_pos(0, -64, 0).to_be_bytes());
        bad.push(1);
        write_varint(79, &mut bad);
        c.write_all(&encode_packet(0x27, &bad)).await.unwrap();
        let mut saw_reject_ack = false;
        let mut saw_reject_resync = false;
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(90);
        while (!saw_reject_ack || !saw_reject_resync) && tokio::time::Instant::now() < deadline {
            let Ok(Ok((id, payload))) =
                tokio::time::timeout(std::time::Duration::from_secs(20), read_packet(&mut c)).await
            else {
                break;
            };
            if id == 0x05 {
                let mut p = 0;
                if read_varint(&payload, &mut p).ok() == Some(79) {
                    saw_reject_ack = true;
                }
            } else if id == 0x09 && payload.len() >= 8 {
                let packed = i64::from_be_bytes(payload[0..8].try_into().unwrap());
                if crate::bridge::unpack_java_block_pos(packed) == (0, -64, 0) {
                    saw_reject_resync = true;
                }
            }
        }
        assert!(saw_reject_ack, "falto Ack del break rechazado (seq 79)");
        assert!(
            saw_reject_resync,
            "falto BlockUpdate de resync tras break rechazado"
        );
        assert_eq!(
            crate::runtime::world_store()
                .lock()
                .map(|s| s.get_block(0, -64, 0))
                .unwrap_or(u32::MAX),
            bedrock,
            "un break rechazado no debe mutar el mundo"
        );

        // Restaurar el mundo para no contaminar otros tests.
        if let Ok(mut store) = crate::runtime::world_store().lock() {
            store.set_block(bx, by, bz, original_break);
            store.set_block(px, py, pz, original_place);
        }
        if let Ok(mut cache) = crate::runtime::chunk_payload_cache().lock() {
            cache.invalidate_block(0, bx, bz);
            cache.invalidate_block(0, px, pz);
        }
        drop(c);
        let _ = srv.await;
    }

    async fn join_java_play(addr: std::net::SocketAddr) -> tokio::net::TcpStream {
        let mut c = tokio::net::TcpStream::connect(addr).await.unwrap();
        let mut hs = Vec::new();
        write_varint(JAVA_PROTOCOL_VERSION, &mut hs);
        write_string("127.0.0.1", &mut hs);
        hs.extend_from_slice(&25565u16.to_be_bytes());
        write_varint(2, &mut hs);
        c.write_all(&encode_packet(0x00, &hs)).await.unwrap();

        let mut hello = Vec::new();
        write_string("JavaTester", &mut hello);
        hello.extend_from_slice(&[0u8; 16]);
        c.write_all(&encode_packet(0x00, &hello)).await.unwrap();

        loop {
            let (id, _) = read_packet(&mut c).await.unwrap();
            if id == 0x02 {
                break;
            }
        }
        c.write_all(&encode_packet(0x03, &[])).await.unwrap();
        loop {
            let (id, _) = read_packet(&mut c).await.unwrap();
            if id == 0x03 {
                break;
            }
        }
        c.write_all(&encode_packet(0x03, &[])).await.unwrap();
        loop {
            let (id, _) = read_packet(&mut c).await.unwrap();
            if id == 0x2c {
                break;
            }
        }
        loop {
            let (id, _) = read_packet(&mut c).await.unwrap();
            if id == 0x42 {
                break;
            }
        }
        c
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
    fn java_incremental_frame_decoder_preserves_partial_packets() {
        let full = encode_packet(0x07, b"hi");
        let mut buf = full[..2].to_vec();
        assert_eq!(try_decode_packet(&mut buf).unwrap(), None);
        assert_eq!(buf.len(), 2);
        buf.extend_from_slice(&full[2..]);
        let (pkt_id, payload) = try_decode_packet(&mut buf).unwrap().unwrap();
        assert_eq!(pkt_id, 0x07);
        assert_eq!(payload, b"hi");
        assert!(buf.is_empty());
    }

    #[test]
    fn java_status_response_reflects_engine_profile_flavor_and_version() {
        let prof = crate::runtime::EngineProfile {
            java_flavor: "PURPUR".to_string(),
            java_version: "1.21.1".to_string(),
            ..Default::default()
        };
        crate::runtime::set_active_engine_profile(prof);

        let jpack = crate::packs::JavaEditionPack {
            brand: "Purpur".to_string(),
            game_version: "1.21.1".to_string(),
            ..Default::default()
        };
        crate::packs::set_active_java_pack(jpack);

        let pkt = build_status_response_packet("Test MOTD", 20, 1);
        let text = String::from_utf8_lossy(&pkt);
        assert!(text.contains("Purpur 1.21.1"), "status={}", text);

        crate::packs::set_active_java_pack(crate::packs::JavaEditionPack::default());
        crate::runtime::set_active_engine_profile(crate::runtime::EngineProfile::default());
    }

    #[test]
    fn java_hotbar_blocks_roundtrip_distinct_non_stone_java_states() {
        let mut states = Vec::new();
        for slot in 0..9u8 {
            let bedrock = java_hotbar_bedrock_id(slot);
            let java = crate::bridge::bedrock_to_java_block(bedrock);
            assert!(java > 0, "slot {slot} produjo java_state_id={java}");
            states.push(java);
        }
        // Orden: 0 cobblestone, 1 oak_planks, 2 dirt, 3 stone, 4 glass, 5 oak_log,
        // 6 sandstone, 7 bricks, 8 torch.
        assert_eq!(states[3], 1, "el slot de stone debe mapear a 1");
        for (slot, &state) in states.iter().enumerate() {
            if slot != 3 {
                assert_ne!(state, 1, "slot {slot} cayo al fallback stone (1)");
            }
        }
        let unique: std::collections::HashSet<i32> = states.iter().copied().collect();
        assert_eq!(
            unique.len(),
            9,
            "los 9 slots deben ser estados distintos: {states:?}"
        );
    }

    fn parse_system_chat(payload: &[u8]) -> Option<String> {
        if payload.first().copied() != Some(0x08) || payload.len() < 3 {
            return None;
        }
        let len = u16::from_be_bytes([payload[1], payload[2]]) as usize;
        String::from_utf8(payload.get(3..3 + len)?.to_vec()).ok()
    }

    async fn wait_player_move(
        rx: &mut tokio::sync::broadcast::Receiver<crate::bridge::UnifiedEvent>,
        yaw: f32,
        pitch: f32,
    ) -> bool {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        while tokio::time::Instant::now() < deadline {
            let Ok(Ok(ev)) =
                tokio::time::timeout(std::time::Duration::from_millis(500), rx.recv()).await
            else {
                continue;
            };
            if let crate::bridge::UnifiedEvent::PlayerMove {
                yaw: got_yaw,
                pitch: got_pitch,
                edition: crate::bridge::ClientEdition::Java,
                ..
            } = ev
            {
                if (got_yaw - yaw).abs() < 0.01 && (got_pitch - pitch).abs() < 0.01 {
                    return true;
                }
            }
        }
        false
    }

    #[test]
    fn java_entity_packets_match_1_21_4_wire_layout() {
        let uuid = [0xABu8; 16];
        let add = build_add_player_entity_packet_rot(42, &uuid, 1.5, 64.0, -2.5, 90.0, 45.0, 90.0);
        let mut p = 0usize;
        let len = read_varint(&add, &mut p).unwrap() as usize;
        assert_eq!(len, add.len() - p);
        assert_eq!(read_varint(&add, &mut p).unwrap(), 0x01);
        assert_eq!(read_varint(&add, &mut p).unwrap(), 42);
        assert_eq!(&add[p..p + 16], &uuid);
        p += 16;
        assert_eq!(read_varint(&add, &mut p).unwrap(), 148);
        assert_eq!(read_f64_be(&add, &mut p).unwrap(), 1.5);
        assert_eq!(read_f64_be(&add, &mut p).unwrap(), 64.0);
        assert_eq!(read_f64_be(&add, &mut p).unwrap(), -2.5);
        assert_eq!(add[p] as i8, 32); // pitch 45
        p += 1;
        assert_eq!(add[p] as i8, 64); // yaw 90
        p += 1;
        assert_eq!(add[p] as i8, 64); // head yaw 90
        p += 1;
        assert_eq!(read_varint(&add, &mut p).unwrap(), 0);
        assert_eq!(&add[p..p + 6], &[0u8; 6]);
        p += 6;
        assert_eq!(p, add.len());

        let tp = build_teleport_entity_packet_ex(9, 1.0, 2.0, 3.0, 90.0, -45.0, true);
        let mut p = 0usize;
        let len = read_varint(&tp, &mut p).unwrap() as usize;
        assert_eq!(len, tp.len() - p);
        assert_eq!(read_varint(&tp, &mut p).unwrap(), 0x77);
        assert_eq!(read_varint(&tp, &mut p).unwrap(), 9);
        assert_eq!(read_f64_be(&tp, &mut p).unwrap(), 1.0);
        assert_eq!(read_f64_be(&tp, &mut p).unwrap(), 2.0);
        assert_eq!(read_f64_be(&tp, &mut p).unwrap(), 3.0);
        assert_eq!(read_f64_be(&tp, &mut p).unwrap(), 0.0);
        assert_eq!(read_f64_be(&tp, &mut p).unwrap(), 0.0);
        assert_eq!(read_f64_be(&tp, &mut p).unwrap(), 0.0);
        assert_eq!(read_f32_be(&tp, &mut p).unwrap(), 90.0);
        assert_eq!(read_f32_be(&tp, &mut p).unwrap(), -45.0);
        let flags = u32::from_be_bytes(tp[p..p + 4].try_into().unwrap());
        assert_eq!(flags, 0);
        p += 4;
        assert_eq!(tp[p], 1);
        p += 1;
        assert_eq!(p, tp.len());

        let head = build_set_head_rotation_packet(9, 180.0);
        let mut p = 0usize;
        let len = read_varint(&head, &mut p).unwrap() as usize;
        assert_eq!(len, head.len() - p);
        assert_eq!(read_varint(&head, &mut p).unwrap(), 0x4d);
        assert_eq!(read_varint(&head, &mut p).unwrap(), 9);
        assert_eq!(head[p] as i8, -128);

        let remove = build_player_info_remove_packet(&uuid);
        let mut p = 0usize;
        let len = read_varint(&remove, &mut p).unwrap() as usize;
        assert_eq!(len, remove.len() - p);
        assert_eq!(read_varint(&remove, &mut p).unwrap(), 0x3f);
        assert_eq!(read_varint(&remove, &mut p).unwrap(), 1);
        assert_eq!(&remove[p..p + 16], &uuid);
    }

    #[allow(clippy::await_holding_lock)]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn java_move_pos_rot_and_rot_publish_real_yaw_pitch() {
        let _guard = crate::runtime::tests::GLOBAL_WORLD_TEST_MUTEX
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let srv = tokio::spawn(async move {
            if let Ok((sock, peer)) = listener.accept().await {
                handle_java_connection(sock, peer, "RotTest".into(), 10, 2).await;
            }
        });
        let c = join_java_play(addr).await;
        let mut rx = crate::bridge::cross_play_bus().subscribe();
        // Drenar chunks del servidor para que su write_all no bloquee el read loop.
        let (mut rh, mut wh) = c.into_split();
        let drain = tokio::spawn(async move { while read_packet(&mut rh).await.is_ok() {} });

        let mut mv = Vec::new();
        mv.extend_from_slice(&10.0f64.to_be_bytes());
        mv.extend_from_slice(&64.0f64.to_be_bytes());
        mv.extend_from_slice(&5.0f64.to_be_bytes());
        mv.extend_from_slice(&90.0f32.to_be_bytes());
        mv.extend_from_slice(&45.0f32.to_be_bytes());
        mv.push(1);
        wh.write_all(&encode_packet(0x1d, &mv)).await.unwrap();
        assert!(
            wait_player_move(&mut rx, 90.0, 45.0).await,
            "0x1d no propago yaw/pitch reales"
        );

        let mut rot = Vec::new();
        rot.extend_from_slice(&180.0f32.to_be_bytes());
        rot.extend_from_slice(&(-10.0f32).to_be_bytes());
        rot.push(1);
        wh.write_all(&encode_packet(0x1e, &rot)).await.unwrap();
        assert!(
            wait_player_move(&mut rx, 180.0, -10.0).await,
            "0x1e no propago la nueva rotacion"
        );
        drop(wh);
        drain.abort();
        let _ = srv.await;
    }

    #[allow(clippy::await_holding_lock)]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn java_chat_command_executes_and_replies_via_system_chat() {
        let _guard = crate::runtime::tests::GLOBAL_WORLD_TEST_MUTEX
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let previous_seed = crate::runtime::server_config()
            .lock()
            .map(|c| c.level_seed)
            .unwrap_or(12345);
        if let Ok(mut cfg) = crate::runtime::server_config().lock() {
            cfg.level_seed = 424242;
        }
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let srv = tokio::spawn(async move {
            if let Ok((sock, peer)) = listener.accept().await {
                handle_java_connection(sock, peer, "CmdTest".into(), 10, 2).await;
            }
        });
        let mut c = join_java_play(addr).await;

        let mut help = Vec::new();
        write_string("/help", &mut help);
        c.write_all(&encode_packet(0x05, &help)).await.unwrap();
        let mut seed = Vec::new();
        write_string("seed", &mut seed); // sin slash: debe normalizarse
        c.write_all(&encode_packet(0x06, &seed)).await.unwrap();

        let mut saw_help = false;
        let mut saw_seed = false;
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(10);
        while (!saw_help || !saw_seed) && tokio::time::Instant::now() < deadline {
            let Ok(Ok((id, payload))) =
                tokio::time::timeout(std::time::Duration::from_secs(5), read_packet(&mut c)).await
            else {
                break;
            };
            if id == 0x73 {
                if let Some(text) = parse_system_chat(&payload) {
                    if text.contains("/reload") {
                        saw_help = true;
                    }
                    if text.contains("424242") {
                        saw_seed = true;
                    }
                }
            }
        }
        assert!(saw_help, "no llego SystemChat con la respuesta de /help");
        assert!(saw_seed, "no llego SystemChat con la semilla de /seed");
        if let Ok(mut cfg) = crate::runtime::server_config().lock() {
            cfg.level_seed = previous_seed;
        }
        drop(c);
        let _ = srv.await;
    }

    #[allow(clippy::await_holding_lock)]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn java_player_leave_emits_remove_entities_and_player_info_remove() {
        let _guard = crate::runtime::tests::GLOBAL_WORLD_TEST_MUTEX
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let srv = tokio::spawn(async move {
            if let Ok((sock, peer)) = listener.accept().await {
                handle_java_connection(sock, peer, "LeaveTest".into(), 10, 2).await;
            }
        });
        let mut c = join_java_play(addr).await;

        let leaver_uuid = [0x5Au8; 16];
        crate::bridge::cross_play_bus().publish(crate::bridge::UnifiedEvent::PlayerLeave {
            entity_id: 777,
            uuid: leaver_uuid,
            edition: crate::bridge::ClientEdition::Bedrock,
        });

        let mut saw_remove_entity = false;
        let mut saw_info_remove = false;
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(10);
        while (!saw_remove_entity || !saw_info_remove) && tokio::time::Instant::now() < deadline {
            let Ok(Ok((id, payload))) =
                tokio::time::timeout(std::time::Duration::from_secs(5), read_packet(&mut c)).await
            else {
                break;
            };
            if id == 0x47 {
                let mut p = 0;
                if read_varint(&payload, &mut p).ok() == Some(1)
                    && read_varint(&payload, &mut p).ok() == Some(777)
                {
                    saw_remove_entity = true;
                }
            } else if id == 0x3f {
                let mut p = 0;
                if read_varint(&payload, &mut p).ok() == Some(1)
                    && payload.get(p..p + 16) == Some(&leaver_uuid[..])
                {
                    saw_info_remove = true;
                }
            }
        }
        assert!(saw_remove_entity, "falto RemoveEntities (0x47)");
        assert!(saw_info_remove, "falto PlayerInfoRemove (0x3f)");
        drop(c);
        let _ = srv.await;
    }
}
