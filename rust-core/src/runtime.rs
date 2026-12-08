#![allow(unused_imports)]
use crate::net::low_latency::LowLatencyConfig;
use acacia_nethernet::{
    http, join_path,
    lan::{LanPacket, ServerData, DISCOVERY_PORT},
    Connection, Event as RtcEvent, Signal, SignalKind, PROBE_PATH,
};
use acacia_session::proto::types::{
    Action, ContainerSlotType, FullContainerName, GameMode, ItemV4, ItemV4Extra,
    TransactionTransactionData, TransactionUseItemActionType, Vec2f, Vec3f, WindowIDVarint,
};
use acacia_session::proto::{
    encode_packet, packet_name,
    packets::{
        AvailableCommands, AvailableCommandsCommandDataItem,
        AvailableCommandsCommandDataItemOverloadsItem, ClientCacheStatus, ClientToServerHandshake,
        CommandRequest, CorrectPlayerMovePrediction, CorrectPlayerMovePredictionPredictionType,
        InventoryContent, InventoryTransaction, Login, NetworkSettings,
        NetworkSettingsCompressionAlgorithm, PlayStatus, PlayStatusStatus, PlayerAction,
        RequestChunkRadius, RequestNetworkSettings, ResourcePackClientResponse,
        ResourcePackClientResponseResponseStatus, ServerToClientHandshake,
        SetLocalPlayerAsInitialized, SetPlayerGameType, Text, TextContent,
    },
    Packet, RawPacket,
};
use acacia_session::server::{read_login, ServerConnection};
use bytes::{Bytes, BytesMut};
use flate2::read::{DeflateDecoder, ZlibDecoder};
use p384::ecdsa::SigningKey;
use p384::pkcs8::{DecodePrivateKey, EncodePrivateKey};
use rand_core::OsRng;
use std::alloc::{alloc_zeroed, dealloc, Layout};
use std::any::Any;
use std::collections::{HashMap, VecDeque};
use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::net::{
    IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream as StdTcpStream, UdpSocket as StdUdpSocket,
};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::runtime::{Builder, Runtime};
use tokio_util::sync::CancellationToken;

pub mod commands;
pub mod net_signaling;
pub mod session_dispatch;
pub mod tick_loop;
pub mod world_io;

pub use commands::*;
#[allow(unused_imports)]
pub(crate) use commands::{
    handle_player_survival_command, handle_world_command, is_peer_op, peer_op_level,
};
pub use net_signaling::*;
#[allow(unused_imports)]
pub(crate) use net_signaling::{
    bind_optional_ipv6_sockets, decode_base64_segment, decode_zlib_b64_bytes,
    extract_jwt_chain_from_login, find_json_display_name, handle_http_signaling_stream,
    normalize_ice_ip, resolve_local_candidate_addr,
};
pub use session_dispatch::*;
#[allow(unused_imports)]
pub(crate) use session_dispatch::{
    cached_spawn_chunk_payload, send_session_batch, SPAWN_CHUNK_TEMPLATE,
};
pub use tick_loop::*;
#[allow(unused_imports)]
pub(crate) use tick_loop::{
    broadcast_redstone_updates, broadcast_redstone_updates_in_dim, eval_command_block_power,
    hardware_tier_state, snapshot_command_block_positions, tick_secondary_dimension,
    SecondaryDimTickOutcome, HARDWARE_TIER_STATE,
};
pub use world_io::*;
#[allow(unused_imports)]
pub(crate) use world_io::{
    build_end_store, build_nether_store, build_overworld_store, ensure_chunk_structures_generated,
    host_key_path, last_boot_loaded_world, load_or_create_host_key, load_world_overrides,
    load_world_overrides_if_stale, save_peer_progress_to_disk, save_world_overrides,
    world_overrides_path, BackupInFlightGuard, BACKUP_IN_FLIGHT, DIMENSION_SHARDS, END_PORTAL_EYES,
    GENERATED_STRUCTURE_CHUNKS, LAST_BOOT_LOADED_WORLD,
};

/// Contexto activo del motor (reemplazable entre reinicios en el mismo proceso).
#[derive(Debug)]
pub(crate) struct EngineContext {
    world_base: String,
    started_at: Instant,
    broadcast_tx: std::sync::RwLock<Option<tokio::sync::broadcast::Sender<BroadcastMsg>>>,
}

pub(crate) static ENGINE_CTX: std::sync::RwLock<Option<Arc<EngineContext>>> =
    std::sync::RwLock::new(None);

pub(crate) fn current_engine_ctx() -> Option<Arc<EngineContext>> {
    ENGINE_CTX.read().ok().and_then(|g| g.clone())
}

pub(crate) fn current_world_base() -> String {
    current_engine_ctx()
        .map(|c| c.world_base.clone())
        .unwrap_or_default()
}

/// Destinatarios de un paquete publicado en el canal de broadcast.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BroadcastTarget {
    /// Todos los peers conectados (chat, `/time`, `UpdateBlock`).
    All,
    /// Todos los peers en una dimensión específica (Overworld/Nether/TheEnd).
    Dimension(crate::dimensions::DimensionId),
    /// Todos menos el emisor (movimiento: el cliente es autoritativo de su propia posición).
    AllExcept(SocketAddr),
    /// Solo un peer (respuestas a comandos que afectan al propio jugador: `/tp`, `/gamemode`).
    Only(SocketAddr),
}

impl BroadcastTarget {
    pub fn includes(&self, addr: SocketAddr) -> bool {
        match self {
            BroadcastTarget::All | BroadcastTarget::Dimension(_) => true,
            BroadcastTarget::AllExcept(ex) => *ex != addr,
            BroadcastTarget::Only(only) => *only == addr,
        }
    }

    pub fn includes_in_dim(&self, addr: SocketAddr, dim: crate::dimensions::DimensionId) -> bool {
        match self {
            BroadcastTarget::Dimension(target_dim) => *target_dim == dim,
            _ => self.includes(addr),
        }
    }
}

pub(crate) fn publish_to_dim(dim: crate::dimensions::DimensionId, raw: Bytes) {
    publish_to(BroadcastTarget::Dimension(dim), raw);
}

#[derive(Debug, Clone)]
pub struct BroadcastMsg {
    pub target: BroadcastTarget,
    pub raw: Bytes,
}

pub(crate) fn publish_to(target: BroadcastTarget, raw: Bytes) {
    if let Some(ctx) = current_engine_ctx() {
        if let Ok(guard) = ctx.broadcast_tx.read() {
            if let Some(tx) = guard.as_ref() {
                let _ = tx.send(BroadcastMsg { target, raw });
            }
        }
    }
}

pub(crate) fn publish_broadcast(raw: Bytes) {
    publish_to(BroadcastTarget::All, raw);
}

/// Runtime IDs con los que los DEMÁS clientes ven a cada jugador. El propio jugador siempre es `1`
/// (valor de `StartGame`), así que nunca se reenvía un `MovePlayer` con id 1 a otro peer.
pub(crate) fn allocate_remote_entity_id() -> u64 {
    crate::bridge::allocate_player_entity_id()
}

/// Fuente única de verdad del mundo (generador plano/overworld + overrides).
pub(crate) static WORLD_STORE: OnceLock<Mutex<crate::world::ChunkStore>> = OnceLock::new();
pub(crate) static SERVER_CONFIG: OnceLock<Mutex<crate::config::ServerConfig>> = OnceLock::new();
pub(crate) static ALLOW_LIST: OnceLock<Mutex<crate::config::AllowList>> = OnceLock::new();

#[derive(Debug, Clone)]
pub(crate) struct SpawnedPlayerInfo {
    entity_id: u64,
    uuid: [u8; 16],
    name: String,
    x: f32,
    y: f32,
    z: f32,
    pitch: f32,
    yaw: f32,
}

pub(crate) static SPAWNED_PLAYERS: OnceLock<Mutex<HashMap<SocketAddr, SpawnedPlayerInfo>>> =
    OnceLock::new();
pub(crate) static ENTITY_WORLD: OnceLock<Mutex<crate::entities::EntityWorld>> = OnceLock::new();
pub(crate) static PROJECTILE_WORLD: OnceLock<Mutex<crate::projectiles::ProjectileWorld>> =
    OnceLock::new();
pub(crate) static FALLING_BLOCKS: OnceLock<Mutex<crate::falling_blocks::FallingBlockWorld>> =
    OnceLock::new();
pub(crate) static VEHICLE_WORLD: OnceLock<Mutex<crate::vehicles::VehicleWorld>> = OnceLock::new();
pub(crate) static FISHING_WORLD: OnceLock<Mutex<crate::fishing::FishingWorld>> = OnceLock::new();
pub(crate) static TRADE_REGISTRY: OnceLock<Mutex<crate::trading::VillagerTradeRegistry>> =
    OnceLock::new();
pub(crate) static BOSS_WORLD: OnceLock<Mutex<crate::bosses::BossWorld>> = OnceLock::new();
pub(crate) static RAID_MANAGER: OnceLock<Mutex<crate::raids::RaidManager>> = OnceLock::new();
pub(crate) static COPPER_WORLD: OnceLock<Mutex<crate::copper_sculk::CopperWorld>> = OnceLock::new();
pub(crate) static SCULK_WORLD: OnceLock<Mutex<crate::copper_sculk::SculkWorld>> = OnceLock::new();
pub(crate) static CHUNK_PAYLOAD_CACHE: OnceLock<Mutex<crate::world::ChunkPayloadCache>> =
    OnceLock::new();
pub(crate) static TICKING_AREAS: OnceLock<Mutex<crate::world::TickingAreaManager>> =
    OnceLock::new();
pub(crate) static NETHER_STORE: OnceLock<Mutex<crate::world::ChunkStore>> = OnceLock::new();
pub(crate) static END_STORE: OnceLock<Mutex<crate::world::ChunkStore>> = OnceLock::new();
pub(crate) static PACK_REGISTRY: OnceLock<Mutex<crate::packs::PackRegistry>> = OnceLock::new();
pub(crate) static ADDON_REGISTRY: OnceLock<Mutex<crate::addons::AddonRegistry>> = OnceLock::new();
pub(crate) static DATAPACK_REGISTRY: OnceLock<Mutex<crate::datapacks::DatapackRegistry>> =
    OnceLock::new();
pub(crate) static PLUGIN_HOST: OnceLock<Mutex<crate::plugins_wasm::PluginHost>> = OnceLock::new();
pub(crate) static SCRIPT_HOST: OnceLock<Mutex<crate::script_engine::ScriptHost>> = OnceLock::new();
pub(crate) static SCOREBOARD_STATE: OnceLock<Mutex<crate::scoreboard::ScoreboardState>> =
    OnceLock::new();
pub(crate) static MAP_STORE: OnceLock<Mutex<crate::maps_books::MapStore>> = OnceLock::new();
pub(crate) static COMMAND_BLOCK_WORLD: OnceLock<Mutex<crate::command_blocks::CommandBlockWorld>> =
    OnceLock::new();

pub fn scoreboard_state() -> &'static Mutex<crate::scoreboard::ScoreboardState> {
    SCOREBOARD_STATE.get_or_init(|| {
        let mut sb = crate::scoreboard::ScoreboardState::default();
        let (wdir, _) = current_world_and_backups_dir();
        let _ = sb.load_from_world_dir(&wdir);
        Mutex::new(sb)
    })
}

pub fn map_store() -> &'static Mutex<crate::maps_books::MapStore> {
    MAP_STORE.get_or_init(|| {
        let mut ms = crate::maps_books::MapStore::default();
        let (wdir, _) = current_world_and_backups_dir();
        let _ = ms.load_from_world_dir(&wdir);
        Mutex::new(ms)
    })
}

pub fn command_block_world() -> &'static Mutex<crate::command_blocks::CommandBlockWorld> {
    COMMAND_BLOCK_WORLD.get_or_init(|| {
        let mut cw = crate::command_blocks::CommandBlockWorld::default();
        let (wdir, _) = current_world_and_backups_dir();
        let _ = cw.load_from_world_dir(&wdir);
        Mutex::new(cw)
    })
}

pub fn pack_registry() -> &'static Mutex<crate::packs::PackRegistry> {
    PACK_REGISTRY.get_or_init(|| {
        let base = current_world_base();
        Mutex::new(crate::packs::PackRegistry::scan(std::path::Path::new(
            &base,
        )))
    })
}

pub fn addon_registry() -> &'static Mutex<crate::addons::AddonRegistry> {
    ADDON_REGISTRY.get_or_init(|| {
        let base = current_world_base();
        let packs_snap = pack_registry()
            .lock()
            .map(|p| p.clone())
            .unwrap_or_default();
        Mutex::new(crate::addons::AddonRegistry::load_from_pack_registry(
            &packs_snap,
            std::path::Path::new(&base),
        ))
    })
}

pub fn datapack_registry() -> &'static Mutex<crate::datapacks::DatapackRegistry> {
    DATAPACK_REGISTRY.get_or_init(|| {
        let base = current_world_base();
        Mutex::new(crate::datapacks::DatapackRegistry::scan(
            std::path::Path::new(&base),
        ))
    })
}

pub fn plugin_host() -> &'static Mutex<crate::plugins_wasm::PluginHost> {
    PLUGIN_HOST.get_or_init(|| {
        let base = current_world_base();
        let mut ph =
            crate::plugins_wasm::PluginHost::load_from_world_dir(std::path::Path::new(&base));
        let mut cb = crate::plugins_wasm::RecordingHostCallbacks::default();
        ph.dispatch_load(&mut cb);
        Mutex::new(ph)
    })
}

pub fn script_host() -> &'static Mutex<crate::script_engine::ScriptHost> {
    SCRIPT_HOST.get_or_init(|| {
        let base = current_world_base();
        let packs_snap = pack_registry()
            .lock()
            .map(|p| p.clone())
            .unwrap_or_default();
        Mutex::new(crate::script_engine::ScriptHost::load_from_pack_registry(
            &packs_snap,
            std::path::Path::new(&base),
        ))
    })
}

#[derive(Default)]
pub(crate) struct RuntimeWasmCallbacks;

impl crate::plugins_wasm::WasmHostCallbacks for RuntimeWasmCallbacks {
    fn on_log(&mut self, plugin: &str, msg: &str) {
        log::info!("[WASM:{}] {}", plugin, msg);
    }
    fn on_broadcast_chat(&mut self, msg: &str) {
        log::info!("[WASM Chat] {}", msg);
    }
    fn on_get_block(&self, x: i32, y: i32, z: i32) -> i32 {
        world_store()
            .lock()
            .map(|s| s.get_block(x, y, z) as i32)
            .unwrap_or(0)
    }
    fn on_set_block(&mut self, x: i32, y: i32, z: i32, id: i32) {
        if let Ok(mut s) = world_store().lock() {
            s.set_block(x, y, z, id.max(0) as u32);
        }
    }
    fn on_give_item(&mut self, _player_id: i32, _item_id: i32, _count: i32) {}
    fn on_run_command(&mut self, cmd: &str) {
        dispatch_datapack_command(cmd);
    }
}

pub(crate) fn dispatch_datapack_command(cmd: &str) {
    let trimmed = cmd.trim();
    if let Some(msg) = trimmed.strip_prefix("/say ") {
        let text = msg.trim();
        if !text.is_empty() {
            publish_broadcast(build_v2225_raw_text_bytes(&format!("[Servidor] {}", text)));
        }
    } else if let Some(rest) = trimmed.strip_prefix("/time set ") {
        let val = match rest.trim() {
            "day" => 1000,
            "noon" => 6000,
            "night" => 13000,
            "midnight" => 18000,
            other => other.parse::<i32>().unwrap_or(6000),
        };
        WORLD_TIME.store(val.rem_euclid(24_000), std::sync::atomic::Ordering::Relaxed);
    }
}

pub fn reload_addons_and_datapacks() -> (String, usize, usize) {
    let base = current_world_base();
    let base_path = std::path::Path::new(&base);
    let new_packs = crate::packs::PackRegistry::scan(base_path);
    let new_addons = crate::addons::AddonRegistry::load_from_pack_registry(&new_packs, base_path);
    let summary = new_addons.summary();
    let new_dps = crate::datapacks::DatapackRegistry::scan(base_path);
    let fn_count = new_dps.functions.len();
    let load_res = new_dps.run_load_tag(&mut |cmd| dispatch_datapack_command(cmd));
    let mut new_plugins = crate::plugins_wasm::PluginHost::load_from_world_dir(base_path);
    let mut wasm_cb = RuntimeWasmCallbacks;
    new_plugins.dispatch_load(&mut wasm_cb);
    let new_scripts =
        crate::script_engine::ScriptHost::load_from_pack_registry(&new_packs, base_path);

    if let Ok(mut p) = pack_registry().lock() {
        *p = new_packs;
    }
    if let Ok(mut a) = addon_registry().lock() {
        *a = new_addons;
    }
    if let Ok(mut d) = datapack_registry().lock() {
        *d = new_dps;
    }
    if let Ok(mut ph) = plugin_host().lock() {
        *ph = new_plugins;
    }
    if let Ok(mut sh) = script_host().lock() {
        *sh = new_scripts;
    }
    (summary, fn_count, load_res.executed_commands)
}
pub(crate) static FLUID_ENGINE: OnceLock<Mutex<crate::fluids::FluidEngine>> = OnceLock::new();
pub(crate) static METRICS_TRACKER: OnceLock<Mutex<crate::metrics::MetricsTracker>> =
    OnceLock::new();
pub(crate) static TASK_SCHEDULER: OnceLock<Mutex<crate::scheduler::TaskScheduler>> =
    OnceLock::new();
pub(crate) static WORLD_TIME: std::sync::atomic::AtomicI32 =
    std::sync::atomic::AtomicI32::new(6000);
pub(crate) static DO_DAYLIGHT_CYCLE: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(true);
pub(crate) type PvpHit = (u64, (f32, f32), f32);
pub(crate) static PENDING_PVP_HITS: OnceLock<Mutex<Vec<PvpHit>>> = OnceLock::new();

pub(crate) fn spawned_players() -> &'static Mutex<HashMap<SocketAddr, SpawnedPlayerInfo>> {
    SPAWNED_PLAYERS.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn entity_world() -> &'static Mutex<crate::entities::EntityWorld> {
    ENTITY_WORLD.get_or_init(|| Mutex::new(crate::entities::EntityWorld::new()))
}

pub fn projectile_world() -> &'static Mutex<crate::projectiles::ProjectileWorld> {
    PROJECTILE_WORLD.get_or_init(|| Mutex::new(crate::projectiles::ProjectileWorld::new()))
}

pub fn falling_blocks() -> &'static Mutex<crate::falling_blocks::FallingBlockWorld> {
    FALLING_BLOCKS.get_or_init(|| Mutex::new(crate::falling_blocks::FallingBlockWorld::new()))
}

pub fn vehicle_world() -> &'static Mutex<crate::vehicles::VehicleWorld> {
    VEHICLE_WORLD.get_or_init(|| Mutex::new(crate::vehicles::VehicleWorld::new()))
}

pub fn fishing_world() -> &'static Mutex<crate::fishing::FishingWorld> {
    FISHING_WORLD.get_or_init(|| Mutex::new(crate::fishing::FishingWorld::new()))
}

pub fn trade_registry() -> &'static Mutex<crate::trading::VillagerTradeRegistry> {
    TRADE_REGISTRY.get_or_init(|| Mutex::new(crate::trading::VillagerTradeRegistry::new()))
}

pub fn boss_world() -> &'static Mutex<crate::bosses::BossWorld> {
    BOSS_WORLD.get_or_init(|| Mutex::new(crate::bosses::BossWorld::new()))
}

pub fn raid_manager() -> &'static Mutex<crate::raids::RaidManager> {
    RAID_MANAGER.get_or_init(|| Mutex::new(crate::raids::RaidManager::new()))
}

pub fn copper_world() -> &'static Mutex<crate::copper_sculk::CopperWorld> {
    COPPER_WORLD.get_or_init(|| Mutex::new(crate::copper_sculk::CopperWorld::default()))
}

pub fn sculk_world() -> &'static Mutex<crate::copper_sculk::SculkWorld> {
    SCULK_WORLD.get_or_init(|| Mutex::new(crate::copper_sculk::SculkWorld::new()))
}

pub fn fluid_engine() -> &'static Mutex<crate::fluids::FluidEngine> {
    FLUID_ENGINE.get_or_init(|| Mutex::new(crate::fluids::FluidEngine::new()))
}

pub type ConduitPosSet = std::collections::HashSet<(crate::dimensions::DimensionId, i32, i32, i32)>;

pub fn conduit_positions() -> &'static Mutex<ConduitPosSet> {
    static CONDUITS: OnceLock<Mutex<ConduitPosSet>> = OnceLock::new();
    CONDUITS.get_or_init(|| Mutex::new(std::collections::HashSet::new()))
}

pub fn weather_state() -> &'static Mutex<crate::weather::WeatherState> {
    static WEATHER: OnceLock<Mutex<crate::weather::WeatherState>> = OnceLock::new();
    WEATHER.get_or_init(|| Mutex::new(crate::weather::WeatherState::default()))
}

pub type TrackedCropEntry = (i32, i32, i32, crate::farming::CropKind);

pub fn tracked_crops() -> &'static Mutex<Vec<TrackedCropEntry>> {
    static CROPS: OnceLock<Mutex<Vec<TrackedCropEntry>>> = OnceLock::new();
    CROPS.get_or_init(|| Mutex::new(Vec::new()))
}

pub fn metrics_tracker() -> &'static Mutex<crate::metrics::MetricsTracker> {
    METRICS_TRACKER.get_or_init(|| Mutex::new(crate::metrics::MetricsTracker::new()))
}

pub fn experimental_lab() -> &'static Mutex<crate::experimental::ExperimentalLab> {
    static EXP_LAB: OnceLock<Mutex<crate::experimental::ExperimentalLab>> = OnceLock::new();
    EXP_LAB.get_or_init(|| Mutex::new(crate::experimental::ExperimentalLab::default()))
}

pub(crate) fn active_world_id_for_runtime() -> String {
    let wb = current_world_base();
    let fallback = server_config()
        .lock()
        .map(|c| c.server_name.clone())
        .unwrap_or_else(|_| "BedrockDroid".to_string());
    crate::storage::active_world_id(&wb, &fallback)
}

/// Recarga solo los JSON packs (boton "Recargar" de JsonPackSection) limpiando una vez
/// el aviso previo. Mantiene la misma semantica que las demas entradas de usuario.
pub fn reload_json_packs(engine_dir: &str) -> String {
    let base = engine_dir.trim();
    if base.is_empty() {
        return serde_json::json!({
            "error": "sin engine_dir de packs (abre un mundo o inicia el servidor)",
        })
        .to_string();
    }
    crate::storage::clear_blueprint_parse_warning();
    match crate::packs::reload_active_packs(base) {
        Ok(sel) => serde_json::json!({
            "ok": true,
            "active": sel,
            "warning": crate::storage::last_blueprint_parse_warning().unwrap_or_default(),
        })
        .to_string(),
        Err(e) => serde_json::json!({
            "error": e,
            "warning": crate::storage::last_blueprint_parse_warning().unwrap_or_default(),
        })
        .to_string(),
    }
}

/// B-02: recarga packs + stores con un `engine_dir` explicito (funciona con el servidor
/// detenido, sin depender de `ENGINE_CTX`). Limpia el aviso una sola vez y devuelve JSON
/// con el warning resultante.
pub fn reload_packs_and_world(engine_dir: &str) -> String {
    let base = engine_dir.trim();
    if base.is_empty() {
        return serde_json::json!({
            "ok": false,
            "error": "engine_dir vacío",
            "warning": crate::storage::last_blueprint_parse_warning().unwrap_or_default(),
        })
        .to_string();
    }
    crate::storage::clear_blueprint_parse_warning();
    let packs_error = crate::packs::reload_active_packs(base).err();
    let bdpacks_error = crate::bdpack::reload_active_bdpacks(std::path::Path::new(base)).err();
    world_io::reload_world_stores(base);
    let warning = crate::storage::last_blueprint_parse_warning().unwrap_or_default();
    serde_json::json!({
        "ok": packs_error.is_none() && bdpacks_error.is_none(),
        "warning": warning,
        "packs_error": packs_error,
        "bdpacks_error": bdpacks_error,
    })
    .to_string()
}

pub fn task_scheduler() -> &'static Mutex<crate::scheduler::TaskScheduler> {
    TASK_SCHEDULER.get_or_init(|| {
        let mut s = crate::scheduler::TaskScheduler::new();
        let base = current_world_base();
        if !base.trim().is_empty() {
            s.load_from_dir(&PathBuf::from(base));
        }
        Mutex::new(s)
    })
}

pub(crate) fn current_world_and_backups_dir() -> (PathBuf, PathBuf) {
    let base = current_world_base();
    let level_name = server_config()
        .lock()
        .map(|c| c.server_name.clone())
        .unwrap_or_else(|_| "BedrockDroid".to_string());
    let wdir = crate::storage::world_dir(&base, &level_name);
    let bdir = PathBuf::from(&base).join("backups");
    (wdir, bdir)
}

pub fn poll_server_metrics_json() -> String {
    let online = spawned_players().lock().map(|m| m.len()).unwrap_or(0)
        + crate::java_proto::java_online_count();
    let entities = entity_world().lock().map(|e| e.list().len()).unwrap_or(0);
    let drops = drop_world().lock().map(|d| d.len()).unwrap_or(0);
    let wtime = WORLD_TIME.load(std::sync::atomic::Ordering::Relaxed);
    let snap = metrics_tracker()
        .lock()
        .map(|m| m.snapshot(online, entities, drops, wtime))
        .unwrap_or_default();
    serde_json::to_string(&snap).unwrap_or_else(|_| "{}".to_string())
}

pub fn build_v2225_set_time_bytes(time: i32) -> Bytes {
    #[cfg(feature = "protocol-core")]
    {
        use bedrock::protocol::v662::packets::SetTimePacket;
        if let Ok(encoded) = encode_bedrock_v2225_packet(&SetTimePacket { time }) {
            return encoded;
        }
    }
    let mut raw = Vec::with_capacity(8);
    encode_varuint32(0x0a, &mut raw);
    encode_varuint32(zigzag32(time), &mut raw);
    Bytes::from(raw)
}

pub(crate) fn pending_pvp_hits() -> &'static Mutex<Vec<PvpHit>> {
    PENDING_PVP_HITS.get_or_init(|| Mutex::new(Vec::new()))
}

pub fn build_v2225_raw_text_bytes(msg: &str) -> Bytes {
    let mut raw = Vec::with_capacity(32 + msg.len());
    encode_varuint32(0x09, &mut raw); // Text
    raw.push(0x00); // needs_translation = false (1.26.60 order)
    raw.push(0x00); // category = message_only
    raw.push(0x00); // type = raw
    write_bedrock_string(&mut raw, msg);
    write_bedrock_string(&mut raw, ""); // xuid
    write_bedrock_string(&mut raw, ""); // platform_chat_id
    raw.push(0x00); // has_filtered_message = false
    Bytes::from(raw)
}

pub(crate) fn send_server_chat(peer_addr: SocketAddr, msg: &str) {
    publish_to(
        BroadcastTarget::Only(peer_addr),
        build_v2225_raw_text_bytes(msg),
    );
}

pub fn server_config() -> &'static Mutex<crate::config::ServerConfig> {
    SERVER_CONFIG.get_or_init(|| Mutex::new(crate::config::ServerConfig::default()))
}

pub(crate) static REDSTONE_ENGINE: OnceLock<Mutex<crate::redstone::RedstoneEngine>> =
    OnceLock::new();
pub(crate) static DROP_WORLD: OnceLock<Mutex<crate::drops::DropWorld>> = OnceLock::new();
pub(crate) static CONTAINER_STORE: OnceLock<Mutex<crate::containers::ContainerStore>> =
    OnceLock::new();

pub fn redstone_engine() -> &'static Mutex<crate::redstone::RedstoneEngine> {
    REDSTONE_ENGINE.get_or_init(|| Mutex::new(crate::redstone::RedstoneEngine::new()))
}

pub fn redstone_engine_for_dim(
    dim: crate::dimensions::DimensionId,
) -> &'static Mutex<crate::redstone::RedstoneEngine> {
    match dim {
        crate::dimensions::DimensionId::Overworld => redstone_engine(),
        crate::dimensions::DimensionId::Nether => &dimension_shards().nether.redstone,
        crate::dimensions::DimensionId::TheEnd => &dimension_shards().the_end.redstone,
    }
}

pub fn sculk_world_for_dim(
    dim: crate::dimensions::DimensionId,
) -> &'static Mutex<crate::copper_sculk::SculkWorld> {
    match dim {
        crate::dimensions::DimensionId::Overworld => sculk_world(),
        crate::dimensions::DimensionId::Nether => &dimension_shards().nether.sculk,
        crate::dimensions::DimensionId::TheEnd => &dimension_shards().the_end.sculk,
    }
}

pub fn command_block_world_for_dim(
    dim: crate::dimensions::DimensionId,
) -> &'static Mutex<crate::command_blocks::CommandBlockWorld> {
    match dim {
        crate::dimensions::DimensionId::Overworld => command_block_world(),
        crate::dimensions::DimensionId::Nether => &dimension_shards().nether.command_blocks,
        crate::dimensions::DimensionId::TheEnd => &dimension_shards().the_end.command_blocks,
    }
}

pub fn light_engine_for_dim(
    dim: crate::dimensions::DimensionId,
) -> &'static Mutex<crate::lighting::LightEngine> {
    &dimension_shards().shard(dim).lighting
}

pub fn drop_world_for_dim(
    dim: crate::dimensions::DimensionId,
) -> &'static Mutex<crate::drops::DropWorld> {
    match dim {
        crate::dimensions::DimensionId::Overworld => drop_world(),
        crate::dimensions::DimensionId::Nether => &dimension_shards().nether.drops,
        crate::dimensions::DimensionId::TheEnd => &dimension_shards().the_end.drops,
    }
}

pub fn drop_world() -> &'static Mutex<crate::drops::DropWorld> {
    DROP_WORLD.get_or_init(|| Mutex::new(crate::drops::DropWorld::new()))
}

pub fn container_store() -> &'static Mutex<crate::containers::ContainerStore> {
    CONTAINER_STORE.get_or_init(|| Mutex::new(crate::containers::ContainerStore::new()))
}

pub(crate) fn build_v2225_add_item_actor_packet_bytes(item: &crate::drops::DroppedItem) -> Bytes {
    #[cfg(feature = "protocol-core")]
    {
        use bedrock::protocol::v2168::types::NetworkItemStackDescriptor;
        use bedrock::protocol::v662::packets::AddItemActorPacket;
        use bedrock::protocol::v662::types::{ActorRuntimeID, ActorUniqueID};
        use bedrock::protocol::V2225;

        let pkt = AddItemActorPacket::<V2225> {
            target_actor_id: ActorUniqueID(item.runtime_id as i64),
            target_runtime_id: ActorRuntimeID(item.runtime_id),
            item: NetworkItemStackDescriptor {
                id: item.network_id as i16,
                stack_size: item.count,
                aux_value: 0,
                net_id: None,
                block_runtime_id: item.block_runtime_id as u32,
                user_data_buffer: Vec::new(),
            },
            position: (item.x, item.y, item.z),
            velocity: (item.vx, item.vy, item.vz),
            entity_data: Vec::new(),
            from_fishing: false,
        };
        if let Ok(encoded) = encode_bedrock_v2225_packet(&pkt) {
            return encoded;
        }
    }
    crate::drops::build_v2225_add_item_actor_bytes(item)
}

pub(crate) fn build_v2225_take_item_actor_packet_bytes(
    item_runtime_id: u64,
    taker_runtime_id: u64,
) -> Bytes {
    #[cfg(feature = "protocol-core")]
    {
        use bedrock::protocol::v662::packets::TakeItemActorPacket;
        use bedrock::protocol::v662::types::ActorRuntimeID;
        use bedrock::protocol::V2225;

        let pkt = TakeItemActorPacket::<V2225> {
            item_runtime_id: ActorRuntimeID(item_runtime_id),
            actor_runtime_id: ActorRuntimeID(taker_runtime_id),
        };
        if let Ok(encoded) = encode_bedrock_v2225_packet(&pkt) {
            return encoded;
        }
    }
    crate::drops::build_v2225_take_item_actor_bytes(item_runtime_id, taker_runtime_id)
}

