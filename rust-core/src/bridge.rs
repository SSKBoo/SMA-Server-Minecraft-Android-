use crate::redstone::block_state_hash_nbtx_props;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;
use tokio::sync::broadcast;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClientEdition {
    Bedrock,
    Java,
}

#[derive(Debug, Clone, PartialEq)]
pub enum UnifiedEvent {
    PlayerJoin {
        entity_id: u64,
        uuid: [u8; 16],
        username: String,
        x: f64,
        y: f64,
        z: f64,
        edition: ClientEdition,
    },
    PlayerMove {
        entity_id: u64,
        x: f64,
        y: f64,
        z: f64,
        yaw: f32,
        pitch: f32,
        edition: ClientEdition,
    },
    PlayerLeave {
        entity_id: u64,
        uuid: [u8; 16],
        edition: ClientEdition,
    },
    Chat {
        sender: String,
        edition: ClientEdition,
        message: String,
    },
    BlockUpdate {
        x: i32,
        y: i32,
        z: i32,
        bedrock_id: u32,
        java_state_id: i32,
        origin: ClientEdition,
        actor_entity_id: Option<u64>,
    },
}

/// Asignador único compartido para entity_id de jugadores Bedrock y Java (2..999, luego 20_000+),
/// evitando colisiones con jugador local (1), mobs (1000..9999) y drops (10_000..19_999).
static NEXT_SHARED_PLAYER_ENTITY_ID: AtomicU64 = AtomicU64::new(2);

pub fn allocate_player_entity_id() -> u64 {
    loop {
        let cur = NEXT_SHARED_PLAYER_ENTITY_ID.load(Ordering::Relaxed);
        let allocated = if (999..20_000).contains(&cur) {
            20_000
        } else {
            cur
        };
        let next = allocated.saturating_add(1);
        if NEXT_SHARED_PLAYER_ENTITY_ID
            .compare_exchange(cur, next, Ordering::SeqCst, Ordering::Relaxed)
            .is_ok()
        {
            return allocated;
        }
    }
}

pub struct CrossPlayBus {
    tx: broadcast::Sender<UnifiedEvent>,
}

impl Default for CrossPlayBus {
    fn default() -> Self {
        Self::new()
    }
}

impl CrossPlayBus {
    pub fn new() -> Self {
        let (tx, _) = broadcast::channel(256);
        Self { tx }
    }

    pub fn publish(&self, event: UnifiedEvent) {
        let _ = self.tx.send(event);
    }

    pub fn subscribe(&self) -> broadcast::Receiver<UnifiedEvent> {
        self.tx.subscribe()
    }
}

static CROSS_PLAY_BUS: OnceLock<CrossPlayBus> = OnceLock::new();

pub fn cross_play_bus() -> &'static CrossPlayBus {
    CROSS_PLAY_BUS.get_or_init(CrossPlayBus::new)
}

#[derive(Debug, Clone)]
pub struct OnlinePlayerSnapshot {
    pub entity_id: u64,
    pub uuid: [u8; 16],
    pub username: String,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub edition: ClientEdition,
}

static ONLINE_PLAYERS: OnceLock<std::sync::Mutex<HashMap<u64, OnlinePlayerSnapshot>>> =
    OnceLock::new();

pub fn register_online_player(info: OnlinePlayerSnapshot) {
    if let Ok(mut map) = ONLINE_PLAYERS
        .get_or_init(|| std::sync::Mutex::new(HashMap::new()))
        .lock()
    {
        map.insert(info.entity_id, info);
    }
}

pub fn unregister_online_player(entity_id: u64) {
    if let Ok(mut map) = ONLINE_PLAYERS
        .get_or_init(|| std::sync::Mutex::new(HashMap::new()))
        .lock()
    {
        map.remove(&entity_id);
    }
}

pub fn list_online_players() -> Vec<OnlinePlayerSnapshot> {
    ONLINE_PLAYERS
        .get_or_init(|| std::sync::Mutex::new(HashMap::new()))
        .lock()
        .map(|m| m.values().cloned().collect())
        .unwrap_or_default()
}

/// Empaqueta `(x, y, z)` en formato Position de Minecraft Java (`i64`, 26 bits X | 26 bits Z | 12 bits Y).
#[inline]
pub fn pack_java_block_pos(x: i32, y: i32, z: i32) -> i64 {
    ((i64::from(x) & 0x3FF_FFFF) << 38)
        | ((i64::from(z) & 0x3FF_FFFF) << 12)
        | (i64::from(y) & 0xFFF)
}

/// Inversa exacta de `pack_java_block_pos` con extension de signo 26/26/12.
#[inline]
pub fn unpack_java_block_pos(packed: i64) -> (i32, i32, i32) {
    #[inline]
    fn sign_extend(value: i32, bits: u32) -> i32 {
        let shift = 32 - bits;
        (value << shift) >> shift
    }
    let x = sign_extend(((packed >> 38) & 0x3FF_FFFF) as i32, 26);
    let z = sign_extend(((packed >> 12) & 0x3FF_FFFF) as i32, 26);
    let y = sign_extend((packed & 0xFFF) as i32, 12);
    (x, y, z)
}