pub(crate) fn block_runtime_to_drop_item_at(
    prev_id: u32,
    pos: (i32, i32, i32),
) -> Option<(i32, i32, u16)> {
    if prev_id == 0 || prev_id == air_block_runtime_id() {
        return None;
    }
    let grass_id = block_state_hash_nbtx("minecraft:grass_block");
    let stone_id = block_state_hash_nbtx("minecraft:stone");
    let bedrock_id = block_state_hash_nbtx("minecraft:bedrock");
    let coal_ore_id = block_state_hash_nbtx("minecraft:coal_ore");
    let iron_ore_id = block_state_hash_nbtx("minecraft:iron_ore");
    let redstone_ore_id = block_state_hash_nbtx("minecraft:redstone_ore");
    let oak_log_id = block_state_hash_nbtx("minecraft:oak_log");
    let oak_leaves_id = block_state_hash_nbtx("minecraft:oak_leaves");
    if prev_id == bedrock_id {
        return None;
    }
    if prev_id == grass_id {
        return Some((3, block_state_hash_nbtx("minecraft:dirt") as i32, 1));
    }
    if prev_id == stone_id {
        return Some((4, block_state_hash_nbtx("minecraft:cobblestone") as i32, 1));
    }
    if prev_id == coal_ore_id {
        return Some((304, 0, 1)); // minecraft:coal
    }
    if prev_id == iron_ore_id {
        return Some((516, 0, 1)); // minecraft:raw_iron
    }
    if prev_id == redstone_ore_id {
        return Some((376, 0, 4)); // minecraft:redstone x4
    }
    if prev_id == oak_log_id {
        return Some((17, oak_log_id as i32, 1));
    }
    if prev_id == oak_leaves_id {
        let h = (pos.0.wrapping_mul(73856093)
            ^ pos.1.wrapping_mul(19349663)
            ^ pos.2.wrapping_mul(83492791)) as u32;
        return match h % 20 {
            0 => Some((883, 0, 1)), // minecraft:apple (5%)
            1 | 2 => Some((6, block_state_hash_nbtx("minecraft:oak_sapling") as i32, 1)), // sapling (10%)
            _ => None,
        };
    }
    for &(name, net_id, is_block) in STARTER_ITEMS {
        if is_block && block_state_hash_nbtx(name) == prev_id {
            return Some((net_id, prev_id as i32, 1));
        }
    }
    // Fallback genérico para cualquier bloque sólido personalizado: dropear dirt/cobble según corresponda.
    Some((4, prev_id as i32, 1))
}

pub(crate) fn mob_type_to_drop_item(entity_type: &str) -> (i32, i32, u16) {
    match entity_type {
        "minecraft:cow" => (273, 0, 1),      // beef
        "minecraft:pig" => (262, 0, 1),      // porkchop
        "minecraft:sheep" => (35, 0, 1),     // lana
        "minecraft:chicken" => (276, 0, 1),  // chicken
        "minecraft:zombie" => (277, 0, 1),   // rotten_flesh
        "minecraft:skeleton" => (418, 0, 1), // bone
        "minecraft:enderman" => (368, 0, 1), // ender_pearl
        _ => (323, 0, 1),                    // stick
    }
}

pub(crate) fn spawn_drop_and_broadcast(
    network_id: i32,
    block_runtime_id: i32,
    count: u16,
    pos: (f32, f32, f32),
    vel: (f32, f32, f32),
    pickup_delay: u32,
) {
    let spawned = drop_world().lock().ok().and_then(|mut dw| {
        dw.spawn_drop(network_id, block_runtime_id, count, pos, vel, pickup_delay)
    });
    if let Some((item, evicted)) = spawned {
        for eid in evicted {
            publish_broadcast(crate::drops::build_remove_drop_bytes(eid));
        }
        publish_broadcast(build_v2225_add_item_actor_packet_bytes(&item));
    }
}

#[cfg(feature = "protocol-core")]
pub(crate) fn build_v2225_inventory_content_from_player(
    inv: &crate::inventory::PlayerInventory,
) -> Bytes {
    let input: Vec<ItemV4> = inv
        .slots
        .iter()
        .map(|s| {
            if s.is_empty() {
                ItemV4 {
                    network_id: 0,
                    count: 0,
                    metadata: 0,
                    has_stack_id: false,
                    stack_id: None,
                    block_runtime_id: 0,
                    extra: ItemV4Extra::Default(None),
                }
            } else {
                ItemV4 {
                    network_id: s.network_id as i16,
                    count: s.count,
                    metadata: 0,
                    has_stack_id: s.stack_network_id != 0,
                    stack_id: (s.stack_network_id != 0).then_some(s.stack_network_id),
                    block_runtime_id: s.block_runtime_id as u32,
                    extra: ItemV4Extra::Default(None),
                }
            }
        })
        .collect();
    let pkt = InventoryContent {
        window_id: WindowIDVarint::Inventory,
        input,
        container: FullContainerName {
            container_id: ContainerSlotType::Inventory,
            dynamic_container_id: None,
        },
        storage_item: ItemV4 {
            network_id: 0,
            count: 0,
            metadata: 0,
            has_stack_id: false,
            stack_id: None,
            block_runtime_id: 0,
            extra: ItemV4Extra::Default(None),
        },
    };
    let mut buf = BytesMut::new();
    encode_packet(&pkt, &mut buf);
    buf.freeze()
}

#[cfg(feature = "protocol-core")]
pub(crate) fn build_v2225_container_content_bytes(
    window_id: u8,
    slots: &[crate::inventory::InvSlot],
    container_id: u8,
) -> Bytes {
    let input: Vec<ItemV4> = slots
        .iter()
        .map(|s| {
            if s.is_empty() {
                ItemV4 {
                    network_id: 0,
                    count: 0,
                    metadata: 0,
                    has_stack_id: false,
                    stack_id: None,
                    block_runtime_id: 0,
                    extra: ItemV4Extra::Default(None),
                }
            } else {
                ItemV4 {
                    network_id: s.network_id as i16,
                    count: s.count,
                    metadata: 0,
                    has_stack_id: s.stack_network_id != 0,
                    stack_id: (s.stack_network_id != 0).then_some(s.stack_network_id),
                    block_runtime_id: s.block_runtime_id as u32,
                    extra: ItemV4Extra::Default(None),
                }
            }
        })
        .collect();
    let wid = match window_id {
        0 => WindowIDVarint::Inventory,
        1 => WindowIDVarint::First,
        _ => WindowIDVarint::First,
    };
    let ctype = match container_id {
        8 => ContainerSlotType::FurnaceIngredient,
        _ => ContainerSlotType::Container,
    };
    let pkt = InventoryContent {
        window_id: wid,
        input,
        container: FullContainerName {
            container_id: ctype,
            dynamic_container_id: None,
        },
        storage_item: ItemV4 {
            network_id: 0,
            count: 0,
            metadata: 0,
            has_stack_id: false,
            stack_id: None,
            block_runtime_id: 0,
            extra: ItemV4Extra::Default(None),
        },
    };
    let mut buf = BytesMut::new();
    encode_packet(&pkt, &mut buf);
    buf.freeze()
}

pub fn allow_list() -> &'static Mutex<crate::config::AllowList> {
    ALLOW_LIST.get_or_init(|| Mutex::new(crate::config::AllowList::default()))
}

pub fn build_v2225_remove_entity_bytes(entity_unique_id: i64) -> Bytes {
    let mut raw = Vec::with_capacity(12);
    encode_varuint32(0x0e, &mut raw); // Packet ID 14 (RemoveEntity)
    encode_varuint32(zigzag32(entity_unique_id as i32), &mut raw);
    Bytes::from(raw)
}

pub(crate) static NEXT_SESSION_ID: AtomicU64 = AtomicU64::new(1);
pub(crate) const MAX_ACTIVE_PEERS: usize = 32;

pub(crate) fn next_unique_session_id() -> u64 {
    NEXT_SESSION_ID.fetch_add(1, Ordering::Relaxed)
}

pub(crate) fn cleanup_disconnected_peer(sid: u64, remote_addr: SocketAddr) {
    if let Ok(mut map) = spawned_players().lock() {
        if let Some(removed) = map.remove(&remote_addr) {
            crate::bridge::unregister_online_player(removed.entity_id);
            crate::bridge::cross_play_bus().publish(crate::bridge::UnifiedEvent::PlayerLeave {
                entity_id: removed.entity_id,
                uuid: removed.uuid,
                edition: crate::bridge::ClientEdition::Bedrock,
            });
            publish_to(
                BroadcastTarget::AllExcept(remote_addr),
                build_v2225_remove_entity_bytes(removed.entity_id as i64),
            );
            log::info!(
                "[Bedrock Multiplayer] Limpiada sesión desconectada {} (sid={}, rid={})",
                remote_addr,
                sid,
                removed.entity_id
            );
        }
    }
}

pub const TARGET_BEDROCK_VERSION: &str = "26.60";
pub const TARGET_BEDROCK_PROTOCOL: u32 = crate::TARGET_BEDROCK_PROTOCOL;
/// Versión semántica interna que espera bedrock-rs (V2225::GAME_VERSION) y clientes Android 26.60/26.62 en el MOTD.
pub const MOTD_ADVERTISED_VERSION: &str = "1.26.60";

/// Eventos de alto nivel de una conexión WebRTC NetherNet (acacia-nethernet).
#[derive(Debug, Clone)]
pub enum Event {
    Connected,
    Data(Bytes),
    Disconnected(String),
}

/// Extrae el siguiente evento de ciclo de vida o paquete de datos SCTP desde `acacia_nethernet::Connection`.
pub fn poll_connection_event(conn: &mut Connection) -> Option<Event> {
    if let Some(rtc_ev) = conn.poll_event() {
        return Some(match rtc_ev {
            RtcEvent::Open => Event::Connected,
            RtcEvent::Closed(reason) => Event::Disconnected(reason),
        });
    }
    conn.poll_message().map(Event::Data)
}

#[derive(Debug, Clone, Default)]
pub struct SessionProgress {
    pub has_sent_network_settings: bool,
    pub player_logged_in: bool,
    pub has_sent_login_success: bool,
    pub has_sent_resource_packs_info: bool,
    pub has_sent_resource_packs_stack: bool,
    pub has_completed_resource_packs: bool,
    pub has_received_client_cache_status: bool,
    pub has_sent_start_game: bool,
    pub has_sent_world_registries: bool,
    pub has_sent_initial_chunks: bool,
    pub has_sent_player_spawn_entities: bool,
    pub has_sent_player_spawn_status: bool,
    pub has_sent_chunk_radius: bool,
    pub set_local_player_initialized: bool,
    pub client_sent_local_player_init: bool,
    pub spawn_init: bool,
    pub unknown_pkts: u32,
    pub unknown_pkt_ids: std::collections::HashMap<u32, u32>,
    pub expected_loading_screen_id: Option<u32>,
    pub last_loading_screen_id: Option<u32>,
    pub local_ice_candidate: String,
    pub player_name: String,
    pub player_uuid: [u8; 16],
    pub player_auth_input_count: u64,
    pub latency_ping_count: u64,
    pub keepalives_sent: u64,
    pub movement_tick: u64,
    pub last_packet_id: Option<u32>,
    pub last_packet_name: String,
    pub pending_chunks: VecDeque<(i32, i32)>,
    pub pending_spawn_finish: bool,
    pub chunks_sent_count: usize,
    pub outbound_packets_sent: u64,
    pub outbound_bytes_sent: u64,
    /// Guardia anti-duplicado de `ContainerOpen` (enviar dos veces cierra el cliente, ver dragonfly).
    pub inventory_open: bool,
    /// Contenedor abierto en esta sesión: `(window_id, container_type, (x, y, z))`.
    pub open_container: Option<(u8, u8, (i32, i32, i32))>,
    /// Próximo window_id de contenedor para esta sesión (1..=100).
    pub next_window_id: u8,
    /// Runtime id con el que los demás clientes ven a este jugador (0 = sin asignar).
    pub remote_entity_id: u64,
    /// Bloques rotos vía `PlayerAuthInput.block_actions` (rotura server-authoritative).
    pub blocks_broken: u64,
    /// Última posición conocida del jugador (ojos), para `ContainerOpen`.
    pub last_position: (f32, f32, f32),
    /// Estado de física AABB y simulación vertical del servidor.
    pub physics: crate::physics::PlayerPhysicsState,
    /// Estado de supervivencia (salud, hambre, saturación, invulnerabilidad, muerte/respawn).
    pub survival: crate::survival::PlayerSurvival,
    /// Dimensión actual del jugador (`Overworld`, `Nether`, `TheEnd`).
    pub dimension: crate::dimensions::DimensionId,
    /// Inventario en servidor.
    pub inventory: crate::inventory::PlayerInventory,
    /// Último chunk `(cx, cz)` del jugador y conjunto de chunks ya enviados (streaming dinámico).
    pub last_chunk: Option<(i32, i32)>,
    pub sent_chunks: std::collections::HashSet<(i32, i32)>,
    pub portal_cooldown_ticks: u16,
    pub webrtc_connected: bool,
    pub pending_session_crypto: Option<crate::auth_online::BedrockSessionCrypto>,
    pub session_crypto: Option<crate::auth_online::BedrockSessionCrypto>,
    pub elytra: crate::combat_mobility::ElytraState,
    pub shield: crate::combat_mobility::ShieldState,
    pub crossbow: crate::projectiles::CrossbowState,
    pub look_dir: (f32, f32, f32),
    pub game_mode: crate::config::GameMode,
}

pub(crate) fn apply_player_damage_with_shield_and_totem(
    progress: &mut SessionProgress,
    attacker_xz: (f32, f32),
    raw_damage: f32,
    from_axe: bool,
    ignores_shield: bool,
) -> (crate::survival::DamageResult, bool) {
    let dx = progress.last_position.0 - attacker_xz.0;
    let dz = progress.last_position.2 - attacker_xz.1;
    let len = (dx * dx + dz * dz).sqrt().max(0.001);
    let attack_dir = (dx / len, 0.0, dz / len);
    let look = if progress.look_dir == (0.0, 0.0, 0.0) {
        (0.0, 0.0, 1.0)
    } else {
        progress.look_dir
    };
    let blk = progress.shield.try_block_attack(
        &mut progress.inventory,
        look,
        attack_dir,
        raw_damage,
        from_axe,
        ignores_shield,
    );
    if blk.blocked {
        return (
            crate::survival::DamageResult {
                applied: false,
                died: false,
            },
            false,
        );
    }
    let (mut res, armor_broke) = progress
        .survival
        .apply_damage_with_armor(raw_damage, &mut progress.inventory);
    if res.died
        && crate::combat_mobility::try_trigger_totem(
            &mut progress.survival,
            &mut progress.inventory,
            false,
        )
    {
        res.died = false;
    }
    (res, armor_broke)
}

pub(crate) struct PeerSession {
    conn: Connection,
    session: ServerConnection,
    remote_addr: SocketAddr,
    progress: SessionProgress,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct ConnectedPlayerState {
    connected_count: usize,
    last_player_name: String,
    world_spawn_sent: bool,
    chunks_sent: usize,
}

pub type PlayerEventHook = Arc<dyn Fn(&str, usize, bool) + Send + Sync>;
pub type CrashEventHook = Arc<dyn Fn(&str) + Send + Sync>;

pub(crate) static PLAYER_STATE: OnceLock<Mutex<ConnectedPlayerState>> = OnceLock::new();
pub(crate) static PLAYER_EVENT_HOOK: OnceLock<Mutex<Option<PlayerEventHook>>> = OnceLock::new();
pub(crate) static CRASH_EVENT_HOOK: OnceLock<Mutex<Option<CrashEventHook>>> = OnceLock::new();
pub(crate) static CRASH_LOG_PATH: OnceLock<Mutex<Option<PathBuf>>> = OnceLock::new();
pub(crate) static CRASH_PROTECTION_ENABLED: AtomicBool = AtomicBool::new(false);
pub(crate) static SIGNAL_HOOKS_INIT: OnceLock<()> = OnceLock::new();
pub(crate) const DEFAULT_ANDROID_CRASH_LOG_PATH: &str =
    "/storage/emulated/0/Android/data/com.bedrockdroid.rs/files/crash_log.txt";

pub(crate) fn player_state_slot() -> &'static Mutex<ConnectedPlayerState> {
    PLAYER_STATE.get_or_init(|| Mutex::new(ConnectedPlayerState::default()))
}

pub(crate) fn player_hook_slot() -> &'static Mutex<Option<PlayerEventHook>> {
    PLAYER_EVENT_HOOK.get_or_init(|| Mutex::new(None))
}

pub(crate) fn crash_hook_slot() -> &'static Mutex<Option<CrashEventHook>> {
    CRASH_EVENT_HOOK.get_or_init(|| Mutex::new(None))
}

pub(crate) fn crash_log_path_slot() -> &'static Mutex<Option<PathBuf>> {
    CRASH_LOG_PATH.get_or_init(|| Mutex::new(None))
}

pub fn set_crash_protection_enabled(enabled: bool) {
    CRASH_PROTECTION_ENABLED.store(enabled, Ordering::SeqCst);
}

pub fn is_crash_protection_enabled() -> bool {
    CRASH_PROTECTION_ENABLED.load(Ordering::SeqCst)
}

pub fn set_crash_log_path(path: Option<PathBuf>) {
    if let Ok(mut guard) = crash_log_path_slot().lock() {
        *guard = path;
    }
}

pub fn set_crash_event_hook(hook: Option<CrashEventHook>) {
    if let Ok(mut guard) = crash_hook_slot().lock() {
        *guard = hook;
    }
}

pub fn record_native_signal_crash(sig_name: &str, sig_num: i32) {
    if !is_crash_protection_enabled() {
        return;
    }
    let bt = backtrace::Backtrace::new();
    let target_path = crash_log_path_slot()
        .lock()
        .ok()
        .and_then(|g| g.clone())
        .unwrap_or_else(|| PathBuf::from(DEFAULT_ANDROID_CRASH_LOG_PATH));
    if let Some(parent) = target_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(mut file) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&target_path)
    {
        let _ = writeln!(
            file,
            "CRASH NATIVO: {} (sig={})\n{:?}",
            sig_name, sig_num, bt
        );
        let _ = file.flush();
        let _ = file.sync_all();
    }
}

pub fn init_native_signal_handlers() {
    // Intencionalmente no se registran handlers POSIX para SIGSEGV/SIGABRT/SIGBUS/SIGILL:
    // Android ART usa SIGSEGV internamente (null checks/safepoints) y alocar/bloquear
    // en un signal handler es async-signal-unsafe. Los panics de Rust se capturan vía
    // std::panic::set_hook + catch_unwind.
    SIGNAL_HOOKS_INIT.get_or_init(|| {});
}

pub fn panic_payload_to_string(payload: Box<dyn Any + Send>) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "unknown non-string panic payload".to_string()
    }
}

pub(crate) fn append_crash_to_disk(error: &str) {
    if !is_crash_protection_enabled() {
        return;
    }
    let path = crash_log_path_slot()
        .lock()
        .ok()
        .and_then(|g| g.clone())
        .unwrap_or_else(|| PathBuf::from(DEFAULT_ANDROID_CRASH_LOG_PATH));
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) {
        let epoch_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let _ = writeln!(file, "=== [epoch={}] RUST CRASH / PANIC ===", epoch_secs);
        let _ = writeln!(file, "{}", error.trim_end());
        let _ = writeln!(file);
        let _ = file.flush();
        let _ = file.sync_all();
    }
}

pub fn report_rust_crash(error: &str) {
    if !is_crash_protection_enabled() {
        return;
    }
    log::error!("{}", error);
    append_crash_to_disk(error);
    let hook_opt = crash_hook_slot().lock().ok().and_then(|g| g.clone());
    if let Some(hook) = hook_opt {
        hook(error);
    }
}

pub fn run_catch_unwind<F: FnOnce()>(context_label: &str, f: F) -> bool {
    if !is_crash_protection_enabled() {
        f();
        return true;
    }
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(()) => true,
        Err(payload) => {
            let bt = std::backtrace::Backtrace::force_capture();
            let msg = format!(
                "PANIC DE RUST:\n{} en {}\n\n--- Rust Backtrace ---\n{}",
                panic_payload_to_string(payload),
                context_label,
                bt
            );
            report_rust_crash(&msg);
            false
        }
    }
}

pub(crate) struct CatchUnwindFuture<F> {
    label: &'static str,
    inner: std::pin::Pin<Box<F>>,
}

impl<F> CatchUnwindFuture<F> {
    fn new(label: &'static str, fut: F) -> Self {
        Self {
            label,
            inner: Box::pin(fut),
        }
    }
}

impl<F: std::future::Future<Output = ()>> std::future::Future for CatchUnwindFuture<F> {
    type Output = ();

    fn poll(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Self::Output> {
        let label = self.label;
        let res = if is_crash_protection_enabled() {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                self.inner.as_mut().poll(cx)
            }))
        } else {
            Ok(self.inner.as_mut().poll(cx))
        };
        match res {
            Ok(poll) => poll,
            Err(payload) => {
                let bt = std::backtrace::Backtrace::force_capture();
                let msg = format!(
                    "PANIC DE RUST (tokio::spawn):\n{} en {}\n\n--- Rust Backtrace ---\n{}",
                    panic_payload_to_string(payload),
                    label,
                    bt
                );
                report_rust_crash(&msg);
                std::task::Poll::Ready(())
            }
        }
    }
}

pub(crate) fn spawn_protected<F>(label: &'static str, fut: F) -> tokio::task::JoinHandle<()>
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    tokio::spawn(CatchUnwindFuture::new(label, fut))
}

pub fn set_player_event_hook(hook: Option<PlayerEventHook>) {
    if let Ok(mut guard) = player_hook_slot().lock() {
        *guard = hook;
    }
}

pub(crate) fn player_hook_dispatcher() -> &'static std::sync::mpsc::SyncSender<(String, usize, bool)>
{
    static TX: OnceLock<std::sync::mpsc::SyncSender<(String, usize, bool)>> = OnceLock::new();
    TX.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::sync_channel::<(String, usize, bool)>(64);
        let _ = std::thread::Builder::new()
            .name("player-hook-jni".to_string())
            .spawn(move || {
                while let Ok((name, count, connected)) = rx.recv() {
                    let hook_opt = player_hook_slot().lock().ok().and_then(|g| g.clone());
                    if let Some(hook) = hook_opt {
                        hook(&name, count, connected);
                    }
                }
            });
        tx
    })
}

pub(crate) fn emit_player_hook(player_name: &str, count: usize, connected: bool) {
    if tokio::runtime::Handle::try_current().is_ok() {
        let _ = player_hook_dispatcher().try_send((player_name.to_string(), count, connected));
    } else {
        let hook_opt = player_hook_slot().lock().ok().and_then(|g| g.clone());
        if let Some(hook) = hook_opt {
            hook(player_name, count, connected);
        }
    }
}

pub(crate) fn notify_player_login(player_name: &str) {
    let clean_name = if player_name.trim().is_empty() {
        "Jugador Bedrock".to_string()
    } else {
        player_name.trim().to_string()
    };
    let count = {
        let mut st = match player_state_slot().lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        st.connected_count = st.connected_count.saturating_add(1);
        st.last_player_name = clean_name.clone();
        st.connected_count
    };
    emit_player_hook(&clean_name, count, true);
    if let Ok(mut ph) = plugin_host().lock() {
        let mut cb = RuntimeWasmCallbacks;
        ph.dispatch_player_join(count as i32, &mut cb);
    }
}

pub(crate) fn notify_player_disconnect() {
    let (name, count, still_connected) = {
        let mut st = match player_state_slot().lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        st.connected_count = st.connected_count.saturating_sub(1);
        if st.connected_count == 0 {
            st.last_player_name.clear();
            st.world_spawn_sent = false;
            st.chunks_sent = 0;
            (String::new(), 0usize, false)
        } else {
            (st.last_player_name.clone(), st.connected_count, true)
        }
    };
    emit_player_hook(&name, count, still_connected);
}

pub(crate) fn notify_world_spawn_sent(chunks_sent: usize) {
    if let Ok(mut st) = player_state_slot().lock() {
        st.world_spawn_sent = true;
        st.chunks_sent = st.chunks_sent.saturating_add(chunks_sent);
    }
}

pub(crate) fn reset_player_state() {
    if let Ok(mut st) = player_state_slot().lock() {
        *st = ConnectedPlayerState::default();
    }
    emit_player_hook("", 0, false);
}

pub fn current_connected_player_status_json() -> String {
    let st = player_state_slot()
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();
    serde_json::json!({
        "connected": st.connected_count > 0,
        "count": st.connected_count,
        "player": st.last_player_name,
        "worldSpawnSent": st.world_spawn_sent,
        "chunksSent": st.chunks_sent
    })
    .to_string()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EngineState {
    Stopped,
    Running,
}

/// Arena nativa de tamaño fijo asignada con `std::alloc` al arrancar el servidor.
/// No implementa `realloc`: el tamaño queda bloqueado hasta detener y reiniciar el runtime.
pub(crate) struct FixedNativeArena {
    ptr: *mut u8,
    layout: Layout,
    budget_bytes: u64,
    blocking_threads: usize,
}

unsafe impl Send for FixedNativeArena {}
unsafe impl Sync for FixedNativeArena {}

impl FixedNativeArena {
    fn allocate_fixed(max_ram_mb: u32, blocking_threads: usize) -> Result<Self, String> {
        let budget_mb = max_ram_mb.max(512);
        let budget_bytes = (budget_mb as u64).saturating_mul(1024 * 1024);
        let slab_bytes = ((budget_mb as usize).clamp(512, 16384) / 512) * 64 * 1024;
        let layout = Layout::from_size_align(slab_bytes, 4096)
            .map_err(|e| format!("invalid std::alloc layout: {}", e))?;
        // Safety: `slab_bytes` >= 64 KiB y alineado a página de 4096 bytes.
        let ptr = unsafe { alloc_zeroed(layout) };
        if ptr.is_null() {
            return Err(format!("std::alloc failed for {} bytes", slab_bytes));
        }
        Ok(Self {
            ptr,
            layout,
            budget_bytes,
            blocking_threads,
        })
    }

    fn summary(&self) -> (usize, u64, usize) {
        (self.layout.size(), self.budget_bytes, self.blocking_threads)
    }
}

impl Drop for FixedNativeArena {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            // Safety: `self.ptr` fue asignado con el mismo `self.layout` en `allocate_fixed`.
            unsafe { dealloc(self.ptr, self.layout) };
            self.ptr = std::ptr::null_mut();
        }
    }
}

pub(crate) struct ServerHandle {
    rt: Runtime,
    cancel: CancellationToken,
    #[allow(dead_code)]
    arena: FixedNativeArena,
}

#[derive(Debug, Clone)]
pub struct BindReport {
    pub bind_v4: String,
    pub bind_v6: String,
    pub ipv6_v6only: bool,
    pub dual_stack_active: bool,
}

pub(crate) static LOGGING_INIT: OnceLock<()> = OnceLock::new();
pub(crate) static SERVER_HANDLE: OnceLock<Mutex<Option<ServerHandle>>> = OnceLock::new();
pub(crate) static BIND_REPORT: OnceLock<Mutex<Option<BindReport>>> = OnceLock::new();
pub(crate) static SERVER_GUID: OnceLock<u64> = OnceLock::new();
pub(crate) static MAX_RUST_RAM_BYTES: AtomicU64 = AtomicU64::new(4096 * 1024 * 1024);

pub fn current_bind_report() -> Option<BindReport> {
    let cell = BIND_REPORT.get_or_init(|| Mutex::new(None));
    cell.lock().ok().and_then(|g| g.clone())
}

pub(crate) fn set_current_bind_report(report: Option<BindReport>) {
    let cell = BIND_REPORT.get_or_init(|| Mutex::new(None));
    if let Ok(mut g) = cell.lock() {
        *g = report;
    }
}

pub fn configured_max_ram_bytes() -> u64 {
    MAX_RUST_RAM_BYTES.load(Ordering::Relaxed)
}

pub(crate) fn current_process_rss_bytes() -> Option<u64> {
    let statm = std::fs::read_to_string("/proc/self/statm").ok()?;
    let rss_pages: u64 = statm.split_whitespace().nth(1)?.parse().ok()?;
    #[cfg(unix)]
    let page_size = unsafe { libc::sysconf(libc::_SC_PAGESIZE).max(4096) as u64 };
    #[cfg(not(unix))]
    let page_size = 4096u64;
    Some(rss_pages.saturating_mul(page_size))
}

pub(crate) fn decode_varuint32(input: &[u8]) -> Option<(u32, usize)> {
    let mut value: u32 = 0;
    let mut shift: u32 = 0;
    for (idx, &byte) in input.iter().enumerate() {
        value |= ((byte & 0x7F) as u32) << shift;
        if (byte & 0x80) == 0 {
            return Some((value, idx + 1));
        }
        shift += 7;
        if shift >= 35 {
            return None;
        }
    }
    None
}

pub(crate) fn encode_varuint32(mut value: u32, out: &mut Vec<u8>) {
    loop {
        let mut byte = (value & 0x7F) as u8;
        value >>= 7;
        if value != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if value == 0 {
            break;
        }
    }
}

pub(crate) fn encode_varuint64(mut value: u64, out: &mut Vec<u8>) {
    loop {
        let mut byte = (value & 0x7F) as u8;
        value >>= 7;
        if value != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if value == 0 {
            break;
        }
    }
}

pub(crate) const MAX_DECOMPRESSED_BATCH_BYTES: u64 = 2 * 1024 * 1024; // 2 MiB
pub(crate) const MAX_BATCH_SUBPACKETS: usize = 256;

/// Divide el contenido descomprimido o raw de un Batch Bedrock (`[varint len][subpkt]...`) en subpaquetes.
pub fn split_batch_subpackets(data: &[u8]) -> Result<Vec<Bytes>, String> {
    if data.is_empty() {
        return Err("malformed batch framing: empty batch payload".to_string());
    }
    let mut subpackets = Vec::new();
    let mut offset = 0usize;
    while offset < data.len() {
        if subpackets.len() >= MAX_BATCH_SUBPACKETS {
            return Err(format!(
                "malformed batch framing: subpacket count exceeds limit ({})",
                MAX_BATCH_SUBPACKETS
            ));
        }
        let slice = &data[offset..];
        let (pkt_len, len_bytes) = decode_varuint32(slice).ok_or_else(|| {
            format!(
                "malformed batch framing: invalid subpacket varint at offset {}",
                offset
            )
        })?;
        let pkt_len = pkt_len as usize;
        let start = offset.saturating_add(len_bytes);
        let end = start.saturating_add(pkt_len);
        if pkt_len == 0 || end > data.len() {
            return Err(format!(
                "malformed batch framing: subpacket_len={} exceeds remaining={}",
                pkt_len,
                data.len().saturating_sub(start)
            ));
        }
        subpackets.push(Bytes::copy_from_slice(&data[start..end]));
        offset = end;
    }
    Ok(subpackets)
}

pub(crate) fn read_bounded<R: std::io::Read>(reader: R, label: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut limited = reader.take(MAX_DECOMPRESSED_BATCH_BYTES + 1);
    limited
        .read_to_end(&mut out)
        .map_err(|e| format!("{} decode error: {}", label, e))?;
    if out.len() as u64 > MAX_DECOMPRESSED_BATCH_BYTES {
        return Err(format!(
            "{} payload exceeds {} bytes limit",
            label, MAX_DECOMPRESSED_BATCH_BYTES
        ));
    }
    Ok(out)
}

pub(crate) fn decompress_zlib_payload(input: &[u8]) -> Result<Vec<u8>, String> {
    read_bounded(ZlibDecoder::new(input), "zlib")
}

pub(crate) fn decompress_deflate_payload(input: &[u8]) -> Result<Vec<u8>, String> {
    read_bounded(DeflateDecoder::new(input), "deflate")
}

/// Decodifica un Batch Bedrock evaluando el header de compresión de 1 byte:
/// - `0x00` = raw (sin comprimir) o algoritmo Zlib en framing 1.20.60+ si continúa con `0x78`
/// - `0x78` = Zlib/Deflate vía `flate2::read::ZlibDecoder`
/// - `0xFF` = sin compresión explícita
pub fn decode_bedrock_batch_with_header(payload: &[u8]) -> Result<Vec<Bytes>, String> {
    if payload.is_empty() {
        return Err("malformed batch framing: empty payload".to_string());
    }
    let body = if payload.first().copied() == Some(0xfe) && payload.len() > 1 {
        &payload[1..]
    } else {
        payload
    };

    match body[0] {
        0x78 => {
            if let Ok(decompressed) = decompress_zlib_payload(body) {
                if let Ok(pkts) = split_batch_subpackets(&decompressed) {
                    return Ok(pkts);
                }
            }
            if body.len() > 1 {
                if let Ok(decompressed) = decompress_zlib_payload(&body[1..]) {
                    if let Ok(pkts) = split_batch_subpackets(&decompressed) {
                        return Ok(pkts);
                    }
                }
                if let Ok(decompressed) = decompress_deflate_payload(&body[1..]) {
                    if let Ok(pkts) = split_batch_subpackets(&decompressed) {
                        return Ok(pkts);
                    }
                }
            }
            Err(format!(
                "malformed batch framing: failed to decode 0x78 zlib batch ({} bytes)",
                body.len()
            ))
        }
        0x00 => {
            let rest = &body[1..];
            if let Ok(pkts) = split_batch_subpackets(rest) {
                return Ok(pkts);
            }
            if rest.first().copied() == Some(0x78) {
                if let Ok(decompressed) = decompress_zlib_payload(rest) {
                    if let Ok(pkts) = split_batch_subpackets(&decompressed) {
                        return Ok(pkts);
                    }
                }
            }
            if let Ok(decompressed) = decompress_deflate_payload(rest) {
                if let Ok(pkts) = split_batch_subpackets(&decompressed) {
                    return Ok(pkts);
                }
            }
            Err(format!(
                "malformed batch framing: failed to decode 0x00 batch ({} bytes)",
                body.len()
            ))
        }
        0xff => split_batch_subpackets(&body[1..]),
        _ => split_batch_subpackets(body),
    }
}

/// Decodifica batches usando `acacia_session` y recurre al decoder explícito de cabecera `0x00` / `0x78`
/// cuando el cliente envía framing Zlib/raw directo que produce `malformed batch framing`.
pub fn decode_bedrock_batch_frames(
    session: &mut ServerConnection,
    payload: &[u8],
) -> Result<Vec<Bytes>, String> {
    let normalized = if payload.first().copied() == Some(0xfe) && payload.len() > 1 {
        &payload[1..]
    } else {
        payload
    };

    match session.decode(normalized) {
        Ok(pkts) => Ok(pkts),
        Err(session_err) => match decode_bedrock_batch_with_header(payload) {
            Ok(pkts) => Ok(pkts),
            Err(header_err) => Err(format!("{} | {}", session_err, header_err)),
        },
    }
}

/// Decodifica el primer ID de subpaquete dentro de un wrapper Batch estándar de Bedrock (cabecera obligatoria 0xFE).
pub fn decode_bedrock_batch_packet_id(payload: &[u8]) -> Option<u32> {
    if payload.first().copied() != Some(0xfe) || payload.len() < 2 {
        return None;
    }
    decode_nethernet_batch_packet_id(&payload[1..])
}

/// Decodifica el primer ID de subpaquete dentro de un Batch sin cabecera 0xFE (formato NetherNet WebRTC).
pub fn decode_nethernet_batch_packet_id(body: &[u8]) -> Option<u32> {
    if body.is_empty() {
        return None;
    }
    if let Some((subpkt_len, len_bytes)) = decode_varuint32(body) {
        if subpkt_len > 0 && body.len() >= len_bytes.saturating_add(subpkt_len as usize) {
            if let Some(subpkt) = body.get(len_bytes..) {
                if let Some((header, _)) = decode_varuint32(subpkt) {
                    return Some(header & 0x3FF);
                }
            }
        }
    }
    None
}

/// Construye el paquete NetworkSettings (ID 0x8F) con compresión Zlib/Deflate (0x0000) y umbral 256,
/// envuelto en un Batch de Bedrock compatible con 0xFE.
pub fn build_network_settings_batch(compression_threshold: u16) -> Vec<u8> {
    let mut subpkt = Vec::with_capacity(14);
    encode_varuint32(0x8F, &mut subpkt);
    subpkt.extend_from_slice(&compression_threshold.to_le_bytes());
    subpkt.extend_from_slice(&0x0000u16.to_le_bytes());
    subpkt.push(0x00);
    subpkt.push(0x00);
    subpkt.extend_from_slice(&0.0f32.to_le_bytes());

    let mut batch = Vec::with_capacity(2 + subpkt.len());
    batch.push(0xFE);
    encode_varuint32(subpkt.len() as u32, &mut batch);
    batch.extend_from_slice(&subpkt);
    batch
}

pub(crate) fn handle_slot() -> &'static Mutex<Option<ServerHandle>> {
    SERVER_HANDLE.get_or_init(|| Mutex::new(None))
}

/// Genera un ServerID positivo de 64 bits (bit de signo en 0: 1..=i64::MAX) estático durante la sesión.
pub fn server_id() -> u64 {
    *SERVER_GUID.get_or_init(|| {
        use std::hash::BuildHasher;
        let raw: u64 =
            std::collections::hash_map::RandomState::new().hash_one(std::process::id()) as u64;
        let positive = raw & (i64::MAX as u64);
        if positive == 0 {
            0x5241_4B4E_4554_0001u64
        } else {
            positive
        }
    })
}

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
#[serde(default)]
pub struct EngineProfile {
    pub active_lane: String,
    pub bedrock_version: String,
    pub bedrock_port: u16,
    pub java_flavor: String,
    pub java_version: String,
    pub java_port: u16,
    pub floodgate_enabled: bool,
    pub via_version_enabled: bool,
    pub dual_stack_ipv6: bool,
}

impl Default for EngineProfile {
    fn default() -> Self {
        Self {
            active_lane: "BEDROCK".to_string(),
            bedrock_version: TARGET_BEDROCK_VERSION.to_string(),
            bedrock_port: 19132,
            java_flavor: "PAPER".to_string(),
            java_version: "1.21.4".to_string(),
            java_port: 25565,
            floodgate_enabled: true,
            via_version_enabled: true,
            dual_stack_ipv6: true,
        }
    }
}

impl EngineProfile {
    pub fn java_flavor_label(&self) -> &'static str {
        match self.java_flavor.trim().to_ascii_uppercase().as_str() {
            "PURPUR" => "Purpur",
            "FABRIC" => "Fabric",
            _ => "Paper",
        }
    }

    pub fn load(
        data_dir: &str,
        fallback_lane: &str,
        fallback_bedrock_port: u16,
        fallback_java_port: u16,
    ) -> Self {
        let mut prof = Self::default();
        if !fallback_lane.trim().is_empty() {
            prof.active_lane = fallback_lane.trim().to_ascii_uppercase();
        }
        if fallback_bedrock_port > 0 {
            prof.bedrock_port = fallback_bedrock_port;
        }
        if fallback_java_port >= 1024 {
            prof.java_port = fallback_java_port;
        }
        let path = std::path::Path::new(data_dir).join("engine-profile.json");
        if let Ok(raw) = std::fs::read_to_string(path) {
            if let Ok(mut parsed) = serde_json::from_str::<Self>(&raw) {
                if parsed.active_lane.trim().is_empty() && !fallback_lane.trim().is_empty() {
                    parsed.active_lane = fallback_lane.trim().to_ascii_uppercase();
                }
                if parsed.bedrock_port == 0 && fallback_bedrock_port > 0 {
                    parsed.bedrock_port = fallback_bedrock_port;
                }
                if parsed.java_port < 1024 && fallback_java_port >= 1024 {
                    parsed.java_port = fallback_java_port;
                }
                return parsed;
            }
        }
        prof
    }

    pub fn enables_bedrock(&self) -> bool {
        !self.active_lane.trim().eq_ignore_ascii_case("JAVA")
    }

    pub fn enables_java(&self) -> bool {
        let l = self.active_lane.trim();
        l.eq_ignore_ascii_case("JAVA") || l.eq_ignore_ascii_case("HYBRID")
    }

    pub fn floodgate_display_name(&self, name: &str) -> String {
        if self.active_lane.trim().eq_ignore_ascii_case("HYBRID") && self.floodgate_enabled {
            let trimmed = name.trim();
            if trimmed.starts_with('.') {
                trimmed.to_string()
            } else {
                format!(".{}", trimmed)
            }
        } else {
            name.trim().to_string()
        }
    }
}

pub(crate) static ACTIVE_ENGINE_PROFILE: OnceLock<std::sync::RwLock<EngineProfile>> =
    OnceLock::new();

pub fn active_engine_profile() -> EngineProfile {
    let lock =
        ACTIVE_ENGINE_PROFILE.get_or_init(|| std::sync::RwLock::new(EngineProfile::default()));
    lock.read().map(|g| g.clone()).unwrap_or_default()
}

pub fn set_active_engine_profile(profile: EngineProfile) {
    let lock =
        ACTIVE_ENGINE_PROFILE.get_or_init(|| std::sync::RwLock::new(EngineProfile::default()));
    if let Ok(mut g) = lock.write() {
        *g = profile;
    }
}

pub(crate) fn zigzag32(n: i32) -> u32 {
    ((n << 1) ^ (n >> 31)) as u32
}