pub struct CanonicalBlockMap {
    pub bedrock_air: u32,
    pub bedrock_stone: u32,
    be_to_je: HashMap<u32, i32>,
    je_to_be: HashMap<i32, u32>,
}

impl CanonicalBlockMap {
    fn new() -> Self {
        let bedrock_air = block_state_hash_nbtx_props("minecraft:air", &[]);
        let bedrock_stone = block_state_hash_nbtx_props("minecraft:stone", &[]);
        let pairs = crate::block_catalog::build_canonical_block_pairs();

        let mut be_to_je = HashMap::with_capacity(pairs.len());
        let mut je_to_be = HashMap::with_capacity(pairs.len());
        for (be, je) in pairs {
            be_to_je.insert(be, je);
            je_to_be.insert(je, be);
        }
        // Alias de propiedades obligatorias: el hash con estado resuelve al mismo
        // java_state que su bloque base (sin duplicar entradas en je_to_be).
        for (name, props) in [
            (
                "minecraft:oak_log",
                &[crate::redstone::NbtProp::Str("pillar_axis", "y")][..],
            ),
            (
                "minecraft:torch",
                &[crate::redstone::NbtProp::Str(
                    "torch_facing_direction",
                    "top",
                )][..],
            ),
        ] {
            let base = block_state_hash_nbtx_props(name, &[]);
            if let Some(&je) = be_to_je.get(&base) {
                let alias = block_state_hash_nbtx_props(name, props);
                be_to_je.insert(alias, je);
            }
        }
        Self {
            bedrock_air,
            bedrock_stone,
            be_to_je,
            je_to_be,
        }
    }
}

static BLOCK_MAP: OnceLock<CanonicalBlockMap> = OnceLock::new();

pub fn block_map() -> &'static CanonicalBlockMap {
    BLOCK_MAP.get_or_init(CanonicalBlockMap::new)
}

pub fn bedrock_to_java_block(bedrock_nbtx_id: u32) -> i32 {
    let m = block_map();
    if bedrock_nbtx_id == 0 || bedrock_nbtx_id == m.bedrock_air {
        return 0;
    }
    m.be_to_je.get(&bedrock_nbtx_id).copied().unwrap_or(1)
}

pub fn java_to_bedrock_block(java_state_id: i32) -> u32 {
    let m = block_map();
    if java_state_id <= 0 {
        return m.bedrock_air;
    }
    m.je_to_be
        .get(&java_state_id)
        .copied()
        .unwrap_or(m.bedrock_stone)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bedrock_java_block_roundtrip_and_fallbacks() {
        let m = block_map();
        assert_eq!(bedrock_to_java_block(0), 0);
        assert_eq!(bedrock_to_java_block(m.bedrock_air), 0);
        assert_eq!(java_to_bedrock_block(0), m.bedrock_air);

        for je in [
            1, 9, 10, 14, 15, 85, 86, 102, 135, 238, 2993, 3985, 4050, 8810, 7530, 4350, 126, 122,
            4518,
        ] {
            let be = java_to_bedrock_block(je);
            assert_eq!(bedrock_to_java_block(be), je, "fallo roundtrip je={}", je);
        }

        // Fallbacks seguros para IDs desconocidos.
        assert_eq!(bedrock_to_java_block(0xDEAD_BEEF), 1);
        assert_eq!(java_to_bedrock_block(999_999), m.bedrock_stone);
    }

    #[test]
    fn pack_and_unpack_java_block_pos_roundtrips_negative_coords() {
        for &(x, y, z) in &[
            (0i32, 0i32, 0i32),
            (-1, -64, -15),
            (12, 64, 34),
            (-64, -1, -1),
            (319, 319, -300_000),
            (300_000, 64, -300_000),
            (-300_000, -64, 300_000),
            (33_554_431, 2047, -33_554_432),
        ] {
            let packed = pack_java_block_pos(x, y, z);
            assert_eq!(
                unpack_java_block_pos(packed),
                (x, y, z),
                "roundtrip fallo para {:?}",
                (x, y, z)
            );
        }
    }

    #[test]
    fn pack_java_block_pos_handles_negative_coordinates() {
        let packed = pack_java_block_pos(-1, -64, -15);
        assert_eq!(unpack_java_block_pos(packed), (-1, -64, -15));
    }

    #[test]
    fn cross_play_bus_routes_events_with_unique_entity_ids() {
        let id1 = allocate_player_entity_id();
        let id2 = allocate_player_entity_id();
        assert_ne!(id1, id2);
        assert!(id1 != 1 && id2 != 1);

        let bus = CrossPlayBus::new();
        let mut rx = bus.subscribe();
        bus.publish(UnifiedEvent::Chat {
            sender: "Steve".to_string(),
            edition: ClientEdition::Java,
            message: "Hola".to_string(),
        });
        let ev = rx.try_recv().unwrap();
        assert_eq!(
            ev,
            UnifiedEvent::Chat {
                sender: "Steve".to_string(),
                edition: ClientEdition::Java,
                message: "Hola".to_string(),
            }
        );
    }
}