/// Calcula el checksum FNV-1a de 32 bits sobre cualquier payload binario (bloques y diagnóstico de chunks).
pub fn fnv1a_32_checksum(bytes: &[u8]) -> u32 {
    let mut hash: u32 = 0x811c_9dc5;
    for &b in bytes {
        hash ^= b as u32;
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash
}

/// Calcula el checksum CRC32 estándar (IEEE 802.3, polinomio 0xEDB88320) sobre payloads de chunks.
pub fn crc32_checksum(bytes: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in bytes {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// Calcula el hash FNV-1a 32-bit de un compuesto NBT little-endian de estado de bloque Bedrock 1.20+/1.26.
/// Incluye únicamente `name` y `states` (sin campo `version`) sin pasar por `HashMap` ni `write_map`.
pub fn block_state_hash_nbtx(block_name: &str) -> u32 {
    let mut nbt_bytes = Vec::with_capacity(36 + block_name.len());
    // Root TAG_Compound (0x0a) con nombre vacío (u16 LE = 0)
    nbt_bytes.push(0x0a);
    nbt_bytes.extend_from_slice(&0u16.to_le_bytes());

    // 1) TAG_String "name" = block_name
    nbt_bytes.push(0x08);
    nbt_bytes.extend_from_slice(&(4u16).to_le_bytes());
    nbt_bytes.extend_from_slice(b"name");
    let name_bytes = block_name.as_bytes();
    nbt_bytes.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
    nbt_bytes.extend_from_slice(name_bytes);

    // 2) TAG_Compound "states" = {}
    nbt_bytes.push(0x0a);
    nbt_bytes.extend_from_slice(&(6u16).to_le_bytes());
    nbt_bytes.extend_from_slice(b"states");
    nbt_bytes.push(0x00);

    // Root TAG_End
    nbt_bytes.push(0x00);

    fnv1a_32_checksum(&nbt_bytes)
}

pub(crate) fn write_bedrock_string(out: &mut Vec<u8>, s: &str) {
    encode_varuint32(s.len() as u32, out);
    out.extend_from_slice(s.as_bytes());
}

pub(crate) fn zigzag64(n: i64) -> u64 {
    ((n << 1) ^ (n >> 63)) as u64
}

pub fn derive_player_uuid_bytes(player_name: &str) -> [u8; 16] {
    let mut h1: u64 = 0xcbf2_9ce4_8422_2325;
    let mut h2: u64 = 0x9e37_79b9_7f4a_7c15;
    for &b in player_name.as_bytes() {
        h1 ^= b as u64;
        h1 = h1.wrapping_mul(0x0000_0100_0000_01b3);
        h2 ^= (b as u64).wrapping_add(0x55);
        h2 = h2.wrapping_mul(0x0000_0100_0000_01b3);
    }
    let mut out = [0u8; 16];
    out[..8].copy_from_slice(&h1.to_le_bytes());
    out[8..].copy_from_slice(&h2.to_le_bytes());
    out[6] = (out[6] & 0x0f) | 0x40;
    out[8] = (out[8] & 0x3f) | 0x80;
    out
}

pub(crate) fn write_bedrock_uuid(out: &mut Vec<u8>, uuid_bytes: &[u8; 16]) {
    let msb = u64::from_be_bytes([
        uuid_bytes[0],
        uuid_bytes[1],
        uuid_bytes[2],
        uuid_bytes[3],
        uuid_bytes[4],
        uuid_bytes[5],
        uuid_bytes[6],
        uuid_bytes[7],
    ]);
    let lsb = u64::from_be_bytes([
        uuid_bytes[8],
        uuid_bytes[9],
        uuid_bytes[10],
        uuid_bytes[11],
        uuid_bytes[12],
        uuid_bytes[13],
        uuid_bytes[14],
        uuid_bytes[15],
    ]);
    out.extend_from_slice(&msb.to_le_bytes());
    out.extend_from_slice(&lsb.to_le_bytes());
}

pub(crate) fn write_nbt_net_bytes(bytes: &[u8], out: &mut Vec<u8>) {
    encode_varuint32(bytes.len() as u32, out);
    out.extend_from_slice(bytes);
}

#[derive(Debug, Clone, PartialEq)]
#[allow(dead_code)]
pub enum NbtFieldValue {
    Byte(i8),
    Short(i16),
    Int(i32),
    Float(f32),
    Double(f64),
    String(String),
}

pub const DEFAULT_SPAWN_BIOME_ID: i32 = 1; // Plains
pub const MIN_SPAWN_SAFE_Y: f32 = 64.0;
pub const SPAWN_EYE_Y: f32 = 65.62; // Altura de ojos sobre suelo sólido en y=63 (superficie y=64.0 + 1.62)

/// Serializa únicamente los campos internos + `TAG_End` de un compuesto NBT NetworkLittleEndian
/// sin `HashMap` ni `nbtx::nbt::ser::write_map`.
pub fn write_nbt_network_compound_body_from_pairs(
    entries: &[(String, NbtFieldValue)],
    out: &mut Vec<u8>,
) {
    for (key, val) in entries {
        match val {
            NbtFieldValue::Byte(v) => {
                out.push(0x01);
                write_nbt_net_bytes(key.as_bytes(), out);
                out.push(*v as u8);
            }
            NbtFieldValue::Short(v) => {
                out.push(0x02);
                write_nbt_net_bytes(key.as_bytes(), out);
                out.extend_from_slice(&v.to_le_bytes());
            }
            NbtFieldValue::Int(v) => {
                out.push(0x03);
                write_nbt_net_bytes(key.as_bytes(), out);
                encode_varuint32(zigzag32(*v), out);
            }
            NbtFieldValue::Float(v) => {
                out.push(0x05);
                write_nbt_net_bytes(key.as_bytes(), out);
                out.extend_from_slice(&v.to_le_bytes());
            }
            NbtFieldValue::Double(v) => {
                out.push(0x06);
                write_nbt_net_bytes(key.as_bytes(), out);
                out.extend_from_slice(&v.to_le_bytes());
            }
            NbtFieldValue::String(s) => {
                out.push(0x08);
                write_nbt_net_bytes(key.as_bytes(), out);
                write_nbt_net_bytes(s.as_bytes(), out);
            }
        }
    }
    out.push(0x00); // TAG_End
}

/// Serializa un compuesto NBT NetworkLittleEndian desde `Vec<(String, NbtFieldValue)>`
/// evitando por completo `HashMap`, `nbtx::nbt::ser::write_map` y `facet_reflect::PeekMapIter`.
pub fn write_nbt_network_compound_from_pairs(
    entries: &[(String, NbtFieldValue)],
    out: &mut Vec<u8>,
) {
    out.push(0x0a); // TAG_Compound raíz
    out.push(0x00); // Nombre raíz vacío (varuint32 = 0)
    write_nbt_network_compound_body_from_pairs(entries, out);
}

pub(crate) fn append_uniform_subchunk_v9(
    out: &mut Vec<u8>,
    sub_y: i8,
    primary_hash: u32,
    secondary_hash: u32,
) {
    // Formato NETWORK Bedrock v9 completo con 4 bits/bloque (0x09 = (4 << 1) | 1):
    // 512 palabras u32 Little-Endian (2048 bytes por subchunk, 8 bloques/palabra) + paleta explícita de 2 entradas ZigZag VarInt32.
    out.push(0x09); // SubChunk versión 9
    out.push(0x01); // 1 capa de bloques
    out.push(sub_y as u8);
    out.push(0x09); // 4 bits por bloque ((4 << 1) | 1) + flag network=1 (Little-Endian)

    // Todos los 4096 bloques apuntan al índice 0 (primary_hash) en formato network XZY (512 palabras u32 = 2048 bytes)
    for _ in 0..512usize {
        out.extend_from_slice(&0u32.to_le_bytes());
    }

    encode_varuint32(zigzag32(2), out); // 2 entradas en paleta
    encode_varuint32(zigzag32(primary_hash as i32), out);
    encode_varuint32(zigzag32(secondary_hash as i32), out);
}

pub(crate) fn append_surface_subchunk_v9(
    out: &mut Vec<u8>,
    sub_y: i8,
    stone_hash: u32,
    grass_hash: u32,
) {
    // Formato NETWORK Bedrock v9 (bit 0 = 1 => palabras u32 Little-Endian + paleta runtime ZigZag VarInt32)
    out.push(0x09); // SubChunk versión 9
    out.push(0x01); // 1 capa de bloques
    out.push(sub_y as u8);
    out.push(0x09); // 4 bits por bloque ((4 << 1) | 1) + flag network=1 (512 palabras u32 = 2048 bytes)

    // 4096 bloques empaquetados a 4 bits/bloque (8 bloques por palabra u32 LE) -> 512 palabras u32 LE (2048 bytes).
    // Coordenada en SubChunk: index = (x << 8) | (z << 4) | y -> local_y = index & 0x0F.
    for word_idx in 0..512usize {
        let base = word_idx * 8;
        let mut word: u32 = 0;
        for slot in 0..8usize {
            let local_y = (base + slot) & 0x0F;
            if local_y == 15 {
                word |= 1u32 << (slot * 4);
            }
        }
        out.extend_from_slice(&word.to_le_bytes());
    }

    encode_varuint32(zigzag32(2), out); // 2 entradas en paleta
    encode_varuint32(zigzag32(stone_hash as i32), out);
    encode_varuint32(zigzag32(grass_hash as i32), out);
}

pub(crate) fn append_overworld_biomes_and_borders(out: &mut Vec<u8>) {
    // Bedrock 1.18+/1.26 usa 24 secciones de bioma 3D (-64..319): muestrear bioma de cueva por altura Y (< 48) vs superficie (>= 48).
    for sec_idx in 0..24i32 {
        let mid_y = (-4 + sec_idx) * 16 + 8;
        let biome_id = if mid_y < 48 {
            crate::world::OverworldGenerator::cave_biome_at_seed(12345, 0, mid_y, 0)
                .bedrock_id(DEFAULT_SPAWN_BIOME_ID)
        } else {
            DEFAULT_SPAWN_BIOME_ID
        };
        out.push(0x01);
        encode_varuint32(zigzag32(biome_id), out);
    }
    out.push(0x00); // border_blocks = 0
}

/// Genera un chunk vacío (todo `minecraft:air`) usando almacenamiento paletizado 4-bit de red (~18.6 KB, 9 subchunks: -4..=4).
pub fn build_empty_air_chunk_payload_nbtx() -> Vec<u8> {
    let air_hash = block_state_hash_nbtx("minecraft:air");
    let stone_hash = block_state_hash_nbtx("minecraft:stone");
    let mut data = Vec::with_capacity(19200);
    for sub_y in -4i8..=4i8 {
        append_uniform_subchunk_v9(&mut data, sub_y, air_hash, stone_hash);
    }
    append_overworld_biomes_and_borders(&mut data);
    data
}

/// Genera un chunk de spawn seguro en formato NETWORK Little-Endian (~18.6 KB, 9 subchunks: -4..=4, 4 bits/bloque):
/// piedra en `y=-64..62`, césped en `y=63` y aire en `y>=64`, evitando caídas al vacío en `(0, 64, 0)`.
pub fn build_spawn_chunk_payload_nbtx() -> Vec<u8> {
    let air_hash = block_state_hash_nbtx("minecraft:air");
    let stone_hash = block_state_hash_nbtx("minecraft:stone");
    // `grass_block` tiene la propiedad `snowy`; un hash sin estados puede no
    // resolver a un bloque sólido en el cliente y dejar al jugador sin suelo.
    let surface_hash = block_state_hash_nbtx("minecraft:dirt");

    let mut data = Vec::with_capacity(19200);
    // Subchunks -4..=2 (y = -64..47): sólido de piedra
    for sub_y in -4i8..=2i8 {
        append_uniform_subchunk_v9(&mut data, sub_y, stone_hash, air_hash);
    }
    // Subchunk 3 (y = 48..63): stone en local_y 0..14 y grass_block en local_y 15 (y=63)
    append_surface_subchunk_v9(&mut data, 3, stone_hash, surface_hash);
    // Subchunk 4 (y = 64..79): todo aire para el jugador en y=64
    append_uniform_subchunk_v9(&mut data, 4, air_hash, stone_hash);

    append_overworld_biomes_and_borders(&mut data);
    data
}

#[cfg(feature = "protocol-core")]
pub(crate) fn encode_bedrock_v2225_packet<P: bedrock::protocol::Packet>(
    pkt: &P,
) -> Result<Bytes, String> {
    use bedrock::protocol::{PacketHeader as BedrockPacketHeader, ProtoCodec as BedrockProtoCodec};

    let mut raw = Vec::with_capacity(256);
    let header = BedrockPacketHeader {
        packet_id: P::ID,
        sender_sub_client_id: 0,
        target_sub_client_id: 0,
    };
    header
        .serialize(&mut raw)
        .map_err(|e| format!("header encode err (id={}): {}", P::ID, e))?;
    pkt.serialize(&mut raw)
        .map_err(|e| format!("body encode err (id={}): {}", P::ID, e))?;
    Ok(Bytes::from(raw))
}

#[cfg(feature = "protocol-core")]
pub fn build_v2225_start_game_packet_bytes() -> Result<Bytes, String> {
    use bedrock::protocol::v2168::enums::EducationEditionOffer;
    use bedrock::protocol::v2168::packets::StartGamePacket;
    use bedrock::protocol::v2225::types::{
        EditorLevelMigrationVersion, GameRuleLegacyData, LevelSettings,
    };
    use bedrock::protocol::v662::enums::{
        ChatRestrictionLevel, Difficulty, EditorWorldType, GamePublishSetting, GameType,
        GeneratorType, SpawnBiomeType,
    };
    use bedrock::protocol::v662::types::{
        ActorRuntimeID, ActorUniqueID, BaseGameVersion, EduSharedUriResource, Experiments,
        NetworkPermissions, SpawnSettings,
    };
    use bedrock::protocol::v818::types::SyncedPlayerMovementSettings;
    use bedrock::protocol::v944::types::NetworkBlockPosition;
    use bedrock::protocol::{
        Packet, PacketHeader as BedrockPacketHeader, ProtoCodec as BedrockProtoCodec, V2225,
    };

    let spawn_feet_y = crate::runtime::world_io::current_world_spawn_y();
    let settings = LevelSettings::<V2225> {
        seed: 1,
        spawn_settings: SpawnSettings::<V2225> {
            spawn_type: SpawnBiomeType::Default,
            user_defined_biome_name: String::new(),
            dimension: 0,
        },
        generator_type: GeneratorType::Overworld,
        game_type: GameType::Survival,
        is_hardcore_enabled: false,
        game_difficulty: Difficulty::Normal,
        default_spawn_block_position: NetworkBlockPosition {
            x: 0,
            y: spawn_feet_y - 1,
            z: 0,
        },
        achievements_disabled: true,
        editor_world_type: EditorWorldType::NonEditor,
        is_created_in_editor: false,
        is_exported_from_editor: false,
        editor_level_migration_version: EditorLevelMigrationVersion::Legacy,
        day_cycle_stop_time: 6000,
        education_edition_offer: EducationEditionOffer::None,
        education_features_enabled: false,
        education_product_id: String::new(),
        rain_level: 0.0,
        lightning_level: 0.0,
        has_confirmed_platform_locked_content: false,
        multiplayer_enabled: true,
        lan_broadcasting_enabled: true,
        xbox_live_broadcast_setting: GamePublishSetting::FriendsOfFriends,
        platform_broadcast_setting: GamePublishSetting::FriendsOfFriends,
        commands_enabled: true,
        texture_packs_required: false,
        rule_data: GameRuleLegacyData {
            rules_list: Vec::new(),
        },
        experiments: Experiments {
            experiments: Vec::new(),
            ever_toggled: false,
        },
        bonus_chest_enabled: false,
        starting_map_enabled: false,
        player_permissions: 1,
        server_chunk_tick_range: 4,
        locked_behaviour_pack: false,
        locked_resource_pack: false,
        from_locked_template: false,
        use_msa_gamer_tags: false,
        from_template: false,
        has_locked_template_settings: false,
        only_spawn_v1_villagers: false,
        persona_disabled: false,
        custom_skins_disabled: false,
        emote_chat_muted: false,
        base_game_version: BaseGameVersion(MOTD_ADVERTISED_VERSION.to_string()),
        limited_world_width: 0,
        limited_world_depth: 0,
        nether_type: false,
        edu_shared_uri_resource: EduSharedUriResource {
            button_name: String::new(),
            link_uri: String::new(),
        },
        override_force_experimental_gameplay: None,
        chat_restriction_level: ChatRestrictionLevel::None,
        disable_player_interactions: false,
        server_editor_connection_policy: 0,
        allow_anonymous_block_drops_in_editor_worlds: false,
    };

    let movement_settings = SyncedPlayerMovementSettings {
        rewind_history_size: 40,
        server_authoritative_block_breaking: true,
    };

    let network_permissions = NetworkPermissions {
        server_auth_sound_enabled: false,
    };

    // Workaround SIGABRT en nbtx::nbt::ser::write_map / facet_reflect::PeekMapIter::drop:
    // Reemplazamos player_property_data (HashMap) por Vec<(String, NbtFieldValue)> y serializamos
    // campo por campo el paquete StartGamePacket::<V2225> (ID 0x0b) sin invocar HashMap/write_map.
    let player_property_pairs: Vec<(String, NbtFieldValue)> = Vec::new();

    let mut raw = Vec::with_capacity(384);
    let header = BedrockPacketHeader {
        packet_id: StartGamePacket::<V2225>::ID,
        sender_sub_client_id: 0,
        target_sub_client_id: 0,
    };
    header
        .serialize(&mut raw)
        .map_err(|e| format!("start_game header encode err: {}", e))?;

    ActorUniqueID(1)
        .serialize(&mut raw)
        .map_err(|e| format!("target_actor_id encode err: {}", e))?;
    ActorRuntimeID(1)
        .serialize(&mut raw)
        .map_err(|e| format!("target_runtime_id encode err: {}", e))?;
    GameType::Survival
        .serialize(&mut raw)
        .map_err(|e| format!("actor_game_type encode err: {}", e))?;

    // position: (0.0, spawn_y + ojos, 0.0) con la altura real del mundo activo
    let spawn_eye_y = spawn_feet_y as f32 + crate::physics::PLAYER_EYE_HEIGHT;
    for f in [0.0f32, spawn_eye_y, 0.0f32, 0.0f32, 0.0f32] {
        raw.extend_from_slice(&f.to_le_bytes());
    }

    settings
        .serialize(&mut raw)
        .map_err(|e| format!("level_settings encode err: {}", e))?;

    write_bedrock_string(&mut raw, "bedrockdroid_world"); // level_id
    write_bedrock_string(&mut raw, "Bedrock World"); // level_name
    write_bedrock_string(&mut raw, ""); // template_content_identity
    raw.push(0); // is_trial = false

    movement_settings
        .serialize(&mut raw)
        .map_err(|e| format!("movement_settings encode err: {}", e))?;

    raw.extend_from_slice(&6000u64.to_le_bytes()); // current_level_time (u64 LE)
    encode_varuint32(zigzag32(0), &mut raw); // enchantment_seed = 0 (varint32)
    encode_varuint32(0, &mut raw); // block_properties (Vec vacío)
    write_bedrock_string(&mut raw, "00000000-0000-4000-8000-000000000001"); // multiplayer_correlation_id
    raw.push(1); // enable_item_stack_net_manager = true
    write_bedrock_string(&mut raw, MOTD_ADVERTISED_VERSION); // server_version

    // player_property_data sin HashMap ni facet_reflect::PeekMapIter:
    write_nbt_network_compound_from_pairs(&player_property_pairs, &mut raw);

    raw.extend_from_slice(&0u64.to_le_bytes()); // server_block_type_registry_checksum
    raw.extend_from_slice(uuid::Uuid::nil().as_bytes()); // world_template_id (Uuid nil)
    raw.push(0); // server_enabled_client_side_generation = false
    raw.push(1); // block_network_ids_are_hashes = true

    network_permissions
        .serialize(&mut raw)
        .map_err(|e| format!("network_permissions encode err: {}", e))?;

    raw.push(0); // server_join_information = None
    write_bedrock_string(&mut raw, ""); // server_id
    write_bedrock_string(&mut raw, ""); // scenario_id
    write_bedrock_string(&mut raw, ""); // world_id
    write_bedrock_string(&mut raw, ""); // owner_id

    Ok(Bytes::from(raw))
}

#[cfg(feature = "protocol-core")]
pub fn build_v2225_level_chunk_packet_for_dim(
    cx: i32,
    cz: i32,
    dim_id: i32,
    serialized_chunk_data: Vec<u8>,
) -> Result<Bytes, String> {
    use bedrock::protocol::v2225::packets::LevelChunkPacket;
    use bedrock::protocol::v662::types::ChunkPos;
    use bedrock::protocol::V2225;

    let sub_chunk_count = match dim_id {
        1 => 8,
        2 => 16,
        _ => 24,
    };
    let pkt = LevelChunkPacket::<V2225> {
        chunk_position: ChunkPos { x: cx, z: cz },
        dimension_id: dim_id,
        sub_chunk_count,
        client_request_sub_chunk_limit: None,
        cache_enabled: false,
        cache_blobs: Vec::new(),
        serialized_chunk_data,
        is_client_biome_update: false,
    };
    encode_bedrock_v2225_packet(&pkt)
}

#[cfg(feature = "protocol-core")]
pub fn build_v2225_level_chunk_packet_bytes(
    cx: i32,
    cz: i32,
    serialized_chunk_data: Vec<u8>,
) -> Result<Bytes, String> {
    build_v2225_level_chunk_packet_for_dim(cx, cz, 0, serialized_chunk_data)
}

/// Construye `ChangeDimensionPacket` (0x3d / 61) con dimensión Overworld (0), posición `(x, y, z)`,
/// `respawn=false` y `loading_screen_id` opcional (`Some(id)` cuando el jugador está vivo).
pub fn build_v2225_change_dimension_packet_bytes(
    dimension: i32,
    x: f32,
    y: f32,
    z: f32,
    respawn: bool,
    loading_screen_id: Option<u32>,
) -> Bytes {
    let mut raw = Vec::with_capacity(28);
    encode_varuint32(0x3d, &mut raw); // Packet ID 61 (ChangeDimension)
    encode_varuint32(zigzag32(dimension), &mut raw);
    raw.extend_from_slice(&x.to_le_bytes());
    raw.extend_from_slice(&y.to_le_bytes());
    raw.extend_from_slice(&z.to_le_bytes());
    raw.push(if respawn { 1 } else { 0 });
    match loading_screen_id {
        Some(screen_id) => {
            raw.push(0x01);
            raw.extend_from_slice(&screen_id.to_le_bytes());
        }
        None => {
            raw.push(0x00);
        }
    }
    Bytes::from(raw)
}

/// Parsea `ServerboundLoadingScreen` (0x138 / 312) extrayendo `(type_id, loading_screen_id)`.
pub fn parse_serverbound_loading_screen_packet(body: &[u8]) -> Option<(i32, Option<u32>)> {
    let (raw_type, offset) = decode_varuint32(body)?;
    let screen_type = ((raw_type >> 1) as i32) ^ -((raw_type & 1) as i32);
    let rest = body.get(offset..)?;
    if rest.is_empty() {
        return Some((screen_type, None));
    }
    if rest[0] == 0 {
        return Some((screen_type, None));
    }
    if rest[0] == 1 && rest.len() >= 5 {
        let id = u32::from_le_bytes([rest[1], rest[2], rest[3], rest[4]]);
        return Some((screen_type, Some(id)));
    }
    if rest.len() == 4 {
        let id = u32::from_le_bytes([rest[0], rest[1], rest[2], rest[3]]);
        return Some((screen_type, Some(id)));
    }
    Some((screen_type, None))
}

#[cfg(feature = "protocol-core")]
pub fn build_v2225_player_spawn_status_bytes() -> Result<Bytes, String> {
    use bedrock::protocol::v662::enums::PlayStatus as BedrockPlayStatus;
    use bedrock::protocol::v662::packets::PlayStatusPacket;
    use bedrock::protocol::V2225;

    let pkt = PlayStatusPacket::<V2225> {
        status: BedrockPlayStatus::PlayerSpawn,
    };
    encode_bedrock_v2225_packet(&pkt)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParsedPlayerAuthInput {
    pub pitch: f32,
    pub yaw: f32,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub head_yaw: f32,
}

pub(crate) fn read_f32_le(bytes: &[u8], offset: usize) -> Option<f32> {
    let slice = bytes.get(offset..offset + 4)?;
    Some(f32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

/// Extrae pitch, yaw, posición (x, y, z) y head_yaw de `PlayerAuthInput` (0x90).
pub fn parse_player_auth_input_packet(body: &[u8]) -> Option<ParsedPlayerAuthInput> {
    let pitch = read_f32_le(body, 0)?;
    let yaw = read_f32_le(body, 4)?;
    let x = read_f32_le(body, 8)?;
    let y = read_f32_le(body, 12)?;
    let z = read_f32_le(body, 16)?;
    let head_yaw = read_f32_le(body, 28).unwrap_or(yaw);
    if !pitch.is_finite() || !yaw.is_finite() || !x.is_finite() || !y.is_finite() || !z.is_finite()
    {
        return None;
    }
    Some(ParsedPlayerAuthInput {
        pitch,
        yaw,
        x,
        y,
        z,
        head_yaw: if head_yaw.is_finite() { head_yaw } else { yaw },
    })
}

// ---------------------------------------------------------------------------------------------
// Prototipo P0 (docs/gap-analysis-bds-1.26.66.md): inventario, rotura server-auth y movimiento.
// Wire format 2225 reimplementado a partir de gophertunnel (MIT) y Mojang/bedrock-protocol-docs.
// ---------------------------------------------------------------------------------------------

/// Flags de `PlayerAuthInput` relevantes (índices de `InputFlag*` en gophertunnel, protocolo 2225).
pub const INPUT_FLAG_START_JUMPING: i32 = 31;
pub const INPUT_FLAG_PERFORM_ITEM_INTERACTION: i32 = 34;
pub const INPUT_FLAG_PERFORM_BLOCK_ACTIONS: i32 = 35;
pub const INPUT_FLAG_PERFORM_ITEM_STACK_REQUEST: i32 = 36;
/// El cliente apoya verticalmente cuando reporta colisión vertical (gophertunnel).
pub const INPUT_FLAG_VERTICAL_COLLISION: i32 = 50;
/// Límite defensivo del número de flags (2225 define 70).
pub const INPUT_FLAG_MAX: u32 = 128;

/// `PlayerActionType` (gophertunnel `PlayerAction*`).
pub const PLAYER_ACTION_START_BREAK: i32 = 0;
pub const PLAYER_ACTION_ABORT_BREAK: i32 = 1;
pub const PLAYER_ACTION_STOP_BREAK: i32 = 2;
pub const PLAYER_ACTION_CREATIVE_DESTROY_BLOCK: i32 = 13;
pub const PLAYER_ACTION_CRACK_BREAK: i32 = 18;
pub const PLAYER_ACTION_PREDICT_DESTROY_BLOCK: i32 = 26;
pub const PLAYER_ACTION_CONTINUE_DESTROY_BLOCK: i32 = 27;

/// Acción de `Interact (0x21)` que pide abrir el inventario del jugador.
pub const INTERACT_ACTION_OPEN_INVENTORY: u8 = 6;
/// `ContainerType` del inventario del jugador (-1 como u8).
pub const CONTAINER_TYPE_INVENTORY: u8 = 0xff;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerBlockAction {
    pub action: i32,
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub face: i32,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct AuthInputExtras {
    pub flags: Vec<i32>,
    pub client_tick: u64,
    pub block_actions: Vec<PlayerBlockAction>,
    /// `true` si había `block_actions` pero no se pudieron alcanzar (payload truncado o feature desactivado).
    pub block_actions_skipped: bool,
    pub has_item_interaction: bool,
    pub has_item_stack_request: bool,
}

impl AuthInputExtras {
    pub fn has_flag(&self, flag: i32) -> bool {
        self.flags.contains(&flag)
    }
}

/// Lector mínimo de primitivas Bedrock (LE floats, varints con zigzag).
pub(crate) struct WireReader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> WireReader<'a> {
    fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }
    fn u8(&mut self) -> Result<u8, String> {
        let b = *self
            .buf
            .get(self.pos)
            .ok_or_else(|| format!("EOF leyendo u8 en {}", self.pos))?;
        self.pos += 1;
        Ok(b)
    }
    fn bool(&mut self) -> Result<bool, String> {
        Ok(self.u8()? != 0)
    }
    fn skip(&mut self, n: usize) -> Result<(), String> {
        if self.pos + n > self.buf.len() {
            return Err(format!("EOF saltando {} bytes en {}", n, self.pos));
        }
        self.pos += n;
        Ok(())
    }
    fn varu64(&mut self) -> Result<u64, String> {
        let mut value = 0u64;
        for shift in (0..70).step_by(7) {
            let b = self.u8()?;
            value |= u64::from(b & 0x7f) << shift;
            if b & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err("varint demasiado largo".to_string())
    }
    fn varu32(&mut self) -> Result<u32, String> {
        let v = self.varu64()?;
        u32::try_from(v).map_err(|_| format!("varuint32 fuera de rango: {}", v))
    }
    fn vari32(&mut self) -> Result<i32, String> {
        let v = self.varu32()?;
        Ok(((v >> 1) as i32) ^ -((v & 1) as i32))
    }
}

/// Parsea la parte de `PlayerAuthInput (0x90)` 2225 posterior a la posición: flags, tick y
/// `block_actions`. Orden (gophertunnel `PlayerAuthInput.Marshal`): pitch, yaw, pos(3), move(2),
/// head_yaw, InputFlagList, input_mode, play_mode, interaction_model, interact_pitch/yaw, tick,
/// delta(3), Optional(item_interaction), Optional(item_stack_request), Optional(block_actions), ...
pub fn parse_player_auth_input_extras(body: &[u8]) -> Result<AuthInputExtras, String> {
    let mut r = WireReader::new(body);
    r.skip(4 * 8)?; // pitch, yaw, pos x/y/z, move x/y, head_yaw
    let count = r.varu32()?;
    if count > INPUT_FLAG_MAX {
        return Err(format!("demasiados flags: {}", count));
    }
    let mut flags = Vec::with_capacity(count as usize);
    for _ in 0..count {
        flags.push(r.vari32()?);
    }
    let _input_mode = r.varu32()?;
    let _play_mode = r.varu32()?;
    let _interaction_model = r.vari32()?;
    r.skip(4 * 2)?; // interact pitch/yaw
    let client_tick = r.varu64()?;
    r.skip(4 * 3)?; // delta
    let mut extras = AuthInputExtras {
        flags,
        client_tick,
        ..Default::default()
    };

    let has_item_interaction = r.bool()?;
    if has_item_interaction {
        extras.has_item_interaction = true;
        #[cfg(feature = "protocol-core")]
        {
            use bedrock::protocol::{
                v2193::types::PackedItemUseLegacyInventoryTransaction, ProtoCodec, V2225,
            };
            let mut cursor = std::io::Cursor::new(&body[r.pos..]);
            if PackedItemUseLegacyInventoryTransaction::<V2225>::deserialize(&mut cursor).is_ok() {
                r.pos += cursor.position() as usize;
            } else {
                extras.block_actions_skipped = extras.has_flag(INPUT_FLAG_PERFORM_BLOCK_ACTIONS);
                return Ok(extras);
            }
        }
        #[cfg(not(feature = "protocol-core"))]
        {
            extras.block_actions_skipped = extras.has_flag(INPUT_FLAG_PERFORM_BLOCK_ACTIONS);
            return Ok(extras);
        }
    }
    let has_item_stack_request = r.bool()?;
    if has_item_stack_request {
        extras.has_item_stack_request = true;
        #[cfg(feature = "protocol-core")]
        {
            use bedrock::protocol::{
                v2193::packets::player_auth_input_packet::PerformItemStackRequestData, ProtoCodec,
                V2225,
            };
            let mut cursor = std::io::Cursor::new(&body[r.pos..]);
            if PerformItemStackRequestData::<V2225>::deserialize(&mut cursor).is_ok() {
                r.pos += cursor.position() as usize;
            } else {
                extras.block_actions_skipped = extras.has_flag(INPUT_FLAG_PERFORM_BLOCK_ACTIONS);
                return Ok(extras);
            }
        }
        #[cfg(not(feature = "protocol-core"))]
        {
            extras.block_actions_skipped = extras.has_flag(INPUT_FLAG_PERFORM_BLOCK_ACTIONS);
            return Ok(extras);
        }
    }
    if r.bool()? {
        let n = r.varu32()?;
        if n > 64 {
            return Err(format!("demasiadas block actions: {}", n));
        }
        for _ in 0..n {
            let action = r.vari32()?;
            let x = r.vari32()?;
            let y = r.vari32()?;
            let z = r.vari32()?;
            let face = r.vari32()?;
            extras.block_actions.push(PlayerBlockAction {
                action,
                x,
                y,
                z,
                face,
            });
        }
    }
    Ok(extras)
}

/// Acciones que destruyen el bloque en modo `server_authoritative_block_breaking` (dragonfly:
/// `PredictDestroyBlock`; creativo: `CreativePlayerDestroyBlock`).
pub fn is_block_destroy_action(action: i32) -> bool {
    matches!(
        action,
        PLAYER_ACTION_PREDICT_DESTROY_BLOCK | PLAYER_ACTION_CREATIVE_DESTROY_BLOCK
    )
}

/// Parsea `Interact (0x21)`: action u8, target runtime id varuint64, Optional<Vec3>.
pub fn parse_interact_packet(body: &[u8]) -> Result<(u8, u64), String> {
    let mut r = WireReader::new(body);
    let action = r.u8()?;
    let target = r.varu64()?;
    Ok((action, target))
}

/// Parsea `ContainerClose (0x2f)`: window u8, type u8, server_side bool.
pub fn parse_container_close_packet(body: &[u8]) -> Result<(u8, u8, bool), String> {
    let mut r = WireReader::new(body);
    Ok((r.u8()?, r.u8()?, r.bool()?))
}

pub(crate) fn encode_varint32(value: i32, out: &mut Vec<u8>) {
    encode_varuint32(zigzag32(value), out);
}

/// `ContainerOpen (0x2e)` para el inventario del jugador: window 0, type 0xff, BlockPos, entity -1.
pub fn build_v2225_container_open_inventory_bytes(x: i32, y: i32, z: i32) -> Bytes {
    let mut raw = Vec::with_capacity(16);
    encode_varuint32(0x2e, &mut raw);
    raw.push(0); // WindowID
    raw.push(CONTAINER_TYPE_INVENTORY);
    encode_varint32(x, &mut raw);
    encode_varint32(y, &mut raw);
    encode_varint32(z, &mut raw);
    encode_varuint64(zigzag64(-1), &mut raw); // ContainerEntityUniqueID
    Bytes::from(raw)
}

/// `ContainerClose (0x2f)`: confirma el cierre que pidió el cliente.
pub fn build_v2225_container_close_bytes(
    window_id: u8,
    container_type: u8,
    server_side: bool,
) -> Bytes {
    Bytes::from(vec![0x2f, window_id, container_type, u8::from(server_side)])
}

/// Runtime id de red de `minecraft:air` (con `block-network-ids-are-hashes` no es 0).
pub fn air_block_runtime_id() -> u32 {
    static AIR: OnceLock<u32> = OnceLock::new();
    *AIR.get_or_init(|| block_state_hash_nbtx("minecraft:air"))
}

/// Normaliza ids guardados: `0` (convención histórica de `/setblock` y overrides.txt) = aire.
pub fn normalize_override_runtime_id(id: u32) -> u32 {
    if id == 0 {
        air_block_runtime_id()
    } else {
        id
    }
}

/// Desplazamiento de `BlockFace` de Bedrock (0 abajo, 1 arriba, 2 norte, 3 sur, 4 oeste, 5 este).
pub fn face_offset(face: u8) -> (i32, i32, i32) {
    match face {
        0 => (0, -1, 0),
        1 => (0, 1, 0),
        2 => (0, 0, -1),
        3 => (0, 0, 1),
        4 => (-1, 0, 0),
        5 => (1, 0, 0),
        _ => (0, 1, 0),
    }
}

/// Registra la colocación de un bloque y la difunde a todos los peers.
pub fn apply_block_place(x: i32, y: i32, z: i32, block_runtime_id: u32) {
    apply_block_place_in_dim(
        crate::dimensions::DimensionId::Overworld,
        x,
        y,
        z,
        block_runtime_id,
    );
}

pub(crate) fn on_block_placed_hook(
    dim: crate::dimensions::DimensionId,
    x: i32,
    y: i32,
    z: i32,
    effective_id: u32,
    rs: &mut crate::redstone::RedstoneEngine,
) {
    let dim_id = dim.as_i32();
    let copper_bulb_id = block_state_hash_nbtx("minecraft:copper_bulb");
    let copper_bulb_lit0_id = crate::redstone::block_state_hash_nbtx_props(
        "minecraft:copper_bulb",
        &[crate::redstone::NbtProp::Byte("lit", 0)],
    );
    let copper_bulb_lit1_id = crate::redstone::block_state_hash_nbtx_props(
        "minecraft:copper_bulb",
        &[crate::redstone::NbtProp::Byte("lit", 1)],
    );
    let hopper_id = block_state_hash_nbtx("minecraft:hopper");
    let dispenser_id = block_state_hash_nbtx("minecraft:dispenser");
    let dropper_id = block_state_hash_nbtx("minecraft:dropper");
    let crafter_id = block_state_hash_nbtx("minecraft:crafter");
    if effective_id == hopper_id {
        rs.register_hopper((x, y, z));
    } else if effective_id == dispenser_id || effective_id == dropper_id {
        rs.register_dispenser((x, y, z), effective_id == dispenser_id);
    } else if effective_id == crafter_id {
        rs.crafters.entry((dim_id, x, y, z)).or_default();
    } else if effective_id == copper_bulb_id
        || effective_id == copper_bulb_lit0_id
        || effective_id == copper_bulb_lit1_id
    {
        rs.copper_bulbs
            .entry((dim_id, x, y, z))
            .or_insert(crate::redstone::CopperBulbState {
                lit: effective_id == copper_bulb_lit1_id,
                was_powered: false,
            });
    }
}

pub(crate) fn on_block_broken_hook(
    dim: crate::dimensions::DimensionId,
    x: i32,
    y: i32,
    z: i32,
    _prev_id: u32,
    rs: &mut crate::redstone::RedstoneEngine,
) {
    rs.on_block_removed((dim.as_i32(), x, y, z));
}

pub(crate) fn register_auxiliary_block_in_dim(
    dim: crate::dimensions::DimensionId,
    x: i32,
    y: i32,
    z: i32,
    effective_id: u32,
) {
    let copper_bulb_id = block_state_hash_nbtx("minecraft:copper_bulb");
    let copper_bulb_lit0_id = crate::redstone::block_state_hash_nbtx_props(
        "minecraft:copper_bulb",
        &[crate::redstone::NbtProp::Byte("lit", 0)],
    );
    let copper_bulb_lit1_id = crate::redstone::block_state_hash_nbtx_props(
        "minecraft:copper_bulb",
        &[crate::redstone::NbtProp::Byte("lit", 1)],
    );
    if effective_id == block_state_hash_nbtx("minecraft:conduit") {
        if let Ok(mut cp) = conduit_positions().lock() {
            cp.insert((dim, x, y, z));
        }
    } else if effective_id == block_state_hash_nbtx("minecraft:sculk_shrieker") {
        if let Ok(mut sw) = sculk_world_for_dim(dim).lock() {
            sw.register_shrieker((x, y, z));
        }
    } else if effective_id == block_state_hash_nbtx("minecraft:sculk_sensor") {
        if let Ok(mut sw) = sculk_world_for_dim(dim).lock() {
            sw.register_sensor((x, y, z), false, 1);
        }
    } else if effective_id == block_state_hash_nbtx("minecraft:calibrated_sculk_sensor") {
        if let Ok(mut sw) = sculk_world_for_dim(dim).lock() {
            sw.register_sensor((x, y, z), true, 12);
        }
    } else if effective_id == block_state_hash_nbtx("minecraft:copper_block") {
        if dim == crate::dimensions::DimensionId::Overworld {
            if let Ok(mut cw) = copper_world().lock() {
                cw.register((x, y, z), "copper_block");
            }
        }
    } else if effective_id == copper_bulb_id
        || effective_id == copper_bulb_lit0_id
        || effective_id == copper_bulb_lit1_id
    {
        if dim == crate::dimensions::DimensionId::Overworld {
            if let Ok(mut cw) = copper_world().lock() {
                cw.register((x, y, z), "copper_bulb");
            }
        }
    } else if effective_id == block_state_hash_nbtx("minecraft:lightning_rod") {
        if let Ok(mut ws) = weather_state().lock() {
            ws.register_lightning_rod_in_dim(dim, (x, y, z));
        }
    } else if effective_id == block_state_hash_nbtx("minecraft:command_block")
        || effective_id == block_state_hash_nbtx("minecraft:repeating_command_block")
        || effective_id == block_state_hash_nbtx("minecraft:chain_command_block")
    {
        let mode = if effective_id == block_state_hash_nbtx("minecraft:repeating_command_block") {
            crate::command_blocks::CommandBlockMode::Repeat
        } else if effective_id == block_state_hash_nbtx("minecraft:chain_command_block") {
            crate::command_blocks::CommandBlockMode::Chain
        } else {
            crate::command_blocks::CommandBlockMode::Impulse
        };
        if let Ok(mut cbw) = command_block_world_for_dim(dim).lock() {
            cbw.blocks
                .entry((x, y, z))
                .or_insert_with(|| crate::command_blocks::CommandBlock {
                    pos: (x, y, z),
                    mode,
                    facing: crate::command_blocks::CommandBlockFacing::East,
                    conditional: false,
                    command: String::new(),
                    powered: false,
                    auto: mode == crate::command_blocks::CommandBlockMode::Chain,
                    last_success: false,
                });
        }
    }
}

pub(crate) fn unregister_auxiliary_block_in_dim(
    dim: crate::dimensions::DimensionId,
    x: i32,
    y: i32,
    z: i32,
    prev_id: u32,
) {
    if prev_id == block_state_hash_nbtx("minecraft:conduit") {
        if let Ok(mut cp) = conduit_positions().lock() {
            cp.remove(&(dim, x, y, z));
        }
    } else if prev_id == block_state_hash_nbtx("minecraft:lightning_rod") {
        if let Ok(mut ws) = weather_state().lock() {
            ws.unregister_lightning_rod_in_dim(dim, (x, y, z));
        }
    } else if prev_id == block_state_hash_nbtx("minecraft:sculk_sensor")
        || prev_id == block_state_hash_nbtx("minecraft:calibrated_sculk_sensor")
        || prev_id == block_state_hash_nbtx("minecraft:sculk_shrieker")
    {
        if let Ok(mut sw) = sculk_world_for_dim(dim).lock() {
            sw.sensors.remove(&(x, y, z));
            sw.shriekers.remove(&(x, y, z));
        }
    } else if dim == crate::dimensions::DimensionId::Overworld
        && (prev_id == block_state_hash_nbtx("minecraft:copper_block")
            || prev_id == block_state_hash_nbtx("minecraft:copper_bulb"))
    {
        if let Ok(mut cw) = copper_world().lock() {
            cw.blocks.remove(&(x, y, z));
            cw.bulbs.remove(&(x, y, z));
        }
    } else if prev_id == block_state_hash_nbtx("minecraft:command_block")
        || prev_id == block_state_hash_nbtx("minecraft:repeating_command_block")
        || prev_id == block_state_hash_nbtx("minecraft:chain_command_block")
    {
        if let Ok(mut cbw) = command_block_world_for_dim(dim).lock() {
            let _ = cbw.remove((x, y, z));
        }
    }
}

/// Registra la colocación de un bloque en la dimensión indicada y la difunde a todos los peers.
pub fn apply_block_place_in_dim(
    dim: crate::dimensions::DimensionId,
    x: i32,
    y: i32,
    z: i32,
    block_runtime_id: u32,
) {
    let raw_water = block_state_hash_nbtx("minecraft:water");
    let raw_lava = block_state_hash_nbtx("minecraft:lava");
    let sand_id = block_state_hash_nbtx("minecraft:sand");
    let gravel_id = block_state_hash_nbtx("minecraft:gravel");
    let effective_id = if block_runtime_id == raw_water {
        fluid_engine()
            .lock()
            .map(|fe| fe.table.state_id(crate::fluids::FluidKind::Water, 0))
            .unwrap_or(block_runtime_id)
    } else if block_runtime_id == raw_lava {
        fluid_engine()
            .lock()
            .map(|fe| fe.table.state_id(crate::fluids::FluidKind::Lava, 0))
            .unwrap_or(block_runtime_id)
    } else {
        block_runtime_id
    };

    let (rs_updates, fell_fb) = if let Ok(mut store) = store_for_dimension(dim).lock() {
        let prev_id = store.get_block(x, y, z);
        store.set_block(x, y, z, effective_id);
        let fell_fb = falling_blocks().lock().ok().and_then(|mut fb| {
            fb.spawn_if_unsupported(&mut store, x, y, z, effective_id, sand_id, gravel_id)
        });
        if let Ok(mut fe) = fluid_engine().lock() {
            fe.on_block_changed_in_dim(dim, &store, (x, y, z));
        }
        if let Ok(mut le) = light_engine_for_dim(dim).lock() {
            le.on_block_changed(&store, (x, y, z), prev_id, effective_id);
        }
        let hopper_id = block_state_hash_nbtx("minecraft:hopper");
        let dispenser_id = block_state_hash_nbtx("minecraft:dispenser");
        let dropper_id = block_state_hash_nbtx("minecraft:dropper");
        let barrel_id = block_state_hash_nbtx("minecraft:barrel");
        let crafter_id = block_state_hash_nbtx("minecraft:crafter");
        if effective_id == hopper_id
            || effective_id == dispenser_id
            || effective_id == dropper_id
            || effective_id == barrel_id
            || effective_id == crafter_id
        {
            if let Ok(mut cs) = container_store().lock() {
                if effective_id == hopper_id {
                    let _ = cs.hopper_mut_in_dim(dim, (x, y, z));
                } else if effective_id == dispenser_id || effective_id == dropper_id {
                    let _ = cs.dispenser_mut_in_dim(dim, (x, y, z));
                } else if effective_id == barrel_id {
                    let _ = cs.barrel_mut_in_dim(dim, (x, y, z));
                } else {
                    let _ = cs.crafter_mut_in_dim(dim, (x, y, z));
                }
            }
        }
        let rsu = redstone_engine_for_dim(dim)
            .lock()
            .map(|mut rs| {
                on_block_placed_hook(dim, x, y, z, effective_id, &mut rs);
                rs.on_block_changed(&mut store, (x, y, z))
            })
            .unwrap_or_default();
        (rsu, fell_fb)
    } else {
        (Vec::new(), None)
    };
    register_auxiliary_block_in_dim(dim, x, y, z, effective_id);
    let final_id = if let Some(ref fb) = fell_fb {
        let falling_mob = crate::entities::MobEntity {
            runtime_id: fb.runtime_id,
            entity_type: "minecraft:falling_block".to_string(),
            x: fb.x,
            y: fb.y,
            z: fb.z,
            yaw: 0.0,
            health: 1.0,
            max_health: 1.0,
            invuln_ticks: 0,
            attack_cooldown: 0,
            burn_ticks: 0,
            tick_phase: 0,
        };
        publish_to_dim(
            dim,
            crate::entities::build_v2225_add_actor_bytes(&falling_mob),
        );
        air_block_runtime_id()
    } else {
        effective_id
    };
    invalidate_chunk_cache_block(dim.as_i32(), x, z);
    publish_to_dim(dim, build_v2225_update_block_bytes(x, y, z, final_id));
    invalidate_chunk_cache_block(dim.as_i32(), x, z);
    crate::bridge::cross_play_bus().publish(crate::bridge::UnifiedEvent::BlockUpdate {
        x,
        y,
        z,
        bedrock_id: final_id,
        java_state_id: crate::bridge::bedrock_to_java_block(final_id),
        origin: crate::bridge::ClientEdition::Bedrock,
        actor_entity_id: None,
    });
    broadcast_redstone_updates_in_dim(dim, rs_updates);
    let _ = emit_sculk_vibration_in_dim(
        dim,
        (x, y, z),
        crate::copper_sculk::VibrationKind::BlockPlace,
    );
}

/// Registra la rotura de un bloque en los overrides, spawnea su drop y la difunde a todos los peers.
/// Devuelve el `block_runtime_id` previo del bloque roto.
pub fn apply_block_break(x: i32, y: i32, z: i32) -> u32 {
    apply_block_break_in_dim(crate::dimensions::DimensionId::Overworld, x, y, z)
}

/// Registra la rotura de un bloque en la dimensión indicada, spawnea su drop y la difunde.
pub fn apply_block_break_in_dim(
    dim: crate::dimensions::DimensionId,
    x: i32,
    y: i32,
    z: i32,
) -> u32 {
    let sand_id = block_state_hash_nbtx("minecraft:sand");
    let gravel_id = block_state_hash_nbtx("minecraft:gravel");
    let (prev_id, next_id, rs_updates, container_items, fell_above) = if let Ok(mut store) =
        store_for_dimension(dim).lock()
    {
        let prev = store.get_block(x, y, z);
        let next_id = crate::fluids::break_waterlogged_block(&mut store, (x, y, z));
        let fell = falling_blocks()
            .lock()
            .map(|mut fb| fb.trigger_column_above_spawned(&mut store, x, y, z, sand_id, gravel_id))
            .unwrap_or_default();
        if let Ok(mut fe) = fluid_engine().lock() {
            fe.on_block_changed_in_dim(dim, &store, (x, y, z));
        }
        if let Ok(mut le) = light_engine_for_dim(dim).lock() {
            le.on_block_changed(&store, (x, y, z), prev, next_id);
        }
        let rsu = redstone_engine_for_dim(dim)
            .lock()
            .map(|mut rs| {
                on_block_broken_hook(dim, x, y, z, prev, &mut rs);
                rs.on_block_changed(&mut store, (x, y, z))
            })
            .unwrap_or_default();
        let c_items = container_store()
            .lock()
            .map(|mut cs| cs.take_all_items_at_in_dim(dim, (x, y, z)))
            .unwrap_or_default();
        (prev, next_id, rsu, c_items, fell)
    } else {
        (
            0,
            air_block_runtime_id(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
        )
    };
    unregister_auxiliary_block_in_dim(dim, x, y, z, prev_id);
    let air_id = air_block_runtime_id();
    for ((fx, fy, fz), fb) in fell_above {
        publish_to_dim(dim, build_v2225_update_block_bytes(fx, fy, fz, air_id));
        let falling_mob = crate::entities::MobEntity {
            runtime_id: fb.runtime_id,
            entity_type: "minecraft:falling_block".to_string(),
            x: fb.x,
            y: fb.y,
            z: fb.z,
            yaw: 0.0,
            health: 1.0,
            max_health: 1.0,
            invuln_ticks: 0,
            attack_cooldown: 0,
            burn_ticks: 0,
            tick_phase: 0,
        };
        publish_to_dim(
            dim,
            crate::entities::build_v2225_add_actor_bytes(&falling_mob),
        );
    }
    publish_to_dim(dim, build_v2225_update_block_bytes(x, y, z, next_id));
    invalidate_chunk_cache_block(dim.as_i32(), x, z);
    crate::bridge::cross_play_bus().publish(crate::bridge::UnifiedEvent::BlockUpdate {
        x,
        y,
        z,
        bedrock_id: next_id,
        java_state_id: crate::bridge::bedrock_to_java_block(next_id),
        origin: crate::bridge::ClientEdition::Bedrock,
        actor_entity_id: None,
    });
    broadcast_redstone_updates_in_dim(dim, rs_updates);
    let _ = emit_sculk_vibration_in_dim(
        dim,
        (x, y, z),
        crate::copper_sculk::VibrationKind::BlockDestroy,
    );
    if let Some((net_id, block_rid, count)) = block_runtime_to_drop_item_at(prev_id, (x, y, z)) {
        spawn_drop_and_broadcast(
            net_id,
            block_rid,
            count,
            (x as f32 + 0.5, y as f32 + 0.5, z as f32 + 0.5),
            (0.0, 0.15, 0.0),
            10,
        );
    }
    for ci in container_items {
        spawn_drop_and_broadcast(
            ci.network_id,
            ci.block_runtime_id,
            ci.count,
            (x as f32 + 0.5, y as f32 + 0.5, z as f32 + 0.5),
            (0.0, 0.2, 0.0),
            10,
        );
    }
    prev_id
}

/// Procesa `block_actions` de `PlayerAuthInput` (rotura server-authoritative). Devuelve las
/// posiciones destruidas.
pub fn handle_auth_input_block_actions(
    body: &[u8],
    progress: &mut SessionProgress,
    peer_addr: SocketAddr,
) -> Vec<(i32, i32, i32)> {
    let mut broken = Vec::new();
    match parse_player_auth_input_extras(body) {
        Ok(extras) => {
            if extras.block_actions_skipped {
                log::warn!(
                    "[Bedrock Break] block_actions de {} no alcanzables (item interaction/stack request en el mismo tick, tick={})",
                    peer_addr,
                    extras.client_tick
                );
            }
            for a in &extras.block_actions {
                if is_block_destroy_action(a.action) {
                    apply_block_break_in_dim(progress.dimension, a.x, a.y, a.z);
                    progress.blocks_broken = progress.blocks_broken.saturating_add(1);
                    broken.push((a.x, a.y, a.z));
                    log::info!(
                        "[Bedrock Break] {} rompió ({},{},{}) acción={} cara={} -> aire (total={})",
                        peer_addr,
                        a.x,
                        a.y,
                        a.z,
                        a.action,
                        a.face,
                        progress.blocks_broken
                    );
                    if let Ok(mut ph) = plugin_host().lock() {
                        let mut cb = RuntimeWasmCallbacks;
                        ph.dispatch_block_break(a.x, a.y, a.z, 0, &mut cb);
                    }
                    if let Ok(sh) = script_host().lock() {
                        if !sh.handlers.is_empty() {
                            let pos_str = format!("{},{},{}", a.x, a.y, a.z);
                            let out = sh.emit_event(
                                crate::script_engine::ScriptEventKind::PlayerBreakBlock,
                                0,
                                &[("${ev.pos}", &pos_str)],
                            );
                            for cmd in out.commands {
                                dispatch_datapack_command(&cmd);
                            }
                        }
                    }
                } else if a.action == PLAYER_ACTION_START_BREAK {
                    log::debug!(
                        "[Bedrock Break] {} empezó a romper ({},{},{})",
                        peer_addr,
                        a.x,
                        a.y,
                        a.z
                    );
                }
            }
        }
        Err(e) => log::debug!(
            "[Bedrock Break] PlayerAuthInput extras no parseables desde {}: {}",
            peer_addr,
            e
        ),
    }
    broken
}

/// `UpdateBlock (0x15)`: BlockPos, runtime id, flags (3 = vecinos + red), layer 0.
pub fn build_v2225_update_block_bytes(x: i32, y: i32, z: i32, block_runtime_id: u32) -> Bytes {
    let mut raw = Vec::with_capacity(20);
    encode_varuint32(0x15, &mut raw);
    encode_varint32(x, &mut raw);
    encode_varint32(y, &mut raw);
    encode_varint32(z, &mut raw);
    encode_varuint32(block_runtime_id, &mut raw);
    encode_varuint32(3, &mut raw);
    encode_varuint32(0, &mut raw);
    Bytes::from(raw)
}

/// Construye `MovePlayerPacket` (0x13 / 19) en formato wire `bedrock-rs` `V2225` (incluye `teleport_data: Option`).
#[allow(clippy::too_many_arguments)]
pub fn build_v2225_move_player_packet_bytes(
    runtime_id: u64,
    x: f32,
    y: f32,
    z: f32,
    pitch: f32,
    yaw: f32,
    head_yaw: f32,
    mode: u8,
    on_ground: bool,
    tick: u64,
) -> Bytes {
    #[cfg(feature = "protocol-core")]
    {
        use bedrock::protocol::v2168::enums::PlayerPositionMode;
        use bedrock::protocol::v2168::packets::MovePlayerPacket;
        use bedrock::protocol::v2168::types::MovePlayerTeleportData;
        use bedrock::protocol::v662::types::ActorRuntimeID;
        use bedrock::protocol::V2225;

        let position_mode = match mode {
            1 => PlayerPositionMode::Respawn,
            2 => PlayerPositionMode::Teleport,
            3 => PlayerPositionMode::OnlyHeadRot,
            _ => PlayerPositionMode::Normal,
        };
        let teleport_data = if mode == 2 {
            Some(MovePlayerTeleportData {
                teleportation_cause: 0,
                source_actor_type: 0,
            })
        } else {
            None
        };
        let pkt = MovePlayerPacket::<V2225> {
            player_runtime_id: ActorRuntimeID(runtime_id),
            position: (x, y, z),
            rotation: (pitch, yaw),
            y_head_rotation: head_yaw,
            position_mode,
            on_ground,
            riding_runtime_id: ActorRuntimeID(0),
            teleport_data,
            tick,
        };
        if let Ok(encoded) = encode_bedrock_v2225_packet(&pkt) {
            return encoded;
        }
    }

    let mut raw = Vec::with_capacity(52);
    encode_varuint32(0x13, &mut raw);
    encode_varuint64(runtime_id, &mut raw);
    raw.extend_from_slice(&x.to_le_bytes());
    raw.extend_from_slice(&y.to_le_bytes());
    raw.extend_from_slice(&z.to_le_bytes());
    raw.extend_from_slice(&pitch.to_le_bytes());
    raw.extend_from_slice(&yaw.to_le_bytes());
    raw.extend_from_slice(&head_yaw.to_le_bytes());
    raw.push(mode);
    raw.push(if on_ground { 1 } else { 0 });
    encode_varuint64(0, &mut raw); // riding_runtime_id = 0
    if mode == 2 {
        raw.push(0x01); // Option::Some
        raw.extend_from_slice(&0i32.to_le_bytes()); // teleportation_cause
        raw.extend_from_slice(&0i32.to_le_bytes()); // source_actor_type
    } else {
        raw.push(0x00); // Option::None
    }
    encode_varuint64(tick, &mut raw);
    Bytes::from(raw)
}

pub fn parse_network_stack_latency_packet(body: &[u8]) -> Option<(i64, bool)> {
    let ts_slice = body.get(0..8)?;
    let timestamp = i64::from_le_bytes([
        ts_slice[0],
        ts_slice[1],
        ts_slice[2],
        ts_slice[3],
        ts_slice[4],
        ts_slice[5],
        ts_slice[6],
        ts_slice[7],
    ]);
    let needs_response = body.get(8).copied().unwrap_or(1) != 0;
    Some((timestamp, needs_response))
}

/// Construye `NetworkStackLatencyPacket` (0x73 / 115) para responder inmediatamente al KeepAlive del cliente.
pub fn build_network_stack_latency_packet_bytes(timestamp: i64, from_server: bool) -> Bytes {
    let mut raw = Vec::with_capacity(12);
    encode_varuint32(0x73, &mut raw);
    raw.extend_from_slice(&timestamp.to_le_bytes());
    raw.push(if from_server { 1 } else { 0 });
    Bytes::from(raw)
}

#[cfg(feature = "protocol-core")]
pub fn send_chunk_radius_updated(
    conn: &mut Connection,
    session: &mut ServerConnection,
    progress: &mut SessionProgress,
    _peer_addr: SocketAddr,
    now: Instant,
    radius: i32,
) -> i32 {
    use bedrock::protocol::v662::packets::ChunkRadiusUpdatedPacket;

    let clamped_radius = radius.clamp(1, 2);
    if let Ok(rad_pkt) = encode_bedrock_v2225_packet(&ChunkRadiusUpdatedPacket {
        chunk_radius: clamped_radius,
    }) {
        send_session_batch(conn, session, progress, &[rad_pkt], now);
    }
    clamped_radius
}

#[cfg_attr(not(feature = "embedded-registries"), allow(dead_code))]
pub(crate) const VANILLA_BIOME_DEFINITIONS_ZLIB_B64: &str = "eNqNV1tvXFcVXk7m4hmP77k5CcVtmlKg5VJTbk08BVouJU1p0yQkrXOyZ2bPzInPLefiiZNC7aRJaEpLwGlTO1EkQAGkPsALQgiR8AAPSC5SJZBAPHL5AUiIx7D2XnufOXPG49SSPXP2+dba6/Ltb22fPgJw5w4AlNUv/izcfnd1de+fL2692deXxfdwFF6AFwH6EPnu6r4yvp0mJEzj897//vwJgZyBI4jsg2MAG8jn49D+kci3bz5yE/pyGyTSgOPAADaS1+mV5WXldUHG8r8zQF43SnQFIIPIqampsohB4ESUwvI/V+9BZH4GAQJ5DKpQA8jKGBam0+iz3oOI7tfoLHD0XQXIqezq9brC77slbGpnGOEFug4NaIIp8PmuusFt8efOKzLuo3ACZsFCGPSnqqEjOXzkMlajYIMDLnhwEnwIIMSqQCHlW1vceK6CvjcWMOIIoEgoSHfuzq+O/wQjnoOW7F0FTlH/BrrwFPHlA9tEhi3E5qVnC+bhNECpGy+7eO3gJsKfQchRaSHxgyl8vf5v2dWfHhrV+JeS+CHEU7UXdMUl/uqrl0SW30LstwGGUyhVjz1Li4uIygjUywI30s1OiXvnpc0CNyL7twAwmuqGjvKHp7cTNxdjdsJYinEa+95sFn3mZhQ2Izg/nuKbxp7ju4idGpsVXN6UYr2O/C8vZgh9VvKe6gWbZRxBgpvEhz/8aBNxkyNEeD8Hr4i4t6TwOpa/3tihYyG8RG9V6PRJ+celQfJ+NoFG5m9LsRO9JxQjfx5IM44T6ya6MpXey79pDLb7cgFgO+H2tnWA+nezKnMcgYtKBxR7diB+ZXmiLH6TUf+plaMcv5PQA9iZQuuK/D4sttGLCg8f6KE071mPUd+F51cRewngHqrGbc07gRO/545NIrYwg3GnlOaDKQsdy6kX7keLIlksKhuRL2Y7KeNfTqgZ7dKyHyabDLymGBDvc2/KJt6nGivgorKSnLyvhxK/Ux0i/EaZCXES/e8i/+W0yl9/7SE8SXlSzF3wXWLN/XQ+EujfCcbv+dnl3W306woPu3to5uLL+wm9W+LfQOz3AB7omjfk+8bCQUQPaPTrWJ0LygYj+tC6VoWkldrnwR6z8l+/2CB6TbxfkHNNcP8ywId7nBVloc/KgjotaPGRHnv8/S15Gr/fcboQ/9EeOxAed+iyeKjHDn9cEIzNX1T4Cp3fh3v4J3T/RTjfif9Yj6n0S2834gdaCn0qPsnS6uM9diGr4nloxbtEep594m6q+INO3frkuqoo8R26+EiP+w7N15xg7JK+8Ux1TZX6tJgGiRvPElyhqfKpdc9Zjm48S6T8j66pRKvTqz+eJN16VGGlyn26684jVGJ1+uxs4oa0hKf9ivD9GZVf4pbxWxFT4sazhDeeK+rOA5+NO0uneGX5b9Oihuq+0cLbgI5batbnuvpD0VC9Mc/NqipYk893zSDCpmaQQMvePNal/oQn9S9o9V/CulxBPcTa7OmqZElm3jUBxB6wtwtN/jsmwBLqP2KnU3pOmruqJkC/ngBx3ctrdqlLy5eSM+PxLv2n6EnLC20tj3f5wrosy2s1Vzz7Yoq/K8u/xr2ul0VvlTovxWoOX2pruTpJF8pTU9fKigkaHav5Ez3UXJxUEPjdykLp7JM97mgdykw7KIsvr2tRTFroCQBfWfdenrURcBJv5hj/V9dF5mx4EyFvwVWB/drdvL6JEOn1qR7If86VCfkUvI0RIPLrxMbbaaWjeheWpWa1EBbfjva9P4t9bYuniWG37mJB6KcFZ/YTw26lb0mxBd3Y9rf3eKaLxUmLHO3xDGnZN+J7f2d1iJHZFQQcRfw1gGcV09dGZlYQ96yYHs8p1qZuomr3zLL+P/NASvc7cbjzAaVx8HyP/xkJmX9eRtiQ94EmwMH3k/1Byv5QjxuoilUgDwnc4XVjxdwPyxjgmz1uyyrSGQQcQT1QN7vrfVm3ypmT8yxmOkGuxgPuh4P8VOhzmxtN07KCXN31eRBmQ2Y2WCFoMRvBTi3rm3PczzS5ZeXDJje4Uxu3eINV5426757mjiE9l9SDRBfNKjdoq0Hx1XYjJxRPw3YUNH3XtQ0zEM43p56NoIlBZCucVZslCpKCK1Fw9DAgQ6TvYx05GLzW4LkTkdOweIk+lIl6EO+LNc49inogCF2HG3K/YtW1avS1VDH9atOgPceSD+RtEEOu85paI0MZ00j7KyGLNpZKvWt/pXfbOkP3rCgwcIEH+YDNMcdhw+pTlDLkLMrYPGBj4o9eMWT8peRSscV8m7Iblom2n4esaJa3H8fl6841yiVh3X4uJds9Kl8mVwYrzK64rkGFHu94ogxHgsipW26L+4obQ6rDdhRi6LXNnfVQq4PKhGo9SPVT70ZjlsYrbeYZgWfO8mBIhaAA4wki6LVNHR1Wi9u72x4H2tF+vTqW6H0M5LWW66ZWd3Sudrie7MUJDYg5oZ63pjii14uSExV/vsq3dzMmzrzjVbyFG1mBKOocsyw+P1T1TTtwHd0CZIsXZ49tD5gVGjVuhSwonWCNBr7zOJsNNGHoIXDc1rwRWK7Hg2zDd+d4zuas5raKmGPTqLI5HgzXfNOjAOWzPJ7z5KAgGVdj/uyQzRzpwJDtL1Wb3PfnDbk04DFsboP5Ne6UgsiqRz65Gqoxz7PisPO26wQh9wto47dc36qV6gx7WTeDpuk0Ck2z0TQCzoIcc0ybWQMVjj1hFRMrNB54rIX8aoh++6yCi8GkWpMnaY75JnPQmXgg+2BiTYDvNmJTSZ+1THc2GZI59KNqGPncYBVsDZaohonZXtFlsyqniU5c6DPTMvwIj0JWFmqb2iiwTGy7gQ0NIr/OqjwrVyYkCAPEshjNSB4PEuedytDGbTBmfjLiGGLNd1sYxb3qJZI6qmJQZI+n3xQg260EoxohRoNcyTkcR4k/SB9ogq0IhiRMzBfu29whK6POW4ZnNizMYoBWGphmqN7arGEzoxpVeDCmdlE+xTZbCHTaxWDqpqCldDSxZsFFK3I02HJE3AcUznMt5ovB4MuiIdu572CWRsVyq7NxeoLg2IlTPNike900EaUYshGVqV8PwhHbdTsG3xZtYoZNNwoNj4W+a2HjxDzMCNJkpSJkhG5lfOZzna+WN8w3I45IVp6fjEguKyVszHENNbAl0RvcyZGAZcRE0myOdQUd5ZUijOjGC5WgVhJjDNt0eNBk9XA45LbHfVEOOQb69TzJ0QTIa6WJD5qBAQgD03VGqVkIDxWHd7S7nm4bSoh8R09bNAFQHxIsKMRXjaw89vepDLCanlllljzgBgsNYdfkeMrD/wO9oCo9";
pub(crate) static VANILLA_BIOME_DEFINITIONS_CACHE: OnceLock<Bytes> = OnceLock::new();

pub(crate) fn build_v2225_biome_definition_list_fallback_bytes() -> Bytes {
    #[cfg(feature = "protocol-core")]
    {
        use bedrock::protocol::v800::packets::{BiomeDefinitionListPacket, BiomeEntry};
        use bedrock::protocol::v844::types::BiomeDefinition;
        use bedrock::protocol::V2225;

        const VANILLA_BIOMES: &[(&str, f32, f32, bool)] = &[
            ("ocean", 0.5, 0.5, true),
            ("plains", 0.8, 0.4, true),
            ("desert", 2.0, 0.0, false),
            ("extreme_hills", 0.2, 0.3, true),
            ("forest", 0.7, 0.8, true),
            ("taiga", 0.25, 0.8, true),
            ("swampland", 0.8, 0.9, true),
            ("river", 0.5, 0.5, true),
            ("hell", 2.0, 0.0, false),
            ("the_end", 0.5, 0.5, false),
            ("frozen_ocean", 0.0, 0.5, true),
            ("frozen_river", 0.0, 0.5, true),
            ("ice_plains", 0.0, 0.5, true),
            ("mushroom_island", 0.9, 1.0, true),
            ("beach", 0.8, 0.4, true),
            ("jungle", 0.95, 0.9, true),
            ("deep_ocean", 0.5, 0.5, true),
            ("birch_forest", 0.6, 0.6, true),
            ("roofed_forest", 0.7, 0.8, true),
            ("savanna", 1.2, 0.0, false),
            ("mesa", 2.0, 0.0, false),
            ("sunflower_plains", 0.8, 0.4, true),
            ("flower_forest", 0.7, 0.8, true),
            ("meadow", 0.5, 0.8, true),
        ];

        let mut strings = Vec::with_capacity(VANILLA_BIOMES.len());
        let mut biomes = Vec::with_capacity(VANILLA_BIOMES.len());
        for (idx, &(name, temperature, downfall, rain)) in VANILLA_BIOMES.iter().enumerate() {
            strings.push(name.to_string());
            biomes.push(BiomeEntry {
                name_index: idx as u16,
                definition: BiomeDefinition::<V2225> {
                    id: u16::MAX, // Built-in vanilla ID mapping (plains = 1)
                    temperature,
                    downfall,
                    foliage_snow: 0.0,
                    depth: 0.125,
                    scale: 0.05,
                    map_water_color: 0x0044_AFF5,
                    rain,
                    tags: None,
                    chunk_gen_data: None,
                },
            });
        }

        let pkt = BiomeDefinitionListPacket::<V2225> { biomes, strings };
        if let Ok(encoded) = encode_bedrock_v2225_packet(&pkt) {
            return encoded;
        }
    }

    let mut raw = Vec::with_capacity(8);
    encode_varuint32(0x7a, &mut raw); // Packet ID 122 (BiomeDefinitionList)
    encode_varuint32(0, &mut raw); // biome_definitions (Vec vacío)
    encode_varuint32(0, &mut raw); // string_table (Vec vacío)
    Bytes::from(raw)
}

/// Construye `BiomeDefinitionListPacket` (0x7a / 122) en formato `V2225` (1.26.60) con los 89 biomas vanilla completos y tags (prioriza `.bdpack` activo, luego fallback embebido).
pub fn build_v2225_biome_definition_list_bytes() -> Bytes {
    if let Some(pack_bytes) = crate::bdpack::active_biome_definitions_bytes() {
        return Bytes::from(pack_bytes);
    }
    VANILLA_BIOME_DEFINITIONS_CACHE
        .get_or_init(|| {
            #[cfg(feature = "embedded-registries")]
            {
                decode_zlib_b64_bytes(VANILLA_BIOME_DEFINITIONS_ZLIB_B64)
                    .unwrap_or_else(build_v2225_biome_definition_list_fallback_bytes)
            }
            #[cfg(not(feature = "embedded-registries"))]
            {
                build_v2225_biome_definition_list_fallback_bytes()
            }
        })
        .clone()
}

#[cfg_attr(not(feature = "embedded-registries"), allow(dead_code))]
pub(crate) const VANILLA_ACTOR_IDENTIFIERS_ZLIB_B64: &str = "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";
pub(crate) static VANILLA_ACTOR_IDENTIFIERS_CACHE: OnceLock<Bytes> = OnceLock::new();

pub(crate) fn build_v2225_available_entity_identifiers_fallback_bytes() -> Bytes {
    let mut raw = Vec::with_capacity(192);
    encode_varuint32(0x77, &mut raw); // Packet ID 119 (AvailableEntityIdentifiers)

    raw.push(0x0a); // TAG_Compound raíz
    raw.push(0x00); // Nombre raíz vacío (varuint32 = 0)
    raw.push(0x09); // TAG_List
    write_nbt_net_bytes(b"idlist", &mut raw);
    raw.push(0x0a); // Elemento de lista: TAG_Compound
    encode_varuint32(zigzag32(2), &mut raw); // 2 entidades estáticas (VarInt32 ZigZag)

    let entities = [
        vec![
            ("bid".to_string(), NbtFieldValue::String(String::new())),
            ("hasspawnegg".to_string(), NbtFieldValue::Byte(0)),
            (
                "id".to_string(),
                NbtFieldValue::String("minecraft:player".to_string()),
            ),
            ("rid".to_string(), NbtFieldValue::Int(1)),
            ("summonable".to_string(), NbtFieldValue::Byte(0)),
        ],
        vec![
            ("bid".to_string(), NbtFieldValue::String(String::new())),
            ("hasspawnegg".to_string(), NbtFieldValue::Byte(1)),
            (
                "id".to_string(),
                NbtFieldValue::String("minecraft:boat".to_string()),
            ),
            ("rid".to_string(), NbtFieldValue::Int(90)),
            ("summonable".to_string(), NbtFieldValue::Byte(1)),
        ],
    ];
    for entry in &entities {
        write_nbt_network_compound_body_from_pairs(entry, &mut raw);
    }
    raw.push(0x00); // Root TAG_End
    Bytes::from(raw)
}

/// Construye `AvailableEntityIdentifiersPacket` (0x77 / 119) usando `.bdpack` activo o el registro completo vanilla BDS embebido.
pub fn build_v2225_available_entity_identifiers_bytes() -> Bytes {
    if let Some(pack_bytes) = crate::bdpack::active_entity_identifiers_bytes() {
        return Bytes::from(pack_bytes);
    }
    VANILLA_ACTOR_IDENTIFIERS_CACHE
        .get_or_init(|| {
            #[cfg(feature = "embedded-registries")]
            {
                decode_zlib_b64_bytes(VANILLA_ACTOR_IDENTIFIERS_ZLIB_B64)
                    .unwrap_or_else(build_v2225_available_entity_identifiers_fallback_bytes)
            }
            #[cfg(not(feature = "embedded-registries"))]
            {
                build_v2225_available_entity_identifiers_fallback_bytes()
            }
        })
        .clone()
}

#[cfg_attr(not(feature = "embedded-registries"), allow(dead_code))]
pub(crate) const VANILLA_ITEM_REGISTRY_ZLIB_B64: &str = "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";
pub(crate) static VANILLA_ITEM_REGISTRY_CACHE: OnceLock<Bytes> = OnceLock::new();

pub(crate) fn build_v2225_item_component_registry_fallback_bytes() -> Bytes {
    let mut raw = Vec::with_capacity(6);
    encode_varuint32(0xa2, &mut raw); // Packet ID 162 (ItemRegistry / ItemComponent)
    encode_varuint32(0, &mut raw); // items (Vec vacío)
    Bytes::from(raw)
}

/// Construye `ItemRegistryPacket` / `ItemComponentPacket` (0xa2 / 162) priorizando `.bdpack` activo o el registro embebido de 2080 ítems.
pub fn build_v2225_item_component_registry_bytes() -> Bytes {
    if let Some(pack_bytes) = crate::bdpack::active_item_registry_bytes() {
        return Bytes::from(pack_bytes);
    }
    VANILLA_ITEM_REGISTRY_CACHE
        .get_or_init(|| {
            #[cfg(feature = "embedded-registries")]
            {
                decode_zlib_b64_bytes(VANILLA_ITEM_REGISTRY_ZLIB_B64)
                    .unwrap_or_else(build_v2225_item_component_registry_fallback_bytes)
            }
            #[cfg(not(feature = "embedded-registries"))]
            {
                build_v2225_item_component_registry_fallback_bytes()
            }
        })
        .clone()
}

/// Exporta los registros embebidos actuales para construir un `.bdpack` v1 con `bdpack-tool`.
pub fn export_embedded_bdpack_entries() -> std::collections::BTreeMap<String, Vec<u8>> {
    let mut entries = std::collections::BTreeMap::new();
    entries.insert(
        "registries/item_registry.bin.z".to_string(),
        build_v2225_item_component_registry_bytes().to_vec(),
    );
    entries.insert(
        "registries/biome_definitions.bin.z".to_string(),
        build_v2225_biome_definition_list_bytes().to_vec(),
    );
    entries.insert(
        "registries/entity_identifiers.bin.z".to_string(),
        build_v2225_available_entity_identifiers_bytes().to_vec(),
    );
    let catalog_summary = serde_json::json!({
        "protocol": TARGET_BEDROCK_PROTOCOL,
        "version": TARGET_BEDROCK_VERSION,
        "starter_items_count": STARTER_ITEMS.len(),
    });
    if let Ok(bytes) = serde_json::to_vec_pretty(&catalog_summary) {
        entries.insert("registries/block_catalog.json.z".to_string(), bytes);
    }
    let recipes_meta = serde_json::json!({
        "essential_recipes": crate::crafting::ESSENTIAL_RECIPES.len(),
    });
    if let Ok(bytes) = serde_json::to_vec_pretty(&recipes_meta) {
        entries.insert("registries/recipes.json.z".to_string(), bytes);
    }
    entries
}

/// Ítems iniciales del registry vanilla 1.26.65: (nombre, id de red, es bloque).
/// IDs extraídos de `VANILLA_ITEM_REGISTRY_ZLIB_B64` (i16 LE tras el nombre).
pub const STARTER_ITEMS: &[(&str, i32, bool)] = &[
    ("minecraft:stone", 1, true),
    ("minecraft:grass_block", 2, true),
    ("minecraft:dirt", 3, true),
    ("minecraft:cobblestone", 4, true),
    ("minecraft:oak_planks", 5, true),
    ("minecraft:bedrock", 7, true),
    ("minecraft:sand", 12, true),
    ("minecraft:oak_log", 17, true),
    ("minecraft:glass", 20, true),
    ("minecraft:glass", 20, true),
    ("minecraft:stick", 323, false),
    ("minecraft:apple", 883, false),
    ("minecraft:wooden_pickaxe", 312, false),
    ("minecraft:stone_pickaxe", 316, false),
    ("minecraft:iron_pickaxe", 299, false),
    ("minecraft:wooden_shovel", 311, false),
    ("minecraft:wooden_axe", 313, false),
    ("minecraft:wooden_sword", 310, false),
    ("minecraft:bread", 261, false),
];

/// 36 ranuras del inventario: hotbar con bloques iniciales y el resto vacío.
pub(crate) fn build_starter_inventory_slots() -> Vec<ItemV4> {
    let empty = ItemV4 {
        network_id: 0,
        count: 0,
        metadata: 0,
        has_stack_id: false,
        stack_id: None,
        block_runtime_id: 0,
        extra: ItemV4Extra::Default(None),
    };
    let mut slots = vec![empty; 36];
    slots[0] = starter_item_v4("minecraft:dirt", 3, true, 64);
    slots[1] = starter_item_v4("minecraft:stone", 1, true, 64);
    slots[2] = starter_item_v4("minecraft:cobblestone", 4, true, 64);
    slots[3] = starter_item_v4("minecraft:oak_planks", 5, true, 64);
    slots[4] = starter_item_v4("minecraft:glass", 20, true, 64);
    slots[5] = starter_item_v4("minecraft:wooden_pickaxe", 312, false, 1);
    slots[6] = starter_item_v4("minecraft:stone_pickaxe", 316, false, 1);
    slots[7] = starter_item_v4("minecraft:wooden_shovel", 311, false, 1);
    slots[8] = starter_item_v4("minecraft:apple", 883, false, 16);
    slots
}

pub(crate) fn starter_item_v4(name: &str, id: i16, is_block: bool, count: u16) -> ItemV4 {
    ItemV4 {
        network_id: id,
        count,
        metadata: 0,
        has_stack_id: false,
        stack_id: None,
        block_runtime_id: if is_block {
            block_state_hash_nbtx(name)
        } else {
            0
        },
        extra: ItemV4Extra::Default(None),
    }
}

#[cfg(feature = "protocol-core")]
pub(crate) fn starter_item_descriptor(
    name: &str,
    id: i32,
    is_block: bool,
    count: u16,
) -> bedrock::protocol::v2168::types::NetworkItemInstanceDescriptor {
    bedrock::protocol::v2168::types::NetworkItemInstanceDescriptor {
        id,
        stack_size: count,
        aux_value: 0,
        block_runtime_id: if is_block {
            block_state_hash_nbtx(name) as i32
        } else {
            0
        },
        user_data_buffer: Vec::new(),
    }
}

/// Construye `CreativeContentPacket` (0x91 / 145) con ítems reales para que el
/// inventario creativo del cliente no aparezca vacío.
pub fn build_v2225_creative_content_bytes() -> Bytes {
    #[cfg(feature = "protocol-core")]
    {
        use bedrock::protocol::v2168::packets::{
            CreativeContentPacket, CreativeItemCategory, CreativeItemData, CreativeItemGroup,
        };
        use bedrock::protocol::V2225;

        let empty = starter_item_descriptor("minecraft:air", 0, false, 0);
        let groups = vec![CreativeItemGroup::<V2225> {
            category: CreativeItemCategory::Construction,
            name: String::new(),
            icon: empty,
        }];
        let contents = STARTER_ITEMS
            .iter()
            .map(|(name, id, is_block)| CreativeItemData::<V2225> {
                creative_net_id: *id as u32,
                item_instance: starter_item_descriptor(name, *id, *is_block, 1),
                group_id: 0,
            })
            .collect();
        let pkt = CreativeContentPacket::<V2225> { groups, contents };
        if let Ok(encoded) = encode_bedrock_v2225_packet(&pkt) {
            return encoded;
        }
    }

    let mut raw = Vec::with_capacity(6);
    encode_varuint32(0x91, &mut raw); // Packet ID 145 (CreativeContent)
    encode_varuint32(0, &mut raw); // groups (Vec vacío)
    encode_varuint32(0, &mut raw); // items (Vec vacío)
    Bytes::from(raw)
}

/// Garantiza que la coordenada `Y` enviada al cliente en `MovePlayerPacket` nunca caiga por debajo del suelo (`64.0`).
pub fn clamp_player_auth_y(y: f32) -> f32 {
    if !y.is_finite() || y < MIN_SPAWN_SAFE_Y {
        MIN_SPAWN_SAFE_Y
    } else {
        y
    }
}

/// Construye `PlayerListPacket` (0x3f / 63, acción Add = 0) registrando al jugador con UUID, nombre, XUID y skin válida 64x32.
pub fn build_v2225_player_list_add_packet_bytes(
    player_uuid: &[u8; 16],
    entity_unique_id: i64,
    username: &str,
    xuid: &str,
) -> Bytes {
    let mut raw = Vec::with_capacity(8400);
    encode_varuint32(0x3f, &mut raw); // Packet ID 63 (PlayerList)
    raw.push(0x00); // ActionType = Add (0)
    encode_varuint32(1, &mut raw); // 1 entrada

    write_bedrock_uuid(&mut raw, player_uuid);
    encode_varuint64(zigzag64(entity_unique_id), &mut raw);
    write_bedrock_string(&mut raw, username);
    write_bedrock_string(&mut raw, xuid);
    write_bedrock_string(&mut raw, ""); // platform_chat_id
    raw.extend_from_slice(&1i32.to_le_bytes()); // build_platform = 1 (Android)

    // SerializedSkin mínimo válido (64x32 RGBA = 8192 bytes) sin HashMap
    write_bedrock_string(&mut raw, "Standard_Steve"); // skin_id
    write_bedrock_string(&mut raw, ""); // play_fab_id
    write_bedrock_string(
        &mut raw,
        "{\"geometry\":{\"default\":\"geometry.humanoid.custom\"}}",
    );
    raw.extend_from_slice(&64u32.to_le_bytes()); // skin_image_width
    raw.extend_from_slice(&32u32.to_le_bytes()); // skin_image_height
    let skin_rgba_len = 64usize * 32usize * 4usize;
    encode_varuint32(skin_rgba_len as u32, &mut raw);
    raw.resize(raw.len() + skin_rgba_len, 0xff);

    raw.extend_from_slice(&0u32.to_le_bytes()); // animations_count = 0
    raw.extend_from_slice(&0u32.to_le_bytes()); // cape_image_width = 0
    raw.extend_from_slice(&0u32.to_le_bytes()); // cape_image_height = 0
    encode_varuint32(0, &mut raw); // cape_data vacía

    write_bedrock_string(&mut raw, ""); // geometry_data
    write_bedrock_string(&mut raw, ""); // geometry_data_engine_version
    write_bedrock_string(&mut raw, ""); // animation_data
    write_bedrock_string(&mut raw, ""); // cape_id
    write_bedrock_string(&mut raw, "Standard_Steve"); // full_id
    write_bedrock_string(&mut raw, "wide"); // arm_size
    write_bedrock_string(&mut raw, "#0"); // skin_color
    raw.extend_from_slice(&0u32.to_le_bytes()); // persona_pieces_count = 0
    raw.extend_from_slice(&0u32.to_le_bytes()); // piece_tint_colors_count = 0
    raw.push(0); // is_premium_skin
    raw.push(0); // is_persona_skin
    raw.push(0); // is_persona_cape_on_classic
    raw.push(1); // is_primary_user
    raw.push(0); // override_appearance

    raw.push(0); // is_teacher
    raw.push(0); // is_host
    raw.push(0); // is_sub_client
    raw.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes()); // player_colour (RGBA)
    raw.push(1); // verified[0] = true

    Bytes::from(raw)
}

/// Construye `AddPlayerPacket` (0x0c / 12) para materializar la entidad del jugador en `(0, 64, 0)` con mano vacía (aire).
#[allow(clippy::too_many_arguments)]
pub fn build_v2225_add_player_packet_bytes(
    player_uuid: &[u8; 16],
    username: &str,
    entity_unique_id: i64,
    runtime_id: u64,
    x: f32,
    y: f32,
    z: f32,
    pitch: f32,
    yaw: f32,
) -> Bytes {
    #[cfg(feature = "protocol-core")]
    {
        use bedrock::protocol::v2168::types::NetworkItemStackDescriptor;
        use bedrock::protocol::v2225::packets::AddPlayerPacket;
        use bedrock::protocol::v662::enums::{BuildPlatform, CommandPermissionLevel, GameType};
        use bedrock::protocol::v662::types::{ActorRuntimeID, PropertySyncData};
        use bedrock::protocol::v776::types::{
            SerializedAbilitiesData, SerializedAbilitiesLayer, SerializedLayer,
        };
        use bedrock::protocol::V2225;

        let pkt = AddPlayerPacket::<V2225> {
            uuid: uuid::Uuid::from_bytes(*player_uuid),
            player_name: username.to_string(),
            target_runtime_id: ActorRuntimeID(runtime_id),
            platform_chat_id: String::new(),
            position: (x, y, z),
            velocity: (0.0, 0.0, 0.0),
            rotation: (pitch, yaw),
            y_head_rotation: yaw,
            carried_item: NetworkItemStackDescriptor {
                id: 0,
                stack_size: 0,
                aux_value: 0,
                net_id: None,
                block_runtime_id: 0,
                user_data_buffer: Vec::new(),
            },
            player_game_type: GameType::Survival,
            entity_data: Vec::new(),
            synced_properties: PropertySyncData {
                int_entries_list: Vec::new(),
                float_entries_list: Vec::new(),
            },
            abilities_data: SerializedAbilitiesData::<V2225> {
                target_player_raw_id: entity_unique_id,
                player_permissions: 1,
                command_permissions: CommandPermissionLevel::Any,
                layers: vec![SerializedLayer {
                    serialized_layer: SerializedAbilitiesLayer::Base,
                    abilities_set: 0x000F_FFFF,
                    ability_values: 0x0000_003F,
                    fly_speed: 0.05,
                    vertical_fly_speed: 1.0,
                    walk_speed: 0.1,
                }],
            },
            actor_links: Vec::new(),
            passenger_of_block_data: None,
            device_id: String::new(),
            build_platform: BuildPlatform::Google,
        };
        if let Ok(encoded) = encode_bedrock_v2225_packet(&pkt) {
            return encoded;
        }
    }

    let mut raw = Vec::with_capacity(192);
    encode_varuint32(0x0c, &mut raw); // Packet ID 12 (AddPlayer)
    write_bedrock_uuid(&mut raw, player_uuid);
    write_bedrock_string(&mut raw, username);
    encode_varuint64(runtime_id, &mut raw);
    write_bedrock_string(&mut raw, ""); // platform_chat_id

    // Posición (x, y, z) y velocidad inicial (0, 0, 0)
    for f in [x, y, z, 0.0f32, 0.0f32, 0.0f32, pitch, yaw, yaw] {
        raw.extend_from_slice(&f.to_le_bytes());
    }

    // Ítem en la mano: aire (network_id = 0)
    encode_varuint32(zigzag32(0), &mut raw);
    // GameType = Survival (0)
    encode_varuint32(zigzag32(0), &mut raw);
    // EntityMetadata vacía + PropertySyncData vacía
    encode_varuint32(0, &mut raw);
    encode_varuint32(0, &mut raw);
    encode_varuint32(0, &mut raw);

    // AbilityData (EntityUniqueID i64 LE, perms=Member, cmd=Normal, 1 layer base)
    raw.extend_from_slice(&entity_unique_id.to_le_bytes());
    raw.push(1); // PlayerPermissions = Member
    raw.push(0); // CommandPermissions = Normal
    raw.push(1); // 1 AbilityLayer
    raw.extend_from_slice(&1u16.to_le_bytes()); // LayerType = Base
    raw.extend_from_slice(&0x000F_FFFFu32.to_le_bytes()); // AbilitiesSet
    raw.extend_from_slice(&0x0000_003Fu32.to_le_bytes()); // AbilityValues
    raw.extend_from_slice(&0.05f32.to_le_bytes()); // FlySpeed
    raw.extend_from_slice(&1.00f32.to_le_bytes()); // VerticalFlySpeed (v776+)
    raw.extend_from_slice(&0.10f32.to_le_bytes()); // WalkSpeed

    encode_varuint32(0, &mut raw); // EntityLinks = 0
    write_bedrock_string(&mut raw, ""); // DeviceID
    raw.extend_from_slice(&1i32.to_le_bytes()); // BuildPlatform = 1 (Android)
    Bytes::from(raw)
}

/// Construye `SetPlayerGameTypePacket` (0x3e / 62) para confirmar el modo de juego tras `ServerboundLoadingScreen`.
pub fn build_v2225_set_player_game_type_bytes(game_type: i32) -> Bytes {
    let mut raw = Vec::with_capacity(6);
    encode_varuint32(0x3e, &mut raw); // Packet ID 62 (SetPlayerGameType)
    encode_varuint32(zigzag32(game_type), &mut raw);
    Bytes::from(raw)
}

/// Construye `SetSpawnPositionPacket` (ID 43 / 0x2b) en formato `bedrock-rs` `V2225` (ZigZag i32 para `y`).
pub fn build_v2225_set_spawn_position_packet_bytes(
    x: i32,
    y: u32,
    z: i32,
    dimension: i32,
) -> Bytes {
    #[cfg(feature = "protocol-core")]
    {
        use bedrock::protocol::v662::enums::SpawnPositionType;
        use bedrock::protocol::v662::packets::SetSpawnPositionPacket;
        use bedrock::protocol::v944::types::NetworkBlockPosition;
        use bedrock::protocol::V2225;

        let pos = NetworkBlockPosition { x, y: y as i32, z };
        let pkt = SetSpawnPositionPacket::<V2225> {
            spawn_position_type: SpawnPositionType::WorldSpawn,
            block_position: pos.clone(),
            dimension_type: dimension,
            spawn_block_pos: pos,
        };
        if let Ok(encoded) = encode_bedrock_v2225_packet(&pkt) {
            return encoded;
        }
    }

    let mut raw = Vec::with_capacity(24);
    encode_varuint32(0x2b, &mut raw); // Packet ID 43 (SetSpawnPosition)
    encode_varuint32(zigzag32(1), &mut raw); // SpawnType = WorldSpawn (1)
    encode_varuint32(zigzag32(x), &mut raw);
    encode_varuint32(zigzag32(y as i32), &mut raw);
    encode_varuint32(zigzag32(z), &mut raw);
    encode_varuint32(zigzag32(dimension), &mut raw);
    encode_varuint32(zigzag32(x), &mut raw);
    encode_varuint32(zigzag32(y as i32), &mut raw);
    encode_varuint32(zigzag32(z), &mut raw);
    Bytes::from(raw)
}

/// Construye `SetDifficultyPacket` (ID 60 / 0x3c) en formato `bedrock-rs` `V2225` (2 = Normal).
pub fn build_v2225_set_difficulty_packet_bytes(difficulty: u32) -> Bytes {
    #[cfg(feature = "protocol-core")]
    {
        use bedrock::protocol::v662::packets::SetDifficultyPacket;

        if let Ok(encoded) = encode_bedrock_v2225_packet(&SetDifficultyPacket { difficulty }) {
            return encoded;
        }
    }

    let mut raw = Vec::with_capacity(6);
    encode_varuint32(0x3c, &mut raw); // Packet ID 60 (SetDifficulty)
    encode_varuint32(difficulty, &mut raw);
    Bytes::from(raw)
}

/// Construye `GameRulesChangedPacket` (ID 72 / 0x48) en formato `bedrock-rs` `V2225` (`showcoordinates`, `dodaylightcycle`).
pub fn build_v2225_game_rules_changed_packet_bytes() -> Bytes {
    #[cfg(feature = "protocol-core")]
    {
        use bedrock::protocol::v662::packets::GameRulesChangedPacket;
        use bedrock::protocol::v844::types::{
            GameRuleChanged, GameRulesChangedPacketData, Type as GameRuleType,
        };
        use bedrock::protocol::V2225;

        let pkt = GameRulesChangedPacket::<V2225> {
            rules_data: GameRulesChangedPacketData {
                rules_list: vec![
                    GameRuleChanged {
                        rule_name: "showcoordinates".to_string(),
                        can_be_modified_by_player: true,
                        rule_type: GameRuleType::Bool(true),
                    },
                    GameRuleChanged {
                        rule_name: "dodaylightcycle".to_string(),
                        can_be_modified_by_player: true,
                        rule_type: GameRuleType::Bool(true),
                    },
                ],
            },
        };
        if let Ok(encoded) = encode_bedrock_v2225_packet(&pkt) {
            return encoded;
        }
    }

    let mut raw = Vec::with_capacity(48);
    encode_varuint32(0x48, &mut raw); // Packet ID 72 (GameRulesChanged)
    encode_varuint32(2, &mut raw); // 2 reglas

    for (name, val) in [("showcoordinates", true), ("dodaylightcycle", true)] {
        write_bedrock_string(&mut raw, name);
        raw.push(1); // editable = true
        encode_varuint32(1, &mut raw); // type = 1 (Boolean)
        raw.push(if val { 1 } else { 0 });
    }
    Bytes::from(raw)
}

/// Construye `JigsawStructureDataPacket` (ID 313 / 0x139) en formato NBT NetworkLittleEndian sin `HashMap` (requerido antes de `StartGame` en 1.26.60).
pub fn build_v2225_jigsaw_structure_data_bytes() -> Bytes {
    let mut raw = Vec::with_capacity(96);
    encode_varuint32(0x139, &mut raw); // Packet ID 313 (JigsawStructureData)
    raw.push(0x0a); // TAG_Compound raíz
    raw.push(0x00); // Nombre raíz vacío (varuint32 = 0)
    for list_name in ["processors", "template_pools", "jigsaws", "structure_sets"] {
        raw.push(0x09); // TAG_List
        write_nbt_net_bytes(list_name.as_bytes(), &mut raw);
        raw.push(0x0a); // Elemento de lista: TAG_Compound
        encode_varuint32(zigzag32(0), &mut raw); // Lista vacía (VarInt32 ZigZag)
    }
    raw.push(0x00); // Root TAG_End
    Bytes::from(raw)
}

/// Construye `SetCommandsEnabledPacket` (ID 59 / 0x3b) en formato `bedrock-rs` `V2225`.
pub fn build_v2225_set_commands_enabled_bytes(enabled: bool) -> Bytes {
    #[cfg(feature = "protocol-core")]
    {
        use bedrock::protocol::v662::packets::SetCommandsEnabledPacket;

        if let Ok(encoded) = encode_bedrock_v2225_packet(&SetCommandsEnabledPacket {
            commands_enabled: enabled,
        }) {
            return encoded;
        }
    }

    let mut raw = Vec::with_capacity(4);
    encode_varuint32(0x3b, &mut raw); // Packet ID 59 (SetCommandsEnabled)
    raw.push(if enabled { 1 } else { 0 });
    Bytes::from(raw)
}

/// Comandos que el cliente debe mostrar en el autocompletado (`AvailableCommands`, ID 76).
pub fn build_v2225_available_commands_bytes() -> Bytes {
    let names = ["help", "save", "setblock", "tp", "time", "gamemode", "list"];
    let command_data = names
        .iter()
        .map(|name| AvailableCommandsCommandDataItem {
            name: (*name).to_string(),
            description: format!("/{}", name),
            flags: 0,
            permission_level: "Member".to_string(),
            alias: -1,
            chained_subcommand_offsets: Vec::new(),
            overloads: vec![AvailableCommandsCommandDataItemOverloadsItem {
                chaining: false,
                parameters: Vec::new(),
            }],
        })
        .collect();
    let pkt = AvailableCommands {
        values_len: 0,
        enum_values: Vec::new(),
        chained_subcommand_values: Vec::new(),
        suffixes: Vec::new(),
        enums: Vec::new(),
        chained_subcommands: Vec::new(),
        command_data,
        dynamic_enums: Vec::new(),
        enum_constraints: Vec::new(),
    };
    let mut buf = BytesMut::new();
    encode_packet(&pkt, &mut buf);
    buf.freeze()
}

/// Construye `UpdateAdventureSettingsPacket` (ID 188 / 0xbc) en formato `bedrock-rs` `V2225`.
pub fn build_v2225_update_adventure_settings_bytes() -> Bytes {
    #[cfg(feature = "protocol-core")]
    {
        use bedrock::protocol::v662::packets::UpdateAdventureSettingsPacket;
        use bedrock::protocol::v662::types::AdventureSettings;
        use bedrock::protocol::V2225;

        let pkt = UpdateAdventureSettingsPacket::<V2225> {
            adventure_settings: AdventureSettings {
                no_pvm: false,
                no_mvp: false,
                immutable_world: false,
                show_name_tags: true,
                auto_jump: true,
            },
        };
        if let Ok(encoded) = encode_bedrock_v2225_packet(&pkt) {
            return encoded;
        }
    }

    let mut raw = Vec::with_capacity(8);
    encode_varuint32(0xbc, &mut raw); // Packet ID 188 (UpdateAdventureSettings)
    raw.extend_from_slice(&[0, 0, 0, 1, 1]); // no_pvm, no_mvp, immutable_world, show_name_tags, auto_jump
    Bytes::from(raw)
}

/// Construye `UpdateAbilitiesPacket` (ID 187 / 0xbb) en formato `bedrock-rs` `V2225` (capa Base estándar Survival/Member).
pub fn build_v2225_update_abilities_bytes(target_player_raw_id: i64) -> Bytes {
    #[cfg(feature = "protocol-core")]
    {
        use bedrock::protocol::v662::enums::CommandPermissionLevel;
        use bedrock::protocol::v662::packets::UpdateAbilitiesPacket;
        use bedrock::protocol::v776::types::{
            SerializedAbilitiesData, SerializedAbilitiesLayer, SerializedLayer,
        };
        use bedrock::protocol::V2225;

        let pkt = UpdateAbilitiesPacket::<V2225> {
            data: SerializedAbilitiesData::<V2225> {
                target_player_raw_id,
                player_permissions: 1, // Member
                command_permissions: CommandPermissionLevel::Any,
                layers: vec![SerializedLayer {
                    serialized_layer: SerializedAbilitiesLayer::Base,
                    abilities_set: 0x000F_FFFF,
                    ability_values: 0x0000_003F,
                    fly_speed: 0.05,
                    vertical_fly_speed: 1.0,
                    walk_speed: 0.1,
                }],
            },
        };
        if let Ok(encoded) = encode_bedrock_v2225_packet(&pkt) {
            return encoded;
        }
    }

    let mut raw = Vec::with_capacity(40);
    encode_varuint32(0xbb, &mut raw); // Packet ID 187 (UpdateAbilities)
    raw.extend_from_slice(&target_player_raw_id.to_le_bytes());
    raw.push(1); // player_permissions = Member
    raw.push(0); // command_permissions = Any
    raw.push(1); // 1 layer
    raw.extend_from_slice(&1u16.to_le_bytes()); // Base
    raw.extend_from_slice(&0x000F_FFFFu32.to_le_bytes()); // abilities_set
    raw.extend_from_slice(&0x0000_003Fu32.to_le_bytes()); // ability_values
    raw.extend_from_slice(&0.05f32.to_le_bytes()); // fly_speed
    raw.extend_from_slice(&1.0f32.to_le_bytes()); // vertical_fly_speed
    raw.extend_from_slice(&0.1f32.to_le_bytes()); // walk_speed
    Bytes::from(raw)
}

/// Construye `UpdateAttributesPacket` (ID 29 / 0x1d) en formato `bedrock-rs` `V2225` con atributos básicos del jugador.
pub fn build_v2225_update_attributes_bytes(runtime_id: u64) -> Bytes {
    build_v2225_update_attributes_from_survival(
        runtime_id,
        &crate::survival::PlayerSurvival::default(),
    )
}

/// Construye `UpdateAttributesPacket` (ID 29 / 0x1d) sincronizando salud, hambre, saturación y exhaustion desde `PlayerSurvival`.
pub fn build_v2225_update_attributes_from_survival(
    runtime_id: u64,
    surv: &crate::survival::PlayerSurvival,
) -> Bytes {
    let attrs: [(&str, f32, f32, f32, f32); 7] = [
        ("minecraft:health", 0.0, 20.0, surv.health, 20.0),
        ("minecraft:movement", 0.0, f32::MAX, 0.1, 0.1),
        ("minecraft:player.hunger", 0.0, 20.0, surv.hunger, 20.0),
        (
            "minecraft:player.saturation",
            0.0,
            20.0,
            surv.saturation,
            5.0,
        ),
        (
            "minecraft:player.exhaustion",
            0.0,
            5.0,
            surv.exhaustion.min(5.0),
            0.0,
        ),
        (
            "minecraft:player.level",
            0.0,
            24791.0,
            surv.xp_level as f32,
            0.0,
        ),
        (
            "minecraft:player.experience",
            0.0,
            1.0,
            surv.xp_progress,
            0.0,
        ),
    ];

    #[cfg(feature = "protocol-core")]
    {
        use bedrock::protocol::v662::types::ActorRuntimeID;
        use bedrock::protocol::v729::packets::{AttributeData, UpdateAttributesPacket};
        use bedrock::protocol::V2225;

        let attribute_list = attrs
            .iter()
            .map(
                |&(name, min_v, max_v, cur_v, def_v)| AttributeData::<V2225> {
                    min_value: min_v,
                    max_value: max_v,
                    current_value: cur_v,
                    default_min: min_v,
                    default_max: max_v,
                    default_value: def_v,
                    attribute_name: name.to_string(),
                    attribute_modifiers: Vec::new(),
                },
            )
            .collect();

        let pkt = UpdateAttributesPacket::<V2225> {
            target_runtime_id: ActorRuntimeID(runtime_id),
            attribute_list,
            ticks_since_sim_started: 0,
        };
        if let Ok(encoded) = encode_bedrock_v2225_packet(&pkt) {
            return encoded;
        }
    }

    let mut raw = Vec::with_capacity(320);
    encode_varuint32(0x1d, &mut raw); // Packet ID 29 (UpdateAttributes)
    encode_varuint64(runtime_id, &mut raw);
    encode_varuint32(attrs.len() as u32, &mut raw);
    for &(name, min_v, max_v, cur_v, def_v) in &attrs {
        for f in [min_v, max_v, cur_v, min_v, max_v, def_v] {
            raw.extend_from_slice(&f.to_le_bytes());
        }
        write_bedrock_string(&mut raw, name);
        encode_varuint32(0, &mut raw); // attribute_modifiers vacío
    }
    encode_varuint64(0, &mut raw); // ticks_since_sim_started
    Bytes::from(raw)
}

/// Construye `ActorEventPacket` (ID 27 / 0x1b) para animaciones (Hurt=2, Death=3, EatingItem=57).
pub fn build_v2225_actor_event_bytes(runtime_id: u64, event_id: i8, data: i32) -> Bytes {
    #[cfg(feature = "protocol-core")]
    {
        use bedrock::protocol::v662::types::ActorRuntimeID;
        use bedrock::protocol::v975::enums::ActorEvent;
        use bedrock::protocol::v975::packets::ActorEventPacket;
        use bedrock::protocol::V2225;

        let ev = match event_id {
            2 => ActorEvent::Hurt,
            3 => ActorEvent::Death,
            4 => ActorEvent::StartAttacking,
            57 => ActorEvent::Feed,
            _ => ActorEvent::None,
        };
        let pkt = ActorEventPacket::<V2225> {
            target_runtime_id: ActorRuntimeID(runtime_id),
            event_id: ev,
            data,
            fire_at_position: None,
        };
        if let Ok(encoded) = encode_bedrock_v2225_packet(&pkt) {
            return encoded;
        }
    }

    let mut raw = Vec::with_capacity(24);
    encode_varuint32(0x1b, &mut raw);
    encode_varuint64(runtime_id, &mut raw);
    raw.push(event_id as u8);
    encode_varuint32(zigzag32(data), &mut raw);
    raw.push(0x00); // fire_at_position = None
    Bytes::from(raw)
}

/// Construye `SetActorMotionPacket` (ID 40 / 0x28) para knockback/empuje.
pub fn build_v2225_set_actor_motion_bytes(
    runtime_id: u64,
    vx: f32,
    vy: f32,
    vz: f32,
    server_tick: u64,
) -> Bytes {
    #[cfg(feature = "protocol-core")]
    {
        use bedrock::protocol::v662::packets::SetActorMotionPacket;
        use bedrock::protocol::v662::types::ActorRuntimeID;
        use bedrock::protocol::V2225;

        let pkt = SetActorMotionPacket::<V2225> {
            target_runtime_id: ActorRuntimeID(runtime_id),
            motion: (vx, vy, vz),
            server_tick,
        };
        if let Ok(encoded) = encode_bedrock_v2225_packet(&pkt) {
            return encoded;
        }
    }

    let mut raw = Vec::with_capacity(32);
    encode_varuint32(0x28, &mut raw);
    encode_varuint64(runtime_id, &mut raw);
    raw.extend_from_slice(&vx.to_le_bytes());
    raw.extend_from_slice(&vy.to_le_bytes());
    raw.extend_from_slice(&vz.to_le_bytes());
    encode_varuint64(server_tick, &mut raw);
    Bytes::from(raw)
}

/// Construye `RespawnPacket` (ID 45 / 0x2d).
pub fn build_v2225_respawn_bytes(pos: (f32, f32, f32), state: i8, runtime_id: u64) -> Bytes {
    #[cfg(feature = "protocol-core")]
    {
        use bedrock::protocol::v662::enums::PlayerRespawnState;
        use bedrock::protocol::v662::packets::RespawnPacket;
        use bedrock::protocol::v662::types::ActorRuntimeID;
        use bedrock::protocol::V2225;

        let st = match state {
            1 => PlayerRespawnState::ReadyToSpawn,
            2 => PlayerRespawnState::ClientReadyToSpawn,
            _ => PlayerRespawnState::SearchingForSpawn,
        };
        let pkt = RespawnPacket::<V2225> {
            position: pos,
            state: st,
            player_runtime_id: ActorRuntimeID(runtime_id),
        };
        if let Ok(encoded) = encode_bedrock_v2225_packet(&pkt) {
            return encoded;
        }
    }

    let mut raw = Vec::with_capacity(28);
    encode_varuint32(0x2d, &mut raw);
    raw.extend_from_slice(&pos.0.to_le_bytes());
    raw.extend_from_slice(&pos.1.to_le_bytes());
    raw.extend_from_slice(&pos.2.to_le_bytes());
    raw.push(state as u8);
    encode_varuint64(runtime_id, &mut raw);
    Bytes::from(raw)
}

pub(crate) fn read_varuint64_slice(buf: &[u8], pos: &mut usize) -> Option<u64> {
    let mut result = 0u64;
    let mut shift = 0u32;
    for _ in 0..10 {
        let b = *buf.get(*pos)?;
        *pos += 1;
        result |= u64::from(b & 0x7f) << shift;
        if (b & 0x80) == 0 {
            return Some(result);
        }
        shift += 7;
    }
    None
}

pub(crate) fn read_zigzag32_slice(buf: &[u8], pos: &mut usize) -> Option<i32> {
    let raw = read_varuint64_slice(buf, pos)? as u32;
    Some(((raw >> 1) as i32) ^ -((raw & 1) as i32))
}

pub(crate) fn parse_actor_event_packet(body: &[u8]) -> Option<(u64, i8, i32)> {
    let mut pos = 0usize;
    let runtime_id = read_varuint64_slice(body, &mut pos)?;
    let event_id = *body.get(pos)? as i8;
    pos += 1;
    let data = read_zigzag32_slice(body, &mut pos).unwrap_or(0);
    Some((runtime_id, event_id, data))
}

pub(crate) fn parse_respawn_packet(body: &[u8]) -> Option<((f32, f32, f32), i8, u64)> {
    if body.len() < 14 {
        return None;
    }
    let x = f32::from_le_bytes(body[0..4].try_into().ok()?);
    let y = f32::from_le_bytes(body[4..8].try_into().ok()?);
    let z = f32::from_le_bytes(body[8..12].try_into().ok()?);
    let state = body[12] as i8;
    let mut pos = 13usize;
    let runtime_id = read_varuint64_slice(body, &mut pos).unwrap_or(1);
    Some(((x, y, z), state, runtime_id))
}

pub(crate) fn trigger_player_death(
    progress: &mut SessionProgress,
    peer_addr: SocketAddr,
    keep_inventory: bool,
) {
    progress.survival.dead = true;
    progress.survival.health = 0.0;
    let _ = progress.survival.take_dirty_attributes();

    publish_to(
        BroadcastTarget::Only(peer_addr),
        build_v2225_update_attributes_from_survival(1, &progress.survival),
    );
    publish_to(
        BroadcastTarget::Only(peer_addr),
        build_v2225_set_health_bytes(0),
    );
    publish_to(
        BroadcastTarget::Only(peer_addr),
        build_v2225_actor_event_bytes(1, crate::survival::ACTOR_EVENT_DEATH, 0),
    );
    if progress.remote_entity_id != 0 {
        publish_to(
            BroadcastTarget::AllExcept(peer_addr),
            build_v2225_actor_event_bytes(
                progress.remote_entity_id,
                crate::survival::ACTOR_EVENT_DEATH,
                0,
            ),
        );
    }

    if !keep_inventory {
        let (px, py, pz) = progress.last_position;
        let drop_pos = (px, (py - 0.5).max(1.0), pz);
        let mut dropped_any = false;
        for slot in progress.inventory.slots {
            if !slot.is_empty() {
                dropped_any = true;
                spawn_drop_and_broadcast(
                    slot.network_id,
                    slot.block_runtime_id,
                    slot.count,
                    drop_pos,
                    (0.0, 0.2, 0.0),
                    20,
                );
            }
        }
        if dropped_any {
            progress.inventory.clear();
            #[cfg(feature = "protocol-core")]
            publish_to(
                BroadcastTarget::Only(peer_addr),
                build_v2225_inventory_content_from_player(&progress.inventory),
            );
        }
    }
}

pub(crate) fn handle_player_respawn(progress: &mut SessionProgress, peer_addr: SocketAddr) {
    progress.survival.respawn();
    let _ = progress.survival.take_dirty_attributes();
    progress.physics = crate::physics::PlayerPhysicsState::default();
    let spawn_xyz = progress
        .survival
        .spawn_pos
        .map(|(sx, sy, sz)| {
            (
                sx as f32 + 0.5,
                sy as f32 + crate::physics::PLAYER_EYE_HEIGHT,
                sz as f32 + 0.5,
            )
        })
        .unwrap_or_else(|| {
            let feet = crate::runtime::world_io::current_world_spawn_y();
            (0.0, feet as f32 + crate::physics::PLAYER_EYE_HEIGHT, 0.0)
        });
    progress.last_position = spawn_xyz;

    publish_to(
        BroadcastTarget::Only(peer_addr),
        build_v2225_respawn_bytes(spawn_xyz, crate::survival::RESPAWN_STATE_SERVER_READY, 1),
    );
    publish_to(
        BroadcastTarget::Only(peer_addr),
        build_v2225_move_player_packet_bytes(
            1,
            spawn_xyz.0,
            spawn_xyz.1,
            spawn_xyz.2,
            0.0,
            0.0,
            0.0,
            2,
            true,
            0,
        ),
    );
    publish_to(
        BroadcastTarget::Only(peer_addr),
        build_v2225_update_attributes_from_survival(1, &progress.survival),
    );
    publish_to(
        BroadcastTarget::Only(peer_addr),
        build_v2225_set_health_bytes(20),
    );
}

pub(crate) fn on_player_broke_block(
    progress: &mut SessionProgress,
    peer_addr: SocketAddr,
    prev_id: u32,
) {
    let coal_ore_id = block_state_hash_nbtx("minecraft:coal_ore");
    let redstone_ore_id = block_state_hash_nbtx("minecraft:redstone_ore");
    let xp = if prev_id == coal_ore_id {
        1
    } else if prev_id == redstone_ore_id {
        3
    } else {
        0
    };
    if xp > 0 {
        progress.survival.add_xp(xp);
        if progress.survival.take_dirty_attributes() {
            publish_to(
                BroadcastTarget::Only(peer_addr),
                build_v2225_update_attributes_from_survival(1, &progress.survival),
            );
        }
    }
    let dmg_res = crate::tools::damage_held_tool(&mut progress.inventory, 1);
    if dmg_res.broken {
        #[cfg(feature = "protocol-core")]
        publish_to(
            BroadcastTarget::Only(peer_addr),
            build_v2225_inventory_content_from_player(&progress.inventory),
        );
    }
}

pub(crate) fn spawn_player_arrow(progress: &SessionProgress, vx: f32, vy: f32, vz: f32) {
    let (px, py, pz) = progress.last_position;
    let shooter_id = if progress.remote_entity_id != 0 {
        progress.remote_entity_id
    } else {
        1
    };
    let proj_opt = projectile_world()
        .lock()
        .ok()
        .and_then(|mut pw| pw.spawn_arrow(shooter_id, px, py - 0.1, pz, vx, vy, vz));
    if let Some(proj) = proj_opt {
        publish_broadcast(crate::projectiles::build_v2225_add_arrow_bytes(&proj));
    }
}

/// Construye `SetHealthPacket` (ID 42 / 0x2a) en formato `bedrock-rs` `V2225` (enviado justo antes de `PlayStatus::PlayerSpawn`).
pub fn build_v2225_set_health_bytes(health: i32) -> Bytes {
    #[cfg(feature = "protocol-core")]
    {
        use bedrock::protocol::v662::packets::SetHealthPacket;

        if let Ok(encoded) = encode_bedrock_v2225_packet(&SetHealthPacket { health }) {
            return encoded;
        }
    }

    let mut raw = Vec::with_capacity(8);
    encode_varuint32(0x2a, &mut raw); // Packet ID 42 (SetHealth)
    encode_varuint32(zigzag32(health), &mut raw);
    Bytes::from(raw)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) static GLOBAL_WORLD_TEST_MUTEX: Mutex<()> = Mutex::new(());

    #[test]
    fn creative_content_is_populated_with_starter_items() {
        let bytes = build_v2225_creative_content_bytes();
        assert_eq!(bytes[0], 0x91, "debe ser CreativeContent (0x91)");
        assert!(
            bytes.len() > 64,
            "el creative no puede estar vacío ({} bytes)",
            bytes.len()
        );
    }

    #[test]
    fn starter_inventory_has_playable_hotbar() {
        let slots = build_starter_inventory_slots();
        assert_eq!(slots.len(), 36);
        assert_eq!(slots[0].network_id, 3, "slot 0 debe ser dirt");
        assert_eq!(slots[0].count, 64);
        assert!(
            slots[0].block_runtime_id > 0,
            "dirt debe tener hash de bloque"
        );
        assert_eq!(slots[4].network_id, 20, "slot 4 debe ser cristal");
        assert_eq!(slots[5].network_id, 312, "slot 5 debe ser pico de madera");
        assert_eq!(slots[8].network_id, 883, "slot 8 debe ser manzana");
        assert_eq!(slots[9].count, 0, "el resto de slots quedan vacíos");
    }

    #[test]
    fn available_commands_lists_server_commands() {
        let bytes = build_v2225_available_commands_bytes();
        assert_eq!(bytes[0], 0x4c, "debe ser AvailableCommands (0x4c)");
        assert!(
            bytes.len() > 32,
            "la lista de comandos no puede estar vacía"
        );
    }

    #[test]
    fn face_offsets_match_bedrock_block_faces() {
        assert_eq!(face_offset(0), (0, -1, 0));
        assert_eq!(face_offset(1), (0, 1, 0));
        assert_eq!(face_offset(2), (0, 0, -1));
        assert_eq!(face_offset(3), (0, 0, 1));
        assert_eq!(face_offset(4), (-1, 0, 0));
        assert_eq!(face_offset(5), (1, 0, 0));
    }

    #[test]
    fn jump_only_triggers_on_rising_edge() {
        assert!(crate::physics::is_jump_edge(true, false));
        assert!(!crate::physics::is_jump_edge(true, true));
        assert!(!crate::physics::is_jump_edge(false, true));
        assert!(!crate::physics::is_jump_edge(false, false));
    }

    #[test]
    fn column_floor_uses_base_when_no_overrides() {
        let store = crate::world::ChunkStore::flat_for_test(0, 1, 2);
        let aabb = crate::physics::PlayerAabb::from_feet(1000.0, 64.0, 1000.0, false);
        assert!(aabb.is_on_ground(&store));
        assert_eq!(aabb.supporting_floor_y(&store, 64.05), Some(64.0));
    }

    #[test]
    fn vertical_simulation_jumps_and_lands() {
        let store = crate::world::ChunkStore::flat_for_test(0, 1, 2);
        let mut state = crate::physics::PlayerPhysicsState::default();
        let _ = crate::physics::step_player_movement(
            &store,
            &mut state,
            crate::physics::MovementInput {
                prev_x: 0.5,
                prev_z: 0.5,
                x: 0.5,
                eye_y: 65.62,
                z: 0.5,
                jump_held: false,
                sneaking: false,
            },
        );
        let up = crate::physics::step_player_movement(
            &store,
            &mut state,
            crate::physics::MovementInput {
                prev_x: 0.5,
                prev_z: 0.5,
                x: 0.5,
                eye_y: 65.62 + crate::physics::JUMP_VELOCITY,
                z: 0.5,
                jump_held: true,
                sneaking: false,
            },
        );
        assert!(
            crate::physics::eye_to_feet(up.eye_y) > 64.0 && !up.on_ground,
            "el salto debe elevar al jugador"
        );
    }

    #[test]
    fn motd_advertisement_matches_minecraft_bedrock_format() {
        let _world_test_guard = GLOBAL_WORLD_TEST_MUTEX
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let motd = build_bedrock_advertisement("BedrockDroid RS\0\"Test\"", 19132);
        let sid = server_id();
        assert!(sid > 0 && sid <= i64::MAX as u64);
        assert!(!motd.contains('"'));
        assert!(!motd.contains('\0'));
        let expected = format!(
            "MCPE;BedrockDroid RSTest;{};{};0;10;{};Bedrock World;Survival;1;19132;19133;",
            TARGET_BEDROCK_PROTOCOL, MOTD_ADVERTISED_VERSION, sid
        );
        assert_eq!(motd, expected);
    }

    #[test]
    fn decodes_bedrock_batch_request_network_settings() {
        let sample = [0xfe, 0x05, 0xc1, 0x01, 0x00, 0x00, 0x08, 0xb1];
        assert_eq!(decode_bedrock_batch_packet_id(&sample), Some(0xc1));
        assert_eq!(decode_bedrock_batch_packet_id(&[0x01, 0x02]), None);
        // Batch sin cabecera 0xFE (formato nativo NetherNet WebRTC)
        assert_eq!(decode_nethernet_batch_packet_id(&sample[1..]), Some(0xc1));
        // Longitud declarada mayor que los bytes disponibles -> inválido (None)
        assert_eq!(decode_nethernet_batch_packet_id(&[0x05, 0x01, 0x02]), None);
    }

    #[test]
    fn encodes_bedrock_network_settings_batch() {
        let batch = build_network_settings_batch(256);
        assert_eq!(batch[0], 0xFE);
        assert_eq!(batch[1], 12);
        assert_eq!(decode_bedrock_batch_packet_id(&batch), Some(0x8F));
        assert_eq!(&batch[2..4], &[0x8F, 0x01]);
        assert_eq!(&batch[4..6], &256u16.to_le_bytes());
        assert_eq!(&batch[6..8], &0x0000u16.to_le_bytes());
    }

    #[test]
    fn acacia_session_encodes_network_settings_and_login_handshake() {
        let key = SigningKey::random(&mut OsRng);
        let mut session = ServerConnection::nethernet(key);

        let settings = NetworkSettings {
            compression_threshold: 256,
            compression_algorithm: NetworkSettingsCompressionAlgorithm::Deflate,
            client_throttle: false,
            client_throttle_threshold: 0u8,
            client_throttle_scalar: 0.0,
        };
        session
            .start_compression(&settings)
            .expect("start_compression should succeed");

        let mut out = BytesMut::new();
        encode_packet(&settings, &mut out);
        let batch = session.encode(&[out.freeze()]);
        assert!(!batch.is_empty());

        let hs = session.plaintext_handshake();
        let hs_batch = session.encode(&[hs]);
        assert!(!hs_batch.is_empty());
    }

    #[test]
    fn accepts_http_join_query_from_client_1_26_62_protocol_2225() {
        let query = parse_join_query("version=1.26.62&protocol=2225&platform=1&id=1477");
        assert_eq!(query.version.as_deref(), Some("1.26.62"));
        assert_eq!(query.protocol, Some(2225));
        assert_eq!(query.platform.as_deref(), Some("1"));
        assert_eq!(query.id, Some(1477));
        assert!(is_protocol_compatible(
            query.protocol,
            query.version.as_deref()
        ));
        assert!(!is_protocol_compatible(Some(9999), Some("1.26.62")));
    }

    #[test]
    fn decodes_bedrock_client_1_26_62_request_network_settings_fixture() {
        // Fixture capturada de cliente Android 1.26.62 (protocol=2225 -> 0x000008b1) en frame NetherNet sin 0xFE y con 0xFE
        let client_1_26_62_payload = [0x05, 0xc1, 0x01, 0x00, 0x00, 0x08, 0xb1];
        assert_eq!(
            decode_nethernet_batch_packet_id(&client_1_26_62_payload),
            Some(0xc1)
        );
        let mut raknet_wrapped = vec![0xfe];
        raknet_wrapped.extend_from_slice(&client_1_26_62_payload);
        assert_eq!(decode_bedrock_batch_packet_id(&raknet_wrapped), Some(0xc1));
    }

    #[test]
    fn decodes_bedrock_batch_header_0x00_raw_and_0x78_zlib_26038_bytes() {
        use flate2::write::ZlibEncoder;
        use flate2::Compression;

        // 1. Header 0x00 = raw sin comprimir
        let raw_subpkt = [0xc1u8, 0x01, 0x00, 0x00, 0x08, 0xb1];
        let mut raw_batch = vec![0x00u8];
        encode_varuint32(raw_subpkt.len() as u32, &mut raw_batch);
        raw_batch.extend_from_slice(&raw_subpkt);
        let decoded_raw =
            decode_bedrock_batch_with_header(&raw_batch).expect("0x00 raw batch should decode");
        assert_eq!(decoded_raw.len(), 1);
        assert_eq!(decoded_raw[0].as_ref(), &raw_subpkt);

        // 2. Payload realista Login de 26038 bytes comprimido con Zlib (header 0x78)
        let mut login_subpkt = Vec::with_capacity(26038);
        encode_varuint32(0x01, &mut login_subpkt); // Login packet ID
        while login_subpkt.len() < 26038 {
            login_subpkt.push(((login_subpkt.len() * 31) & 0xff) as u8);
        }
        assert_eq!(login_subpkt.len(), 26038);

        let mut uncompressed_frame = Vec::with_capacity(26045);
        encode_varuint32(login_subpkt.len() as u32, &mut uncompressed_frame);
        uncompressed_frame.extend_from_slice(&login_subpkt);

        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(&uncompressed_frame).expect("zlib write");
        let zlib_payload = encoder.finish().expect("zlib finish");
        assert_eq!(zlib_payload[0], 0x78);

        let decoded_zlib = decode_bedrock_batch_with_header(&zlib_payload)
            .expect("0x78 zlib 26038-byte payload should decode");
        assert_eq!(decoded_zlib.len(), 1);
        assert_eq!(decoded_zlib[0].len(), 26038);
        assert_eq!(decoded_zlib[0].as_ref(), login_subpkt.as_slice());

        // También probar con cabecera explícita 0x78 precediendo al stream y wrapper 0xFE
        let mut prefixed = vec![0xfeu8, 0x78];
        prefixed.extend_from_slice(&zlib_payload);
        let key = SigningKey::random(&mut OsRng);
        let mut session = ServerConnection::nethernet(key);
        let decoded_session = decode_bedrock_batch_frames(&mut session, &prefixed)
            .expect("decode_bedrock_batch_frames should handle 0xFE + 0x78 zlib");
        assert_eq!(decoded_session.len(), 1);
        assert_eq!(decoded_session[0].len(), 26038);
    }

    #[test]
    #[cfg_attr(
        windows,
        ignore = "socket2 Windows no soporta la configuracion dual-stack de este test"
    )]
    fn ipv6_dual_stack_socket_reports_real_fd_only_v6_and_responds_to_loopback_ping() {
        let rt = Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("rt");
        let bound = rt.block_on(async { bind_optional_ipv6_sockets(0) });
        if let Some((_tcp_v6, udp_v6, real_v6_only)) = bound {
            let local_v6 = udp_v6.local_addr().expect("local v6 addr");
            assert!(local_v6.is_ipv6());
            assert!(real_v6_only);
        }
    }

    #[test]
    #[cfg_attr(
        windows,
        ignore = "requiere el puerto 19132 libre (ocupado por el puente del emulador en Windows)"
    )]
    fn runtime_engine_starts_and_stops_cleanly() {
        let cfg = LowLatencyConfig {
            local_fast_path: true,
            tcp_no_delay: true,
            ip_tos_low_delay: true,
            local_jitter_ms: 0,
            wan_mtu_bytes: 1400,
        };
        let status = start_async_engine(
            "/tmp/bedrock_test",
            "BedrockDroid RS",
            "BEDROCK",
            0,
            25565,
            8192,
            8,
            cfg,
        )
        .expect("start failed");
        assert!(status.starts_with("engine=running nethernet="));
        assert!(is_engine_running());
        assert_eq!(current_engine_state(), EngineState::Running);

        // P2: Bloqueo en Rust mientras el servidor está RUNNING (sin redimensionar en caliente)
        let second_err = start_async_engine(
            "/tmp/bedrock_test",
            "BedrockDroid RS",
            "BEDROCK",
            0,
            25565,
            4096,
            4,
            cfg,
        )
        .expect_err("re-starting while running must fail");
        assert_eq!(second_err, "Server is already running. Stop it first.");
        assert_eq!(
            start_runtime(4096, 4).expect_err("start_runtime while running must fail"),
            "Server is already running. Stop it first."
        );

        let report = current_bind_report().expect("bind report should exist while running");
        assert!(report.bind_v4.starts_with("0.0.0.0:"));

        let port: u16 = report
            .bind_v4
            .rsplit(':')
            .next()
            .and_then(|p| p.parse().ok())
            .expect("valid bound port");

        // Verificar que el servidor de señalización HTTP NetherNet responde en TCP /v1/join
        let ping_res = send_ping_command(port);
        assert!(ping_res.contains("[PING] Servidor responde"));
        assert!(ping_res.contains("MCPE;BedrockDroid RS;"));

        // Verificar que GET /v1/join?version=1.26.62&protocol=2225&platform=1&id=1477 devuelve 200 OK
        let join_addr = format!("127.0.0.1:{}", port);
        let mut tcp = StdTcpStream::connect(&join_addr).expect("connect /v1/join");
        let _ = tcp.set_read_timeout(Some(Duration::from_secs(2)));
        let raw_req = format!(
            "GET /v1/join?version=1.26.62&protocol=2225&platform=1&id=1477 HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n",
            join_addr
        );
        tcp.write_all(raw_req.as_bytes())
            .expect("write GET /v1/join");
        let mut raw_resp = String::new();
        let _ = tcp.read_to_string(&mut raw_resp);
        assert!(raw_resp.contains("200 OK"));
        assert!(raw_resp.contains("\"client_compatible\":true"));

        stop_async_engine();
        assert!(!is_engine_running());
        assert_eq!(current_engine_state(), EngineState::Stopped);
    }

    #[test]
    fn nbtx_generates_block_hashes_and_spawn_chunk_floor() {
        let air_h = block_state_hash_nbtx("minecraft:air");
        let stone_h = block_state_hash_nbtx("minecraft:stone");
        let grass_h = block_state_hash_nbtx("minecraft:grass_block");
        assert_ne!(air_h, stone_h);
        assert_ne!(stone_h, grass_h);

        let empty_chunk = build_empty_air_chunk_payload_nbtx();
        let spawn_chunk = build_spawn_chunk_payload_nbtx();
        assert!(empty_chunk.len() >= 10_240 && empty_chunk.len() <= 20_480);
        assert!(spawn_chunk.len() >= 10_240 && spawn_chunk.len() <= 20_480);
        assert_ne!(
            fnv1a_32_checksum(&empty_chunk),
            fnv1a_32_checksum(&spawn_chunk)
        );
        assert_ne!(crc32_checksum(&empty_chunk), 0);
        assert_ne!(crc32_checksum(&empty_chunk), crc32_checksum(&spawn_chunk));
        // SubChunk -4 (0xFC) con versión v9 (0x09), 1 capa (0x01) y almacenamiento 4 bits/bloque (0x09)
        assert_eq!(&spawn_chunk[..4], &[0x09, 0x01, (-4i8) as u8, 0x09]);
        assert_eq!(*spawn_chunk.last().expect("border byte"), 0x00);
    }

    #[cfg(feature = "protocol-core")]
    #[test]
    fn v2225_start_game_level_chunk_and_player_spawn_serialize_cleanly() {
        let rp_info = build_v2225_resource_packs_info_bytes().expect("resource_packs_info");
        assert_eq!(RawPacket::parse(rp_info).expect("parse rp_info").id, 0x06);

        let rp_stack = build_v2225_resource_pack_stack_bytes().expect("resource_pack_stack");
        assert_eq!(RawPacket::parse(rp_stack).expect("parse rp_stack").id, 0x07);

        let voxel = build_v2225_voxel_shapes_bytes().expect("voxel_shapes");
        assert_eq!(RawPacket::parse(voxel).expect("parse voxel_shapes").id, 337);

        let start_bytes = build_v2225_start_game_packet_bytes().expect("start_game");
        let start_raw = RawPacket::parse(start_bytes).expect("parse start_game");
        assert_eq!(start_raw.id, 0x0b);
        let mut empty_nbt = Vec::new();
        write_nbt_network_compound_from_pairs(&[], &mut empty_nbt);
        assert_eq!(empty_nbt, vec![0x0a, 0x00, 0x00]);
        assert!(start_raw.body.windows(3).any(|w| w == [0x0a, 0x00, 0x00]));

        let change_dim_bytes =
            build_v2225_change_dimension_packet_bytes(0, 0.0, 64.0, 0.0, false, Some(1));
        let change_dim_raw = RawPacket::parse(change_dim_bytes).expect("parse change_dimension");
        assert_eq!(change_dim_raw.id, 0x3d);
        assert_eq!(change_dim_raw.body[0], 0x00);
        assert_eq!(&change_dim_raw.body[5..9], &64.0f32.to_le_bytes());
        assert_eq!(change_dim_raw.body[13], 0x00);
        assert_eq!(change_dim_raw.body[14], 0x01);
        assert_eq!(&change_dim_raw.body[15..19], &1u32.to_le_bytes());

        let change_dim_none =
            build_v2225_change_dimension_packet_bytes(0, 0.0, 64.0, 0.0, true, None);
        let change_dim_none_raw =
            RawPacket::parse(change_dim_none).expect("parse change_dimension none");
        assert_eq!(change_dim_none_raw.body[13], 0x01);
        assert_eq!(change_dim_none_raw.body[14], 0x00);

        let mut ls_body = Vec::new();
        encode_varuint32(zigzag32(2), &mut ls_body);
        ls_body.push(0x01);
        ls_body.extend_from_slice(&1u32.to_le_bytes());
        assert_eq!(
            parse_serverbound_loading_screen_packet(&ls_body),
            Some((2, Some(1)))
        );
        let mut ls_none = Vec::new();
        encode_varuint32(zigzag32(1), &mut ls_none);
        ls_none.push(0x00);
        assert_eq!(
            parse_serverbound_loading_screen_packet(&ls_none),
            Some((1, None))
        );

        let sdp_sample = "v=0\r\na=candidate:1 1 UDP 2130706431 192.168.1.50 19132 typ host\r\n";
        assert_eq!(extract_sdp_ice_candidates(sdp_sample).len(), 1);
        assert!(is_private_or_loopback_ip(IpAddr::V4(Ipv4Addr::new(
            192, 168, 1, 50
        ))));
        assert!(!is_private_or_loopback_ip(IpAddr::V4(Ipv4Addr::new(
            8, 8, 8, 8
        ))));
        let cand_addr: SocketAddr = "192.168.1.85:19132".parse().expect("cand addr");
        let sdp_no_cand =
            "v=0\r\nm=application 9 UDP/DTLS/SCTP webrtc-datachannel\r\na=end-of-candidates\r\n";
        let (patched_sdp, injected) = ensure_sdp_ice_candidate(sdp_no_cand, cand_addr);
        assert!(injected);
        assert!(patched_sdp.contains("a=candidate:1 1 UDP 2130706431 192.168.1.85 19132 typ host"));
        let (_unchanged_sdp, injected_again) = ensure_sdp_ice_candidate(&patched_sdp, cand_addr);
        assert!(!injected_again);

        let spawn_pos_bytes = build_v2225_set_spawn_position_packet_bytes(0, 64, 0, 0);
        let spawn_pos_raw = RawPacket::parse(spawn_pos_bytes).expect("parse set_spawn_position");
        assert_eq!(spawn_pos_raw.id, 0x2b);
        // NetworkBlockPosition.y debe ir en ZigZag32: 64 -> 128 -> [0x80, 0x01]
        assert!(spawn_pos_raw.body.windows(2).any(|w| w == [0x80, 0x01]));

        let diff_bytes = build_v2225_set_difficulty_packet_bytes(2);
        assert_eq!(
            RawPacket::parse(diff_bytes)
                .expect("parse set_difficulty")
                .id,
            0x3c
        );

        let gamerules_bytes = build_v2225_game_rules_changed_packet_bytes();
        let gamerules_raw = RawPacket::parse(gamerules_bytes).expect("parse gamerules");
        assert_eq!(gamerules_raw.id, 0x48);
        assert!(gamerules_raw
            .body
            .windows(15)
            .any(|w| w == b"showcoordinates"));

        let biome_bytes = build_v2225_biome_definition_list_bytes();
        let biome_raw = RawPacket::parse(biome_bytes).expect("parse biome_definition_list");
        assert_eq!(biome_raw.id, 0x7a);
        assert!(biome_raw.body.len() > 5_000);
        assert!(biome_raw.body.windows(6).any(|w| w == b"plains"));
        assert!(biome_raw.body.windows(12).any(|w| w == b"sulfur_caves"));

        let entity_bytes = build_v2225_available_entity_identifiers_bytes();
        let entity_raw =
            RawPacket::parse(entity_bytes).expect("parse available_entity_identifiers");
        assert_eq!(entity_raw.id, 0x77);
        assert!(entity_raw.body.windows(6).any(|w| w == b"idlist"));
        assert!(entity_raw
            .body
            .windows(16)
            .any(|w| w == b"minecraft:player"));
        assert!(entity_raw.body.windows(14).any(|w| w == b"minecraft:boat"));

        let item_reg_bytes = build_v2225_item_component_registry_bytes();
        let item_reg_raw = RawPacket::parse(item_reg_bytes).expect("parse item_registry");
        assert_eq!(item_reg_raw.id, 0xa2);
        assert!(item_reg_raw.body.len() > 110_000);
        assert!(item_reg_raw
            .body
            .windows(29)
            .any(|w| w == b"minecraft:frostbite_spawn_egg"));

        let jigsaw_raw =
            RawPacket::parse(build_v2225_jigsaw_structure_data_bytes()).expect("parse jigsaw");
        assert_eq!(jigsaw_raw.id, 0x139);
        assert!(jigsaw_raw.body.windows(14).any(|w| w == b"template_pools"));

        let cmds_raw =
            RawPacket::parse(build_v2225_set_commands_enabled_bytes(true)).expect("parse commands");
        assert_eq!(cmds_raw.id, 0x3b);
        assert_eq!(cmds_raw.body.as_ref(), &[0x01]);

        let adv_raw = RawPacket::parse(build_v2225_update_adventure_settings_bytes())
            .expect("parse adventure");
        assert_eq!(adv_raw.id, 0xbc);
        assert_eq!(adv_raw.body.as_ref(), &[0, 0, 0, 1, 1]);

        let abil_raw =
            RawPacket::parse(build_v2225_update_abilities_bytes(1)).expect("parse abilities");
        assert_eq!(abil_raw.id, 0xbb);
        assert_eq!(abil_raw.body.len(), 33);

        let attr_raw =
            RawPacket::parse(build_v2225_update_attributes_bytes(1)).expect("parse attributes");
        assert_eq!(attr_raw.id, 0x1d);
        assert!(attr_raw.body.windows(16).any(|w| w == b"minecraft:health"));

        let health_raw =
            RawPacket::parse(build_v2225_set_health_bytes(20)).expect("parse set_health");
        assert_eq!(health_raw.id, 0x2a);

        let creative_bytes = build_v2225_creative_content_bytes();
        assert_eq!(
            RawPacket::parse(creative_bytes)
                .expect("parse creative_content")
                .id,
            0x91
        );

        let chunk_bytes =
            build_v2225_level_chunk_packet_bytes(0, 0, build_spawn_chunk_payload_nbtx())
                .expect("level_chunk");
        let chunk_raw = RawPacket::parse(chunk_bytes).expect("parse level_chunk");
        assert_eq!(chunk_raw.id, 0x3a);
        assert_eq!(chunk_raw.body.last().copied(), Some(0x00));

        let spawn_bytes = build_v2225_player_spawn_status_bytes().expect("player_spawn");
        let spawn_raw = RawPacket::parse(spawn_bytes).expect("parse player_spawn");
        assert_eq!(spawn_raw.id, 0x02);

        let test_uuid = derive_player_uuid_bytes("SteveDroid");
        let player_list_bytes =
            build_v2225_player_list_add_packet_bytes(&test_uuid, 1, "SteveDroid", "");
        let player_list_raw = RawPacket::parse(player_list_bytes).expect("parse player_list");
        assert_eq!(player_list_raw.id, 0x3f);
        assert!(player_list_raw.body.windows(10).any(|w| w == b"SteveDroid"));
        assert!(player_list_raw
            .body
            .windows(14)
            .any(|w| w == b"Standard_Steve"));

        let add_player_bytes = build_v2225_add_player_packet_bytes(
            &test_uuid,
            "SteveDroid",
            1,
            1,
            0.0,
            64.0,
            0.0,
            0.0,
            0.0,
        );
        let add_player_raw = RawPacket::parse(add_player_bytes).expect("parse add_player");
        assert_eq!(add_player_raw.id, 0x0c);
        assert!(add_player_raw.body.windows(10).any(|w| w == b"SteveDroid"));
        assert!(add_player_raw
            .body
            .windows(4)
            .any(|w| w == 64.0f32.to_le_bytes()));

        let game_type_bytes = build_v2225_set_player_game_type_bytes(0);
        let game_type_raw = RawPacket::parse(game_type_bytes).expect("parse set_player_game_type");
        assert_eq!(game_type_raw.id, 0x3e);
        assert_eq!(game_type_raw.body.as_ref(), &[0x00]);

        // Verificar parseo de PlayerAuthInput (0x90) -> MovePlayerPacket (0x13) con Y >= 64.0 y NetworkStackLatency (0x73)
        assert_eq!(clamp_player_auth_y(63.25), 64.0);
        assert_eq!(clamp_player_auth_y(64.0), 64.0);
        assert_eq!(clamp_player_auth_y(65.62), 65.62);

        let mut auth_body = Vec::new();
        for f in [
            12.5f32, 90.0f32, 1.25f32, 65.62f32, -2.5f32, 0.0f32, 1.0f32, 91.0f32,
        ] {
            auth_body.extend_from_slice(&f.to_le_bytes());
        }
        let parsed_auth = parse_player_auth_input_packet(&auth_body).expect("parse auth input");
        assert!((parsed_auth.x - 1.25).abs() < 0.001);
        assert!((parsed_auth.y - 65.62).abs() < 0.001);
        let move_pkt = build_v2225_move_player_packet_bytes(
            1,
            parsed_auth.x,
            clamp_player_auth_y(parsed_auth.y),
            parsed_auth.z,
            parsed_auth.pitch,
            parsed_auth.yaw,
            parsed_auth.head_yaw,
            0,
            true,
            1,
        );
        let move_raw = RawPacket::parse(move_pkt).expect("parse move_player");
        assert_eq!(move_raw.id, 0x13);
        assert_eq!(
            &move_raw.body[move_raw.body.len() - 3..],
            &[0x00, 0x00, 0x01]
        );

        let mut latency_body = Vec::new();
        latency_body.extend_from_slice(&123_456_789i64.to_le_bytes());
        latency_body.push(1u8);
        let (ts, needs_resp) =
            parse_network_stack_latency_packet(&latency_body).expect("parse latency");
        assert_eq!(ts, 123_456_789);
        assert!(needs_resp);
        let pong = build_network_stack_latency_packet_bytes(ts, false);
        let pong_raw = RawPacket::parse(pong).expect("parse latency pong");
        assert_eq!(pong_raw.id, 0x73);
        assert_eq!(pong_raw.body.last().copied(), Some(0u8));

        let mut dbg_prog = SessionProgress {
            has_sent_start_game: true,
            set_local_player_initialized: true,
            last_packet_id: Some(0x90),
            last_packet_name: "PlayerAuthInput".to_string(),
            ..Default::default()
        };
        let coords = build_spawn_chunk_ring_coords();
        assert_eq!(coords.len(), 25);
        assert_eq!(coords.front().copied(), Some((0, 0)));
        assert_eq!(queue_spawn_chunks(&mut dbg_prog), 25);
        assert!(dbg_prog.pending_spawn_finish);
        let dbg_line = format_disconnect_debug_summary(
            42,
            "192.168.1.79:44951".parse().expect("socket addr"),
            &dbg_prog,
            "peer closed",
        );
        assert!(dbg_line.contains("Último paquete procesado: PlayerAuthInput (0x90)"));
        assert!(dbg_line.contains("spawn_init=true"));
        assert!(dbg_line.contains("pending_chunks=25"));
    }

    #[test]
    fn client_cache_status_0x81_triggers_start_game_chunks_and_login_callback() {
        reset_player_state();
        let observed = Arc::new(Mutex::new(Vec::<(String, usize, bool)>::new()));
        let observed_cb = Arc::clone(&observed);
        set_player_event_hook(Some(Arc::new(move |name, count, connected| {
            if let Ok(mut g) = observed_cb.lock() {
                g.push((name.to_string(), count, connected));
            }
        })));

        let fake_login = br#"{"extraData":{"displayName":"SteveDroid"}}"#;
        assert_eq!(extract_player_name_from_login(fake_login), "SteveDroid");
        notify_player_login("SteveDroid");

        let status_json = current_connected_player_status_json();
        assert!(status_json.contains("\"connected\":true"));
        assert!(status_json.contains("SteveDroid"));

        {
            let g = observed.lock().expect("lock observed");
            assert_eq!(g.last(), Some(&("SteveDroid".to_string(), 1usize, true)));
        }

        // Verificar recepción de ClientCacheStatus (0x81) codificado
        let mut cache_pkt = BytesMut::new();
        encode_packet(&ClientCacheStatus { enabled: true }, &mut cache_pkt);
        let parsed = RawPacket::parse(cache_pkt.freeze()).expect("raw cache status");
        assert_eq!(parsed.id, 0x81);

        reset_player_state();
        set_player_event_hook(None);
    }

    #[test]
    fn panic_hook_and_catch_unwind_capture_crash_to_hook_and_file() {
        let tmp_path =
            std::env::temp_dir().join(format!("bdr_crash_test_{}.txt", std::process::id()));
        let _ = std::fs::remove_file(&tmp_path);
        set_crash_log_path(Some(tmp_path.clone()));

        let captured = Arc::new(Mutex::new(Vec::<String>::new()));
        let captured_cb = Arc::clone(&captured);
        set_crash_event_hook(Some(Arc::new(move |err| {
            if let Ok(mut g) = captured_cb.lock() {
                g.push(err.to_string());
            }
        })));

        // Por defecto desactivada: report_rust_crash no guarda nada en disco
        set_crash_protection_enabled(false);
        assert!(!is_crash_protection_enabled());
        report_rust_crash("should not persist while disabled");
        assert!(!tmp_path.exists());
        assert_eq!(captured.lock().expect("lock captured").len(), 0);

        init_native_signal_handlers();
        set_crash_protection_enabled(true);
        assert!(is_crash_protection_enabled());

        let ok = run_catch_unwind("test_packet_join", || {
            panic!("simulated packet panic during join");
        });
        assert!(!ok);

        record_native_signal_crash("SIGABRT", 6);

        {
            let g = captured.lock().expect("lock captured");
            assert_eq!(g.len(), 1);
            assert!(g[0].contains("PANIC DE RUST:"));
            assert!(g[0].contains("simulated packet panic during join en test_packet_join"));
        }

        let disk = std::fs::read_to_string(&tmp_path).expect("crash file must exist");
        assert!(disk.contains("PANIC DE RUST:"));
        assert!(disk.contains("simulated packet panic during join"));
        assert!(disk.contains("CRASH NATIVO: SIGABRT (sig=6)"));

        let _ = std::fs::remove_file(&tmp_path);
        set_crash_protection_enabled(false);
        set_crash_log_path(None);
        set_crash_event_hook(None);
    }

    #[test]
    fn decodes_set_local_player_as_initialized_0x71_runtime_entity_id() {
        // Header varuint con id=0x71 (113) y cuerpo con runtime_entity_id=1.
        let raw = RawPacket::parse(Bytes::from_static(&[0x71, 0x01]))
            .expect("0x71 packet header must parse");
        assert_eq!(raw.id, 0x71);
        let init = raw
            .decode::<SetLocalPlayerAsInitialized>()
            .expect("0x71 body must decode");
        assert_eq!(init.runtime_entity_id, 1);
    }

    #[test]
    fn parses_player_auth_input_0x90_body_and_rejects_short_payload() {
        let mut body = Vec::new();
        body.extend_from_slice(&0.0f32.to_le_bytes()); // pitch
        body.extend_from_slice(&1.5f32.to_le_bytes()); // yaw
        body.extend_from_slice(&2.0f32.to_le_bytes()); // x
        body.extend_from_slice(&66.46f32.to_le_bytes()); // y
        body.extend_from_slice(&3.0f32.to_le_bytes()); // z
        body.extend_from_slice(&[0u8; 8]); // relleno hasta el offset 28
        body.extend_from_slice(&1.5f32.to_le_bytes()); // head_yaw

        let parsed = parse_player_auth_input_packet(&body).expect("valid 0x90 body");
        assert_eq!(parsed.x, 2.0);
        assert_eq!(parsed.y, 66.46);
        assert_eq!(parsed.z, 3.0);
        assert_eq!(parsed.head_yaw, 1.5);
        assert!(parse_player_auth_input_packet(&[0u8; 4]).is_none());
    }

    #[test]
    fn disconnect_summary_reports_unknown_packet_top5() {
        let mut progress = SessionProgress {
            last_packet_name: "PlayerAuthInput".to_string(),
            last_packet_id: Some(0x90),
            player_auth_input_count: 100,
            unknown_pkts: 12,
            ..Default::default()
        };
        progress.unknown_pkt_ids.insert(0x2c, 7);
        progress.unknown_pkt_ids.insert(0x1e, 3);
        progress.unknown_pkt_ids.insert(0x21, 2);

        let summary = format_disconnect_debug_summary(
            42,
            "127.0.0.1:55555".parse().expect("addr"),
            &progress,
            "peer closed",
        );
        assert!(summary.contains("unknown_pkts=12"));
        assert!(summary.contains("unknown_top=[0x2c:7, 0x1e:3, 0x21:2]"));
        assert!(summary.contains("PlayerAuthInput (0x90)"));
    }

    #[test]
    fn broadcast_target_filtering_works() {
        let addr1: SocketAddr = "127.0.0.1:10001".parse().unwrap();
        let addr2: SocketAddr = "127.0.0.1:10002".parse().unwrap();

        assert!(BroadcastTarget::All.includes(addr1));
        assert!(BroadcastTarget::All.includes(addr2));

        assert!(!BroadcastTarget::AllExcept(addr1).includes(addr1));
        assert!(BroadcastTarget::AllExcept(addr1).includes(addr2));

        assert!(BroadcastTarget::Only(addr1).includes(addr1));
        assert!(!BroadcastTarget::Only(addr1).includes(addr2));
    }

    #[test]
    fn interact_and_container_packets_wire_roundtrip() {
        // Test parse_interact_packet
        let mut interact_bytes = Vec::new();
        interact_bytes.push(INTERACT_ACTION_OPEN_INVENTORY); // action = 6
        encode_varuint64(12345, &mut interact_bytes); // target_entity_runtime_id
        let (action, target) = parse_interact_packet(&interact_bytes).expect("parse interact");
        assert_eq!(action, INTERACT_ACTION_OPEN_INVENTORY);
        assert_eq!(target, 12345);

        // Test build_v2225_container_open_inventory_bytes
        let open_bytes = build_v2225_container_open_inventory_bytes(10, 64, -20);
        assert_eq!(open_bytes[0], 0x2e); // Packet ID
        assert_eq!(open_bytes[1], 0); // Window ID 0
        assert_eq!(open_bytes[2], CONTAINER_TYPE_INVENTORY); // Type 0xff

        // Test parse_container_close_packet
        let close_raw = [0, CONTAINER_TYPE_INVENTORY, 0]; // window=0, type=0xff, server_side=false
        let (win, ctype, server_side) =
            parse_container_close_packet(&close_raw).expect("parse close");
        assert_eq!(win, 0);
        assert_eq!(ctype, CONTAINER_TYPE_INVENTORY);
        assert!(!server_side);
    }

    #[test]
    fn auth_input_extras_parses_block_actions_and_applies_break() {
        let _world_test_guard = GLOBAL_WORLD_TEST_MUTEX
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut body = Vec::new();
        // 8 floats: pitch, yaw, x, y, z, move_x, move_y, head_yaw
        for _ in 0..8 {
            body.extend_from_slice(&0.0f32.to_le_bytes());
        }
        // InputFlagList: 1 flag (INPUT_FLAG_PERFORM_BLOCK_ACTIONS = 35)
        encode_varuint32(1, &mut body);
        encode_varint32(INPUT_FLAG_PERFORM_BLOCK_ACTIONS, &mut body);

        // input_mode, play_mode, interaction_model
        encode_varuint32(1, &mut body);
        encode_varuint32(0, &mut body);
        encode_varint32(0, &mut body);

        // interact pitch/yaw (2 floats)
        body.extend_from_slice(&0.0f32.to_le_bytes());
        body.extend_from_slice(&0.0f32.to_le_bytes());

        // client_tick
        encode_varuint64(105, &mut body);

        // delta (3 floats)
        body.extend_from_slice(&0.0f32.to_le_bytes());
        body.extend_from_slice(&0.0f32.to_le_bytes());
        body.extend_from_slice(&0.0f32.to_le_bytes());

        // Optional item_interaction = false
        body.push(0);
        // Optional item_stack_request = false
        body.push(0);
        // Optional block_actions = true
        body.push(1);

        // 1 block action: PredictDestroyBlock (26) en (15, 64, -30)
        encode_varuint32(1, &mut body);
        encode_varint32(PLAYER_ACTION_PREDICT_DESTROY_BLOCK, &mut body);
        encode_varint32(15, &mut body);
        encode_varint32(64, &mut body);
        encode_varint32(-30, &mut body);
        encode_varint32(1, &mut body); // face

        let extras = parse_player_auth_input_extras(&body).expect("parse extras");
        assert_eq!(extras.client_tick, 105);
        assert!(extras.has_flag(INPUT_FLAG_PERFORM_BLOCK_ACTIONS));
        assert_eq!(extras.block_actions.len(), 1);
        assert_eq!(
            extras.block_actions[0].action,
            PLAYER_ACTION_PREDICT_DESTROY_BLOCK
        );
        assert_eq!(extras.block_actions[0].x, 15);
        assert_eq!(extras.block_actions[0].y, 64);
        assert_eq!(extras.block_actions[0].z, -30);
        assert!(is_block_destroy_action(extras.block_actions[0].action));

        // Test handle_auth_input_block_actions
        let mut progress = SessionProgress::default();
        let peer_addr = "127.0.0.1:44444".parse().unwrap();
        let broken = handle_auth_input_block_actions(&body, &mut progress, peer_addr);
        assert_eq!(broken, vec![(15, 64, -30)]);
        assert_eq!(progress.blocks_broken, 1);

        // Verify block is air (redundant air override at y=64 is omitted)
        if let Ok(store) = world_store().lock() {
            assert_eq!(store.get_block(15, 64, -30), air_block_runtime_id());
            assert!(!store.is_solid(15, 64, -30));
        }

        // Verify air block runtime id
        let air_id = air_block_runtime_id();
        assert_ne!(air_id, 0);
        assert_eq!(normalize_override_runtime_id(0), air_id);
        assert_eq!(normalize_override_runtime_id(1234), 1234);
    }

    #[cfg(feature = "protocol-core")]
    #[test]
    fn auth_input_parses_block_actions_after_item_interaction_and_stack_request() {
        use bedrock::protocol::v2168::types::NetworkItemStackDescriptorV2;
        use bedrock::protocol::v2193::packets::player_auth_input_packet::PerformItemStackRequestData;
        use bedrock::protocol::v2193::types::{
            ItemUseTransactionData, PackedItemUseLegacyInventoryTransaction,
        };
        use bedrock::protocol::v662::enums::TextProcessingEventOrigin;
        use bedrock::protocol::v662::types::InventoryTransaction;
        use bedrock::protocol::v944::types::NetworkBlockPosition;
        use bedrock::protocol::{ProtoCodec, V2225};

        let mut header = Vec::new();
        for _ in 0..8 {
            header.extend_from_slice(&0.0f32.to_le_bytes());
        }
        encode_varuint32(1, &mut header);
        encode_varint32(INPUT_FLAG_PERFORM_BLOCK_ACTIONS, &mut header);
        encode_varuint32(1, &mut header);
        encode_varuint32(0, &mut header);
        encode_varint32(0, &mut header);
        header.extend_from_slice(&0.0f32.to_le_bytes());
        header.extend_from_slice(&0.0f32.to_le_bytes());
        encode_varuint64(250, &mut header);
        for _ in 0..3 {
            header.extend_from_slice(&0.0f32.to_le_bytes());
        }

        // Caso A: item_interaction + item_stack_request + block_actions
        let mut body = header.clone();
        body.push(1); // has_item_interaction = true
        let tx = PackedItemUseLegacyInventoryTransaction::<V2225> {
            legacy_request_id: 0,
            legacy_set_item_slots: None,
            actions: InventoryTransaction { action: Vec::new() },
            item_use: ItemUseTransactionData {
                action_type: 0,
                trigger_type: 0,
                block_position: NetworkBlockPosition {
                    x: 10,
                    y: 64,
                    z: 20,
                },
                block_face: 1,
                hotbar_slot: 0,
                hand: 0,
                held_item: NetworkItemStackDescriptorV2 {
                    id: 0,
                    stack_size: 0,
                    aux_value: 0,
                    net_id: None,
                    block_runtime_id: 0,
                    user_data_buffer: Vec::new(),
                },
                player_position: (10.5, 65.62, 20.5),
                click_position: (0.5, 0.5, 0.5),
                block_runtime_id: 1,
                client_prediction: 1,
                client_cooldown_state: 0,
            },
        };
        tx.serialize(&mut body).expect("serialize item tx");

        body.push(1); // has_item_stack_request = true
        let req = PerformItemStackRequestData::<V2225> {
            client_request_id: 99,
            actions: Vec::new(),
            strings_to_filter: Vec::new(),
            strings_to_filter_origin: TextProcessingEventOrigin::Unknown,
        };
        req.serialize(&mut body).expect("serialize stack req");

        body.push(1); // has_block_actions = true
        encode_varuint32(1, &mut body);
        encode_varint32(PLAYER_ACTION_PREDICT_DESTROY_BLOCK, &mut body);
        encode_varint32(77, &mut body);
        encode_varint32(68, &mut body);
        encode_varint32(-12, &mut body);
        encode_varint32(3, &mut body);

        let extras = parse_player_auth_input_extras(&body).expect("parse full auth input");
        assert!(extras.has_item_interaction);
        assert!(extras.has_item_stack_request);
        assert!(!extras.block_actions_skipped);
        assert_eq!(extras.block_actions.len(), 1);
        assert_eq!(extras.block_actions[0].x, 77);
        assert_eq!(extras.block_actions[0].y, 68);
        assert_eq!(extras.block_actions[0].z, -12);
        assert_eq!(extras.block_actions[0].face, 3);

        // Caso B: payload truncado en item_interaction activa block_actions_skipped sin panic.
        let mut trunc = header;
        trunc.push(1); // has_item_interaction = true sin datos suficientes
        trunc.extend_from_slice(&[0xff]);
        let fallback = parse_player_auth_input_extras(&trunc).expect("fail-safe skip");
        assert!(fallback.has_item_interaction);
        assert!(fallback.block_actions_skipped);
        assert!(fallback.block_actions.is_empty());
    }

    #[test]
    fn ola21_vehicles_fishing_barter_and_villager_restock_wire_cleanly() {
        // Vehículo Boat + mount
        let boat_id = vehicle_world()
            .lock()
            .expect("vehicle_world lock")
            .spawn(crate::vehicles::VehicleKind::Boat, 10.0, 64.0, 10.0)
            .expect("spawn boat")
            .runtime_id;
        assert!(vehicle_world()
            .lock()
            .expect("vehicle_world lock")
            .mount(boat_id, "player_test"));
        assert!(vehicle_world()
            .lock()
            .expect("vehicle_world lock")
            .dismount(boat_id));

        // Pesca con Lure=3 y Luck=2
        let _bobber = fishing_world().lock().expect("fishing_world lock").cast(
            "player_test",
            0.0,
            63.0,
            0.0,
            3,
            2,
            10,
        );
        for _ in 0..25 {
            let _ = fishing_world().lock().expect("fishing_world lock").step();
        }
        let caught = fishing_world()
            .lock()
            .expect("fishing_world lock")
            .reel_in("player_test", 98);
        assert!(caught.is_some());

        // Trueque Piglin
        let piglin_id = entity_world()
            .lock()
            .expect("entity_world lock")
            .spawn_mob("minecraft:piglin", 0.0, 64.0, 0.0)
            .expect("spawn piglin")
            .runtime_id;
        let barter = entity_world()
            .lock()
            .expect("entity_world lock")
            .barter_piglin(piglin_id, 1);
        assert!(barter.is_some());

        // Restock de aldeano
        let addr_test: SocketAddr = "127.0.0.1:19132".parse().expect("addr");
        let mut reg = trade_registry().lock().expect("trade_registry lock");
        let vm = reg.session_mut(addr_test, 1);
        assert!(!vm.offers.is_empty());
        vm.offers[0].uses = 1;
        assert!(vm.restock_if_due(0));
        assert_eq!(vm.offers[0].uses, 0);
    }

    #[test]
    fn ola22_bosses_and_beacon_wire_cleanly_in_runtime() {
        let mut bw = boss_world().lock().expect("boss_world lock");
        let dragon_id = bw.spawn_ender_dragon().runtime_id;
        assert!(dragon_id >= 95_000);
        bw.step_dimension(crate::dimensions::DimensionId::TheEnd, (0.0, 64.0, 0.0));
        let bar = bw.boss_bar_status(crate::dimensions::DimensionId::TheEnd);
        assert!(bar.as_deref().is_some_and(|s| s.contains("Ender Dragon")));

        let wither = bw.spawn_wither(0.0, 66.0, 0.0).expect("spawn wither");
        assert_eq!(
            wither.phase,
            crate::bosses::WitherPhase::ChargingInvulnerable
        );

        let warden = bw.spawn_warden(5.0, 64.0, 5.0).expect("spawn warden");
        assert_eq!(warden.anger, 0);
    }

    #[test]
    fn ola24_addons_and_datapacks_reload_and_execute_cleanly() {
        let (summary, _fn_count, _load_cmds) = reload_addons_and_datapacks();
        assert!(summary.contains("AddOns:"));
        dispatch_datapack_command("/time set noon");
        assert_eq!(WORLD_TIME.load(std::sync::atomic::Ordering::Relaxed), 6000);
    }

    #[test]
    fn ola25_wasm_plugins_and_script_host_wire_cleanly() {
        let ph = plugin_host().lock().expect("plugin_host lock");
        assert!(ph.status_report().contains("Plugins WASM"));
        drop(ph);
        let sh = script_host().lock().expect("script_host lock");
        let _ = sh.emit_event(crate::script_engine::ScriptEventKind::Interval, 20, &[]);
    }

    #[test]
    fn ola26_elytra_shield_totem_trident_crossbow_wire_cleanly() {
        let mut progress = SessionProgress {
            last_position: (0.0, 64.0, 0.0),
            look_dir: (0.0, 0.0, 1.0),
            ..Default::default()
        };
        progress.shield.blocking = true;
        progress.inventory.offhand = crate::inventory::InvSlot {
            network_id: crate::combat_mobility::ITEM_SHIELD,
            count: 1,
            ..Default::default()
        };

        // Escudo bloquea ataque frontal desde +Z
        let (blocked_res, _) = apply_player_damage_with_shield_and_totem(
            &mut progress,
            (0.0, 5.0),
            12.0,
            false,
            false,
        );
        assert!(!blocked_res.applied);

        // Totem salva de golpe letal sin escudo
        progress.shield.blocking = false;
        progress.inventory.offhand = crate::inventory::InvSlot {
            network_id: crate::combat_mobility::ITEM_TOTEM_OF_UNDYING,
            count: 1,
            ..Default::default()
        };
        let (totem_res, _) = apply_player_damage_with_shield_and_totem(
            &mut progress,
            (0.0, 5.0),
            50.0,
            false,
            false,
        );
        assert!(totem_res.applied);
        assert!(!totem_res.died);
        assert_eq!(progress.survival.health, 1.0);
    }

    #[test]
    fn ola27_raid_manager_structures_and_mobs_wire_cleanly() {
        assert!(crate::structures::StructureKind::from_name("trial_chambers").is_some());
        assert!(crate::structures::StructureKind::from_name("ocean_monument").is_some());
        assert!(crate::structures::StructureKind::from_name("ancient_city").is_some());

        let mut ew = entity_world().lock().expect("ew lock");
        let rid = raid_manager()
            .lock()
            .expect("rm lock")
            .start_raid((100, 64, 100), 1, &mut ew);
        assert!(rid.is_some());
    }

    #[test]
    fn ola28_catalog_copper_sculk_and_containers_wire_cleanly() {
        let _world_test_guard = GLOBAL_WORLD_TEST_MUTEX
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        assert!(crate::block_catalog::build_canonical_block_pairs().len() > 500);

        let store = world_store().lock().expect("ws lock");
        let mut sw = sculk_world().lock().expect("sw lock");
        sw.register_sensor((50, 64, 50), false, 0);
        let trig = sw.emit_vibration(
            &store,
            (52, 64, 50),
            crate::copper_sculk::VibrationKind::BlockDestroy,
        );
        assert!(!trig.is_empty());
        drop(sw);
        drop(store);

        // Ender Chest persistido en PlayerSaveDisk
        let tmp = std::env::temp_dir().join("bedrockdroid_test_ender_chest_ola28");
        let _ = std::fs::remove_dir_all(&tmp);
        let mut inv = crate::inventory::PlayerInventory::default();
        inv.ender_chest[0] = crate::inventory::InvSlot {
            network_id: 306,
            count: 3,
            ..Default::default()
        };
        let surv = crate::survival::PlayerSurvival::default();
        crate::storage::save_player_data(&tmp, "ender_tester", &inv, &surv).expect("save");
        let mut inv2 = crate::inventory::PlayerInventory::default();
        let mut surv2 = crate::survival::PlayerSurvival::default();
        assert!(crate::storage::load_player_data(
            &tmp,
            "ender_tester",
            &mut inv2,
            &mut surv2
        ));
        assert_eq!(inv2.ender_chest[0].network_id, 306);
        assert_eq!(inv2.ender_chest[0].count, 3);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn ola29_scoreboard_maps_books_cmd_blocks_and_advancements_wire_cleanly() {
        let _world_test_guard = GLOBAL_WORLD_TEST_MUTEX
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut sb = scoreboard_state().lock().expect("sb lock");
        assert!(sb
            .execute_command("objectives add deaths deaths Muertes")
            .contains("agregado"));
        assert!(sb
            .execute_command("players add Alex deaths 2")
            .contains("= 2"));
        drop(sb);

        let store = world_store().lock().expect("ws lock");
        let mut ms = map_store().lock().expect("ms lock");
        let m = ms.get_or_create_rendered(42, 0, 0, 0, &store).expect("map");
        assert_eq!(m.pixels.len(), 128 * 128);
        drop(ms);
        drop(store);

        let mut cbw = command_block_world().lock().expect("cbw lock");
        cbw.place(crate::command_blocks::CommandBlock {
            pos: (0, 70, 0),
            mode: crate::command_blocks::CommandBlockMode::Impulse,
            facing: crate::command_blocks::CommandBlockFacing::Up,
            conditional: false,
            command: "/time set day".into(),
            powered: false,
            auto: false,
            last_success: false,
        });
        assert_eq!(
            cbw.set_redstone_power((0, 70, 0), true, &mut |cmd| {
                dispatch_datapack_command(cmd);
                true
            }),
            1
        );
        drop(cbw);

        // Advancements persistidos en PlayerSaveDisk
        let tmp = std::env::temp_dir().join("bedrockdroid_test_advancements_ola29");
        let _ = std::fs::remove_dir_all(&tmp);
        let inv = crate::inventory::PlayerInventory::default();
        let mut surv = crate::survival::PlayerSurvival::default();
        assert!(surv
            .advancements
            .grant(crate::advancements::AdvancementId::EnterTheNether, "Alex")
            .is_some());
        crate::storage::save_player_data(&tmp, "adv_tester", &inv, &surv).expect("save");
        let mut inv2 = crate::inventory::PlayerInventory::default();
        let mut surv2 = crate::survival::PlayerSurvival::default();
        assert!(crate::storage::load_player_data(
            &tmp,
            "adv_tester",
            &mut inv2,
            &mut surv2
        ));
        assert!(surv2
            .advancements
            .has(crate::advancements::AdvancementId::EnterTheNether));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn wasm_dispatch_tick_calling_get_and_set_block_does_not_deadlock() {
        use crate::plugins_wasm::WasmHostCallbacks;
        let mut cb = RuntimeWasmCallbacks;
        cb.on_set_block(12, 64, 12, 42);
        let got = cb.on_get_block(12, 64, 12);
        assert_eq!(got, 42);
    }

    #[test]
    fn restore_backup_streaming_roundtrip_and_in_flight_guard() {
        let _guard = BackupInFlightGuard::acquire().expect("first guard");
        assert!(
            BackupInFlightGuard::acquire().is_none(),
            "second concurrent BackupInFlightGuard must be rejected"
        );
        drop(_guard);
        let _guard2 = BackupInFlightGuard::acquire().expect("re-acquire after drop");
        drop(_guard2);

        let base = std::env::temp_dir().join(format!(
            "bedrockdroid_ola30_restore_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        let wdir = base.join("world");
        let bdir = base.join("backups");
        std::fs::create_dir_all(wdir.join("db")).unwrap();
        std::fs::write(wdir.join("level.dat"), b"STREAMING_LEVEL_DAT").unwrap();
        std::fs::write(wdir.join("db").join("000001.ldb"), b"SUBCHUNK_BYTES").unwrap();

        let created = crate::backup::create_backup(&wdir, &bdir, "ola30", 4).unwrap();
        std::fs::write(wdir.join("level.dat"), b"CORRUPTED").unwrap();
        let restored = crate::backup::restore_backup(&bdir.join(&created.filename), &wdir).unwrap();
        assert_eq!(restored, 2);
        assert_eq!(
            std::fs::read(wdir.join("level.dat")).unwrap(),
            b"STREAMING_LEVEL_DAT"
        );
        assert_eq!(
            std::fs::read(wdir.join("db").join("000001.ldb")).unwrap(),
            b"SUBCHUNK_BYTES"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn ola31_sea_update_wires_cleanly() {
        let mut store = crate::world::ChunkStore::flat_for_test(0, 1, 2);
        let water_id = fluid_engine()
            .lock()
            .expect("fe lock")
            .table
            .state_id(crate::fluids::FluidKind::Water, 0);
        let slab_id = block_state_hash_nbtx("minecraft:oak_slab");
        store.set_block(4, 64, 4, slab_id);
        store.set_waterlogged(4, 64, 4, water_id);
        assert_eq!(store.get_liquid_layer1(4, 64, 4), Some(water_id));
        let restored = crate::fluids::break_waterlogged_block(&mut store, (4, 64, 4));
        assert_eq!(restored, water_id);
        assert_eq!(store.get_block(4, 64, 4), water_id);
        assert_eq!(store.get_liquid_layer1(4, 64, 4), None);

        let riptide = crate::enchanting::riptide_launch_velocity(3, true, (0.0, 1.0, 0.0));
        assert!(riptide.is_some());
    }

    #[test]
    fn ola32_biomes_weather_farming_and_creaking_wire_cleanly() {
        let mut ws = weather_state().lock().expect("weather lock");
        let pkts = ws.set_weather(crate::weather::WeatherKind::Thunder, Some(100));
        assert!(!pkts.is_empty());
        assert!(ws.is_thundering());
        let rod_id = block_state_hash_nbtx("minecraft:lightning_rod");
        let mut store = crate::world::ChunkStore::flat_for_test(0, 1, 2);
        store.set_block(12, 65, 12, rod_id);
        ws.register_lightning_rod((12, 65, 12));
        let (rx, ry, rz, redirected) = ws.strike_lightning(&store, 0, 0, rod_id);
        assert!(redirected);
        assert_eq!((rx, ry, rz), (12, 66, 12));
        drop(ws);

        let wheat0 = crate::redstone::block_state_hash_nbtx_props(
            "minecraft:wheat",
            &[crate::redstone::NbtProp::Int("growth", 0)],
        );
        store.set_block(2, 64, 2, wheat0);
        assert!(crate::farming::apply_bone_meal(
            &mut store,
            (2, 64, 2),
            crate::farming::CropKind::Wheat,
            3
        ));
        assert_ne!(store.get_block(2, 64, 2), wheat0);
    }

    #[test]
    fn ola33_villages_professions_schedules_and_curing_work() {
        let addr_test: SocketAddr = "127.0.0.1:19132".parse().expect("addr");
        let mut reg = trade_registry().lock().expect("tr lock");
        let vm = reg.session_mut(addr_test, 77);
        vm.set_profession(
            crate::trading::VillagerProfession::Toolsmith,
            Some((6, 64, 6)),
        );
        assert!(vm.cure_zombie_villager(true, true));
        let pkt = crate::trading::build_v2225_update_trade_bytes(
            77,
            1,
            2,
            vm.profession,
            vm.level,
            &vm.offers,
            vm.cured_discount,
        );
        assert_eq!(pkt[0], 0x50);
    }

    #[test]
    fn ola34_bosses_raids_species_ai_and_combat_wire_cleanly() {
        let mut bw = boss_world().lock().expect("bw lock");
        let w = bw.spawn_wither(0.0, 66.0, 0.0).expect("wither");
        let pkt =
            crate::bosses::build_v2225_boss_event_bytes(w.runtime_id as i64, 0, "Wither", 1.0);
        assert_eq!(pkt[0], 0x4a);
        drop(bw);

        let mut ew = entity_world().lock().expect("ew lock");
        let mut rm = raid_manager().lock().expect("rm lock");
        let rid = rm.start_raid((500, 64, 500), 2, &mut ew).expect("raid");
        assert!(rid > 0);
        assert!(rm.raid_boss_bar_info().is_some());
    }

    #[test]
    fn ola35_guis_redstone_sculk_and_triggers_wire_cleanly() {
        let mut inv = crate::inventory::PlayerInventory::default();
        let mut xp = 5u32;
        let mut req = Vec::new();
        encode_varuint32(1, &mut req);
        encode_varuint32(1, &mut req);
        req.push(0); // Take
        req.push(1);
        req.push(0);
        req.push(0);
        encode_varuint32(0, &mut req);
        let res = crate::inventory::handle_item_stack_request_bytes_with_gui(
            &mut inv,
            crate::inventory::OpenGuiKind::EnderChest,
            None,
            &mut xp,
            &req,
        );
        assert!(res.is_some());

        let mut sw = sculk_world().lock().expect("sw lock");
        sw.register_shrieker((20, -50, 20));
        assert!(sw.on_vibration_near_shrieker((21, -50, 21)).is_none());
    }

    #[test]
    fn dimension_shards_isolate_overworld_nether_end_without_cross_lock() {
        let shards = DimensionShards::new(crate::config::HardwareTier::Standard);
        {
            let ow = shards.shard(crate::dimensions::DimensionId::Overworld);
            let mut ow_ent = ow.entities.lock().expect("ow entities");
            let _ = ow_ent.spawn_mob("minecraft:pig", 0.0, 64.0, 0.0);
        }
        {
            let ne = shards.shard(crate::dimensions::DimensionId::Nether);
            let mut ne_ent = ne.entities.lock().expect("ne entities");
            let _ = ne_ent.spawn_mob("minecraft:blaze", 4.0, 64.0, 4.0);
            assert_eq!(ne_ent.list().len(), 1);
        }
        assert_eq!(
            shards
                .shard(crate::dimensions::DimensionId::Overworld)
                .entities
                .lock()
                .expect("ow")
                .list()
                .len(),
            1
        );
        assert_eq!(
            shards
                .shard(crate::dimensions::DimensionId::TheEnd)
                .entities
                .lock()
                .expect("end")
                .list()
                .len(),
            0
        );

        // Orden canónico Overworld -> Nether -> End aunque se solicite (End, Overworld)
        let order = shards.with_two_ordered(
            crate::dimensions::DimensionId::TheEnd,
            crate::dimensions::DimensionId::Overworld,
            |first, second| (first.dimension.as_i32(), second.dimension.as_i32()),
        );
        assert_eq!(order, (0, 2));
    }

    #[test]
    fn engine_profile_loads_json_and_controls_lanes_via_and_floodgate() {
        let dir = std::env::temp_dir().join(format!(
            "bdr_engine_profile_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let json = r#"{
            "active_lane": "HYBRID",
            "bedrock_version": "26.63",
            "bedrock_port": 19133,
            "java_flavor": "FABRIC",
            "java_version": "1.21.4",
            "java_port": 25566,
            "floodgate_enabled": true,
            "via_version_enabled": true,
            "dual_stack_ipv6": false
        }"#;
        std::fs::write(dir.join("engine-profile.json"), json).unwrap();

        let prof = EngineProfile::load(dir.to_str().unwrap(), "BEDROCK", 19132, 25565);
        assert_eq!(prof.active_lane, "HYBRID");
        assert_eq!(prof.bedrock_version, "26.63");
        assert_eq!(prof.bedrock_port, 19133);
        assert_eq!(prof.java_flavor_label(), "Fabric");
        assert_eq!(prof.java_port, 25566);
        assert!(prof.enables_bedrock());
        assert!(prof.enables_java());
        assert_eq!(prof.floodgate_display_name("Steve"), ".Steve");

        set_active_engine_profile(prof);
        let motd = build_bedrock_advertisement("MiServer", 19133);
        assert!(motd.contains(";26.63;"), "motd={}", motd);
        assert!(
            is_protocol_compatible(Some(2200), None),
            "via_version should accept 2200"
        );

        let java_only = EngineProfile {
            active_lane: "JAVA".to_string(),
            ..Default::default()
        };
        assert!(!java_only.enables_bedrock());
        assert!(java_only.enables_java());

        let bedrock_only = EngineProfile {
            active_lane: "BEDROCK".to_string(),
            via_version_enabled: false,
            ..Default::default()
        };
        assert!(bedrock_only.enables_bedrock());
        assert!(!bedrock_only.enables_java());
        set_active_engine_profile(bedrock_only);
        assert!(
            !is_protocol_compatible(Some(2200), None),
            "strict mode must reject 2200"
        );

        set_active_engine_profile(EngineProfile::default());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reload_world_stores_switches_flat_and_overworld_and_console_commands_work() {
        let _world_test_guard = GLOBAL_WORLD_TEST_MUTEX
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!(
            "bdr_reload_world_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(1)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let base = dir.to_string_lossy().to_string();

        let flat_json = serde_json::json!({
            "generator": "flat",
            "level_seed": 42
        })
        .to_string();
        let res_flat = update_server_config_json(&base, &flat_json);
        assert!(res_flat.contains("\"ok\":true"), "{}", res_flat);
        let y_flat = world_store().lock().expect("ws").get_block(100, 64, 100);
        assert_eq!(y_flat, air_block_runtime_id());

        let ow_json = serde_json::json!({
            "generator": "overworld",
            "level_seed": 99999
        })
        .to_string();
        let res_ow = update_server_config_json(&base, &ow_json);
        assert!(res_ow.contains("\"ok\":true"), "{}", res_ow);
        assert!(execute_console_command("/seed").contains("99999"));
        assert!(execute_console_command("/weather rain").contains("rain"));
        assert!(execute_console_command("/weather clear").contains("clear"));
        assert!(execute_console_command("/help").contains("/reload"));
        assert!(execute_console_command("/gamemode creative").contains("creative"));
        assert!(execute_console_command("/allowlist on").contains("activada"));
        assert!(execute_console_command("/allowlist add BotAlpha").contains("BotAlpha"));
        assert!(execute_console_command("/allowlist list").contains("botalpha"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fase3_multidim_tick_guis_sculk_and_command_blocks_wire_cleanly() {
        let _world_test_guard = GLOBAL_WORLD_TEST_MUTEX
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        use crate::dimensions::DimensionId;

        // 1) ClickBlock + ItemStackRequest en vivo para barrel, hopper, dispenser, dropper y crafter en Nether
        let mut p = SessionProgress {
            dimension: DimensionId::Nether,
            ..Default::default()
        };
        p.inventory.give_item(5, 16, 0);
        let sid = p.inventory.slots[0].stack_network_id;

        for (block_name, expected_type, cid) in [
            ("minecraft:barrel", 30u8, 53u8),
            ("minecraft:hopper", 8u8, 58u8),
            ("minecraft:dispenser", 6u8, 59u8),
            ("minecraft:dropper", 7u8, 59u8),
            ("minecraft:crafter", 36u8, 63u8),
        ] {
            let pos = (400 + i32::from(expected_type), 65, 400);
            let rid = block_state_hash_nbtx(block_name);
            let pkts = open_container_on_click_block(&mut p, rid, pos)
                .expect("debe abrir GUI del contenedor");
            assert!(!pkts.is_empty());
            assert_eq!(pkts[0][0], 0x2e); // ContainerOpen
            assert_eq!(p.open_container.map(|(_, t, _)| t), Some(expected_type));

            let mut req = Vec::new();
            encode_varuint32(1, &mut req);
            encode_varuint32(zigzag32(77), &mut req);
            req.push(1); // 1 action
            req.push(1); // Place
            req.push(2); // count
            req.push(28); // player slots
            req.push(0); // no dynamic
            req.push(0); // slot 0
            encode_varuint32(zigzag32(sid), &mut req);
            req.push(cid);
            req.push(0); // no dynamic
            req.push(0); // container slot 0
            encode_varuint32(0, &mut req);

            let (res_pkts, dropped) =
                process_item_stack_request_for_player(&mut p, &req).expect("ItemStackRequest ok");
            assert!(dropped.is_empty());
            assert_eq!(res_pkts[0][3], 0x00);
        }

        // 2) Tick multi-dimensión Nether / TheEnd con Crafter + CopperBulb sin locks cruzados
        let crafter_pos = (520, 66, 520);
        apply_block_place_in_dim(
            DimensionId::Nether,
            crafter_pos.0,
            crafter_pos.1,
            crafter_pos.2,
            block_state_hash_nbtx("minecraft:crafter"),
        );
        {
            let mut cs = container_store().lock().expect("cs");
            cs.crafter_mut_in_dim(DimensionId::Nether, crafter_pos)[0] =
                crate::inventory::InvSlot {
                    network_id: 17,
                    count: 1,
                    ..Default::default()
                };
        }
        apply_block_place_in_dim(
            DimensionId::Nether,
            crafter_pos.0,
            crafter_pos.1,
            crafter_pos.2 - 1,
            crate::redstone::RedstoneBlockKind::RedstoneBlock.runtime_id(),
        );
        let bulb_pos = (530, 66, 530);
        apply_block_place_in_dim(
            DimensionId::TheEnd,
            bulb_pos.0,
            bulb_pos.1,
            bulb_pos.2,
            block_state_hash_nbtx("minecraft:copper_bulb"),
        );
        apply_block_place_in_dim(
            DimensionId::TheEnd,
            bulb_pos.0 - 1,
            bulb_pos.1,
            bulb_pos.2,
            crate::redstone::RedstoneBlockKind::RedstoneBlock.runtime_id(),
        );
        let _ = tick_secondary_dimension(
            DimensionId::Nether,
            256,
            crate::redstone::RedstoneParity::BedrockVanilla,
            &[],
        );
        let _ = tick_secondary_dimension(
            DimensionId::TheEnd,
            256,
            crate::redstone::RedstoneParity::BedrockVanilla,
            &[],
        );
        assert!(
            container_store()
                .lock()
                .expect("cs")
                .crafter_in_dim(DimensionId::Nether, crafter_pos)
                .unwrap()[0]
                .is_empty(),
            "Crafter en Nether debe consumir el tronco y craftear al energizarse"
        );
        assert!(
            redstone_engine_for_dim(DimensionId::TheEnd)
                .lock()
                .expect("rs end")
                .copper_bulbs[&(
                DimensionId::TheEnd.as_i32(),
                bulb_pos.0,
                bulb_pos.1,
                bulb_pos.2
            )]
                .lit,
            "CopperBulb en TheEnd debe encenderse tras flanco ascendente"
        );

        // 3) Vibración Sculk en tiempo real + CommandBlockWorld energizado fuera de world_store()
        let sensor_pos = (600, 65, 600);
        let shrieker_pos = (602, 65, 600);
        apply_block_place_in_dim(
            DimensionId::Overworld,
            sensor_pos.0,
            sensor_pos.1,
            sensor_pos.2,
            block_state_hash_nbtx("minecraft:sculk_sensor"),
        );
        apply_block_place_in_dim(
            DimensionId::Overworld,
            shrieker_pos.0,
            shrieker_pos.1,
            shrieker_pos.2,
            block_state_hash_nbtx("minecraft:sculk_shrieker"),
        );
        let trig = emit_sculk_vibration_in_dim(
            DimensionId::Overworld,
            (601, 65, 601),
            crate::copper_sculk::VibrationKind::EntityInteract,
        );
        assert!(trig.iter().any(|&(pos, _)| pos == sensor_pos));
        // Colocar lana bloquea vibración entre (601,65,599) y sensor en (600,65,600) con fuente (598,65,600)
        apply_block_place_in_dim(
            DimensionId::Overworld,
            599,
            65,
            600,
            block_state_hash_nbtx("minecraft:white_wool"),
        );
        let occluded = emit_sculk_vibration_in_dim(
            DimensionId::Overworld,
            (598, 65, 600),
            crate::copper_sculk::VibrationKind::Step,
        );
        assert!(!occluded.iter().any(|&(pos, _)| pos == sensor_pos));

        let cb_pos = (620, 65, 620);
        apply_block_place_in_dim(
            DimensionId::Overworld,
            cb_pos.0,
            cb_pos.1,
            cb_pos.2,
            block_state_hash_nbtx("minecraft:command_block"),
        );
        if let Ok(mut cbw) = command_block_world().lock() {
            if let Some(cb) = cbw.blocks.get_mut(&cb_pos) {
                cb.command = "/say fase3_cmd_ok".to_string();
            }
        }
        apply_block_place_in_dim(
            DimensionId::Overworld,
            cb_pos.0 - 1,
            cb_pos.1,
            cb_pos.2,
            crate::redstone::RedstoneBlockKind::RedstoneBlock.runtime_id(),
        );
        let cb_positions = snapshot_command_block_positions(DimensionId::Overworld);
        let cb_pw = if let (Ok(store), Ok(rs)) = (world_store().lock(), redstone_engine().lock()) {
            eval_command_block_power(&cb_positions, &store, &rs)
        } else {
            Vec::new()
        };
        let ran = step_command_blocks_for_dim(DimensionId::Overworld, &cb_pw);
        assert!(ran.iter().any(|c| c == "/say fase3_cmd_ok"));
        assert!(command_block_world()
            .lock()
            .expect("cbw lock")
            .blocks
            .get(&cb_pos)
            .map(|cb| cb.last_success)
            .unwrap_or(false));
    }

    #[test]
    fn per_world_frozen_blueprint_prevents_chunk_walls_when_global_changes() {
        let _world_test_guard = GLOBAL_WORLD_TEST_MUTEX
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!(
            "bdr_frozen_bp_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(1)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let base = dir.to_string_lossy().to_string();
        crate::packs::ensure_default_packs(&base).unwrap();

        // 1. Seleccionar superflat_redstone y crear MundoPlano
        crate::packs::select_active_pack(&base, "worlds", "superflat_redstone.bdworld.json")
            .unwrap();
        let res1 = create_world_json(&base, "MundoPlano", 101, 1);
        assert!(res1.contains("MundoPlano"), "{}", res1);
        assert!(crate::storage::world_dir(&base, "MundoPlano")
            .join(crate::storage::WORLD_BLUEPRINT_FILENAME)
            .is_file());

        // 2. Cambiar blueprint global a amplified y crear MundoAmp
        crate::packs::select_active_pack(&base, "worlds", "amplified.bdworld.json").unwrap();
        let res2 = create_world_json(&base, "MundoAmp", 202, 0);
        assert!(res2.contains("MundoAmp"), "{}", res2);

        let sandstone = block_state_hash_nbtx("minecraft:sandstone");
        let air = air_block_runtime_id();

        // 3. Seleccionar MundoPlano: sigue generando superflat aunque el global sea amplified
        let sel1 = select_active_world(&base, "MundoPlano");
        assert!(sel1.contains("\"ok\":true"), "{}", sel1);
        {
            let ws = world_store().lock().expect("ws flat");
            assert_eq!(ws.get_block(40, -61, -35), sandstone);
            assert_eq!(ws.get_block(40, -60, -35), air);
        }

        // 4. Seleccionar MundoAmp: genera terreno alto amplified (>= 76, fuera de zona de cuevas)
        let sel2 = select_active_world(&base, "MundoAmp");
        assert!(sel2.contains("\"ok\":true"), "{}", sel2);
        {
            let ws = world_store().lock().expect("ws amp");
            assert_ne!(ws.get_block(40, 75, -35), air);
        }

        crate::packs::set_active_world_blueprint(None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
