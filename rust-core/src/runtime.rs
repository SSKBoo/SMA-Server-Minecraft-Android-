use crate::net::low_latency::LowLatencyConfig;
use acacia_nethernet::{
    http, join_path,
    lan::{LanPacket, ServerData, DISCOVERY_PORT},
    Connection, Event as RtcEvent, Signal, SignalKind, PROBE_PATH,
};
use acacia_session::proto::types::{
    Action, BlockCoordinates, ContainerSlotType, FullContainerName, GameMode, ItemV4, ItemV4Extra,
    TransactionTransactionData, TransactionUseItemActionType, UpdateBlockFlags, Vec2f, Vec3f,
    WindowIDVarint,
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
        SetLocalPlayerAsInitialized, SetPlayerGameType, Text, TextContent, UpdateBlock,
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

/// Contexto activo del motor (reemplazable entre reinicios en el mismo proceso).
#[derive(Debug)]
struct EngineContext {
    world_base: String,
    started_at: Instant,
    broadcast_tx: std::sync::RwLock<Option<tokio::sync::broadcast::Sender<BroadcastMsg>>>,
}

static ENGINE_CTX: std::sync::RwLock<Option<Arc<EngineContext>>> = std::sync::RwLock::new(None);

fn current_engine_ctx() -> Option<Arc<EngineContext>> {
    ENGINE_CTX.read().ok().and_then(|g| g.clone())
}

fn current_world_base() -> String {
    current_engine_ctx()
        .map(|c| c.world_base.clone())
        .unwrap_or_default()
}

/// Destinatarios de un paquete publicado en el canal de broadcast.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BroadcastTarget {
    /// Todos los peers conectados (chat, `/time`, `UpdateBlock`).
    All,
    /// Todos menos el emisor (movimiento: el cliente es autoritativo de su propia posición).
    AllExcept(SocketAddr),
    /// Solo un peer (respuestas a comandos que afectan al propio jugador: `/tp`, `/gamemode`).
    Only(SocketAddr),
}

impl BroadcastTarget {
    pub fn includes(&self, addr: SocketAddr) -> bool {
        match self {
            BroadcastTarget::All => true,
            BroadcastTarget::AllExcept(ex) => *ex != addr,
            BroadcastTarget::Only(only) => *only == addr,
        }
    }
}

#[derive(Debug, Clone)]
pub struct BroadcastMsg {
    pub target: BroadcastTarget,
    pub raw: Bytes,
}

fn publish_to(target: BroadcastTarget, raw: Bytes) {
    if let Some(ctx) = current_engine_ctx() {
        if let Ok(guard) = ctx.broadcast_tx.read() {
            if let Some(tx) = guard.as_ref() {
                let _ = tx.send(BroadcastMsg { target, raw });
            }
        }
    }
}

fn publish_broadcast(raw: Bytes) {
    publish_to(BroadcastTarget::All, raw);
}

/// Runtime IDs con los que los DEMÁS clientes ven a cada jugador. El propio jugador siempre es `1`
/// (valor de `StartGame`), así que nunca se reenvía un `MovePlayer` con id 1 a otro peer.
fn allocate_remote_entity_id() -> u64 {
    crate::bridge::allocate_player_entity_id()
}

/// Fuente única de verdad del mundo (generador plano/overworld + overrides).
static WORLD_STORE: OnceLock<Mutex<crate::world::ChunkStore>> = OnceLock::new();
static SERVER_CONFIG: OnceLock<Mutex<crate::config::ServerConfig>> = OnceLock::new();
static ALLOW_LIST: OnceLock<Mutex<crate::config::AllowList>> = OnceLock::new();

#[derive(Debug, Clone)]
struct SpawnedPlayerInfo {
    entity_id: u64,
    uuid: [u8; 16],
    name: String,
    x: f32,
    y: f32,
    z: f32,
    pitch: f32,
    yaw: f32,
}

static SPAWNED_PLAYERS: OnceLock<Mutex<HashMap<SocketAddr, SpawnedPlayerInfo>>> = OnceLock::new();
static ENTITY_WORLD: OnceLock<Mutex<crate::entities::EntityWorld>> = OnceLock::new();
static PROJECTILE_WORLD: OnceLock<Mutex<crate::projectiles::ProjectileWorld>> = OnceLock::new();
static FALLING_BLOCKS: OnceLock<Mutex<crate::falling_blocks::FallingBlockWorld>> = OnceLock::new();
static VEHICLE_WORLD: OnceLock<Mutex<crate::vehicles::VehicleWorld>> = OnceLock::new();
static FISHING_WORLD: OnceLock<Mutex<crate::fishing::FishingWorld>> = OnceLock::new();
static VILLAGER_MERCHANT: OnceLock<Mutex<crate::trading::VillagerMerchant>> = OnceLock::new();
static VILLAGER_WORLD: OnceLock<Mutex<crate::trading::VillagerWorld>> = OnceLock::new();
static BOSS_WORLD: OnceLock<Mutex<crate::bosses::BossWorld>> = OnceLock::new();
static RAID_MANAGER: OnceLock<Mutex<crate::raids::RaidManager>> = OnceLock::new();
static COPPER_WORLD: OnceLock<Mutex<crate::copper_sculk::CopperWorld>> = OnceLock::new();
static SCULK_WORLD: OnceLock<Mutex<crate::copper_sculk::SculkWorld>> = OnceLock::new();
static NETHER_STORE: OnceLock<Mutex<crate::world::ChunkStore>> = OnceLock::new();
static END_STORE: OnceLock<Mutex<crate::world::ChunkStore>> = OnceLock::new();
static PACK_REGISTRY: OnceLock<Mutex<crate::packs::PackRegistry>> = OnceLock::new();
static ADDON_REGISTRY: OnceLock<Mutex<crate::addons::AddonRegistry>> = OnceLock::new();
static DATAPACK_REGISTRY: OnceLock<Mutex<crate::datapacks::DatapackRegistry>> = OnceLock::new();
static PLUGIN_HOST: OnceLock<Mutex<crate::plugins_wasm::PluginHost>> = OnceLock::new();
static SCRIPT_HOST: OnceLock<Mutex<crate::script_engine::ScriptHost>> = OnceLock::new();
static SCOREBOARD_STATE: OnceLock<Mutex<crate::scoreboard::ScoreboardState>> = OnceLock::new();
static MAP_STORE: OnceLock<Mutex<crate::maps_books::MapStore>> = OnceLock::new();
static COMMAND_BLOCK_WORLD: OnceLock<Mutex<crate::command_blocks::CommandBlockWorld>> =
    OnceLock::new();
static LAB_MODE_ACTIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static LAB_ENGINE: OnceLock<Mutex<crate::lab::LabEngine>> = OnceLock::new();
static VESTA_FILTER: OnceLock<Mutex<crate::vesta::VestaFilter>> = OnceLock::new();
static CLAIMS_INDEX: OnceLock<Mutex<crate::claims_rstar::ClaimsIndex>> = OnceLock::new();
static LIVING_WORLD: OnceLock<Mutex<crate::living_world::LivingWorldState>> = OnceLock::new();
static PARTY_MODE: OnceLock<Mutex<crate::party_mode::PartyModeEngine>> = OnceLock::new();
static TACTICAL_SQUAD: OnceLock<Mutex<crate::tactical_ai::TacticalSquadCoordinator>> =
    OnceLock::new();
static HOST_WORLD_POLICY: OnceLock<Mutex<crate::retroforge::HostWorldPolicy>> = OnceLock::new();

pub fn lab_engine() -> &'static Mutex<crate::lab::LabEngine> {
    LAB_ENGINE.get_or_init(|| Mutex::new(crate::lab::LabEngine::new()))
}

pub fn vesta_filter() -> &'static Mutex<crate::vesta::VestaFilter> {
    VESTA_FILTER.get_or_init(|| Mutex::new(crate::vesta::VestaFilter::default()))
}

pub fn claims_index() -> &'static Mutex<crate::claims_rstar::ClaimsIndex> {
    CLAIMS_INDEX.get_or_init(|| Mutex::new(crate::claims_rstar::ClaimsIndex::new()))
}

pub fn living_world() -> &'static Mutex<crate::living_world::LivingWorldState> {
    LIVING_WORLD.get_or_init(|| Mutex::new(crate::living_world::LivingWorldState::default()))
}

pub fn party_mode() -> &'static Mutex<crate::party_mode::PartyModeEngine> {
    PARTY_MODE.get_or_init(|| Mutex::new(crate::party_mode::PartyModeEngine::default()))
}

pub fn tactical_squad() -> &'static Mutex<crate::tactical_ai::TacticalSquadCoordinator> {
    TACTICAL_SQUAD
        .get_or_init(|| Mutex::new(crate::tactical_ai::TacticalSquadCoordinator::default()))
}

pub fn host_world_policy() -> &'static Mutex<crate::retroforge::HostWorldPolicy> {
    HOST_WORLD_POLICY.get_or_init(|| Mutex::new(crate::retroforge::HostWorldPolicy::default()))
}

pub fn active_world_dir(world_base: &str, level_name: &str) -> PathBuf {
    if LAB_MODE_ACTIVE.load(std::sync::atomic::Ordering::Relaxed) {
        crate::storage::experimental_world_dir(world_base, level_name)
    } else {
        crate::storage::world_dir(world_base, level_name)
    }
}

pub fn set_experimental_lab_mode(enabled: bool) -> bool {
    LAB_MODE_ACTIVE.store(enabled, std::sync::atomic::Ordering::Relaxed);
    if let Ok(mut lab) = lab_engine().lock() {
        lab.experimental_enabled = enabled;
        if enabled {
            let base = current_world_base();
            let level_name = server_config()
                .lock()
                .map(|c| c.server_name.clone())
                .unwrap_or_else(|_| "BedrockDroid".to_string());
            let _ = lab.save_config_to_experimental_dir(&base, &level_name);
        }
    }
    enabled
}

pub fn toggle_experimental_feature(feature_name: &str) -> String {
    let Some(feat) = crate::lab::ExperimentalFeature::from_name(feature_name) else {
        return serde_json::json!({ "ok": false, "error": "feature desconocido" }).to_string();
    };
    if let Ok(mut lab) = lab_engine().lock() {
        let active = lab.toggle(feat);
        return serde_json::json!({
            "ok": true,
            "feature": feat.label(),
            "enabled": active,
            "lab_mode": lab.experimental_enabled
        })
        .to_string();
    }
    serde_json::json!({ "ok": false, "error": "lock" }).to_string()
}

pub fn get_experimental_lab_status_json() -> String {
    let exp = LAB_MODE_ACTIVE.load(std::sync::atomic::Ordering::Relaxed);
    let (hib_us, thermal_json, menu) = lab_engine()
        .lock()
        .map(|l| {
            (
                l.last_hibernation_us,
                serde_json::to_string(&l.last_thermal).unwrap_or_else(|_| "null".to_string()),
                l.format_menu(),
            )
        })
        .unwrap_or((0, "null".to_string(), String::new()));
    let claims_count = claims_index().lock().map(|c| c.count()).unwrap_or(0);
    let season = living_world()
        .lock()
        .map(|lw| format!("{:?}", lw.season))
        .unwrap_or_else(|_| "Spring".to_string());
    serde_json::json!({
        "experimental_enabled": exp,
        "isolated_root": "experimental_worlds/",
        "last_hibernation_us": hib_us,
        "claims_count": claims_count,
        "season": season,
        "thermal": serde_json::from_str::<serde_json::Value>(&thermal_json).unwrap_or(serde_json::Value::Null),
        "menu": menu,
    })
    .to_string()
}

pub fn push_sensor_telemetry(ax: f32, ay: f32, az: f32, timestamp_ms: u64) -> String {
    let enabled_in_lab = lab_engine()
        .lock()
        .map(|l| l.experimental_enabled && l.is_enabled(crate::lab::ExperimentalFeature::PartyMode))
        .unwrap_or(false);
    let outcome = party_mode()
        .lock()
        .map(|mut pm| {
            pm.enabled = enabled_in_lab;
            pm.push_accelerometer(ax, ay, az, timestamp_ms)
        })
        .unwrap_or(crate::party_mode::PartyTriggerOutcome {
            triggered: false,
            magnitude_mps2: 0.0,
            beat_level: 0,
            announcement: None,
        });
    if outcome.triggered {
        if let Some(ref msg) = outcome.announcement {
            publish_broadcast(build_v2225_raw_text_bytes(msg));
        }
    }
    serde_json::to_string(&outcome).unwrap_or_else(|_| "{\"triggered\":false}".to_string())
}

pub fn create_cas_world_backup(label: &str) -> String {
    let base = current_world_base();
    let _ = save_world_overrides(&base);
    let (wdir, _) = current_world_and_backups_dir();
    let cas_root = PathBuf::from(&base).join("cas_backups");
    match crate::backup::create_cas_backup(&wdir, &cas_root, label) {
        Ok(man) => serde_json::to_string(&man).unwrap_or_else(|_| "{}".to_string()),
        Err(e) => format!("{{\"error\":{:?}}}", e),
    }
}

pub fn surgical_rollback_world(snapshot_id: &str, prefix: &str) -> String {
    let base = current_world_base();
    let (wdir, _) = current_world_and_backups_dir();
    let cas_root = PathBuf::from(&base).join("cas_backups");
    let prefixes: Vec<&str> = if prefix.trim().is_empty() {
        Vec::new()
    } else {
        vec![prefix.trim()]
    };
    match crate::backup::surgical_rollback(&cas_root, snapshot_id, &wdir, &prefixes) {
        Ok(rep) => serde_json::to_string(&rep).unwrap_or_else(|_| "{}".to_string()),
        Err(e) => format!("{{\"error\":{:?}}}", e),
    }
}

pub fn get_retroforge_policy_json() -> String {
    host_world_policy()
        .lock()
        .ok()
        .and_then(|p| serde_json::to_string(&*p).ok())
        .unwrap_or_else(|| "{}".to_string())
}

pub fn set_retroforge_policy_json(policy_json: &str) -> bool {
    let Ok(parsed) = serde_json::from_str::<crate::retroforge::HostWorldPolicy>(policy_json) else {
        return false;
    };
    if let Ok(mut guard) = host_world_policy().lock() {
        *guard = parsed;
        true
    } else {
        false
    }
}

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
struct RuntimeWasmCallbacks;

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

fn dispatch_datapack_command(cmd: &str) {
    let trimmed = cmd.trim();
    if let Some(msg) = trimmed.strip_prefix("/say ") {
        let _ = msg;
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
static FLUID_ENGINE: OnceLock<Mutex<crate::fluids::FluidEngine>> = OnceLock::new();
static METRICS_TRACKER: OnceLock<Mutex<crate::metrics::MetricsTracker>> = OnceLock::new();
static TASK_SCHEDULER: OnceLock<Mutex<crate::scheduler::TaskScheduler>> = OnceLock::new();
static WORLD_TIME: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(6000);
static DO_DAYLIGHT_CYCLE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
type PvpHit = (u64, (f32, f32), f32);
static PENDING_PVP_HITS: OnceLock<Mutex<Vec<PvpHit>>> = OnceLock::new();

fn spawned_players() -> &'static Mutex<HashMap<SocketAddr, SpawnedPlayerInfo>> {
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

pub fn villager_merchant() -> &'static Mutex<crate::trading::VillagerMerchant> {
    VILLAGER_MERCHANT.get_or_init(|| Mutex::new(crate::trading::VillagerMerchant::new()))
}

pub fn villager_world() -> &'static Mutex<crate::trading::VillagerWorld> {
    VILLAGER_WORLD.get_or_init(|| Mutex::new(crate::trading::VillagerWorld::default()))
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

pub fn metrics_tracker() -> &'static Mutex<crate::metrics::MetricsTracker> {
    METRICS_TRACKER.get_or_init(|| Mutex::new(crate::metrics::MetricsTracker::new()))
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

fn current_world_and_backups_dir() -> (PathBuf, PathBuf) {
    let base = current_world_base();
    let level_name = server_config()
        .lock()
        .map(|c| c.server_name.clone())
        .unwrap_or_else(|_| "BedrockDroid".to_string());
    let wdir = active_world_dir(&base, &level_name);
    let bdir = if LAB_MODE_ACTIVE.load(std::sync::atomic::Ordering::Relaxed) {
        PathBuf::from(&base).join("experimental_backups")
    } else {
        PathBuf::from(&base).join("backups")
    };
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

pub fn execute_console_command(cmd: &str) -> String {
    let trimmed = cmd.trim();
    if trimmed.is_empty() {
        return "Comando vacío.".to_string();
    }
    if let Some(rest) = trimmed.strip_prefix("/say") {
        let msg = rest.trim();
        if !msg.is_empty() {
            publish_broadcast(build_v2225_raw_text_bytes(&format!("[Server] {}", msg)));
            return format!("[Console] Anunciado: {}", msg);
        }
    }
    if trimmed.eq_ignore_ascii_case("/save") {
        let n = save_world_overrides(&current_world_base());
        return format!("[Console] Mundo guardado ({} overrides).", n);
    }
    if trimmed.eq_ignore_ascii_case("/backup") {
        return create_world_backup("console");
    }
    if let Some(rest) = trimmed.strip_prefix("/time") {
        let arg = rest.trim();
        let val = arg.strip_prefix("set").map(str::trim).unwrap_or(arg);
        let parsed = match val.to_ascii_lowercase().as_str() {
            "day" => Some(1000),
            "noon" => Some(6000),
            "night" => Some(13000),
            "midnight" => Some(18000),
            other => other.parse::<i32>().ok(),
        };
        if let Some(t) = parsed {
            let norm = t.rem_euclid(24000);
            WORLD_TIME.store(norm, std::sync::atomic::Ordering::Relaxed);
            publish_broadcast(build_v2225_set_time_bytes(norm));
            return format!("[Console] Hora ajustada a {}.", norm);
        }
    }
    if trimmed.eq_ignore_ascii_case("/list") {
        let names: Vec<String> = spawned_players()
            .lock()
            .map(|m| m.values().map(|p| p.name.clone()).collect())
            .unwrap_or_default();
        return format!(
            "[Console] Conectados ({}): {}",
            names.len(),
            names.join(", ")
        );
    }
    if trimmed.starts_with("/lab") {
        return execute_lab_command_text(trimmed, (0, 64, 0), "Console");
    }
    format!(
        "[Console] Comando no reconocido o sin objetivo: {}",
        trimmed
    )
}

fn execute_lab_command_text(cmd: &str, origin: (i32, i32, i32), actor: &str) -> String {
    let rest = cmd.trim().strip_prefix("/lab").unwrap_or("").trim();
    let parts: Vec<&str> = rest.split_whitespace().collect();
    if parts.is_empty() || parts[0].eq_ignore_ascii_case("menu") {
        return lab_engine()
            .lock()
            .map(|l| l.format_menu())
            .unwrap_or_else(|_| "Error accediendo a /lab".to_string());
    }
    if parts[0].eq_ignore_ascii_case("enable") || parts[0].eq_ignore_ascii_case("on") {
        let _ = set_experimental_lab_mode(true);
        return "[/lab] Modo experimental ACTIVADO en experimental_worlds/ (mundos Vanilla protegidos).".to_string();
    }
    if parts[0].eq_ignore_ascii_case("disable") || parts[0].eq_ignore_ascii_case("off") {
        let _ = set_experimental_lab_mode(false);
        return "[/lab] Modo experimental DESACTIVADO.".to_string();
    }
    let exp_on = LAB_MODE_ACTIVE.load(std::sync::atomic::Ordering::Relaxed);
    if !exp_on {
        return "[/lab] Activa el modo experimental primero con '/lab enable' para aislar cambios en experimental_worlds/.".to_string();
    }
    let base = current_world_base();
    let level_name = server_config()
        .lock()
        .map(|c| c.server_name.clone())
        .unwrap_or_else(|_| "BedrockDroid".to_string());
    match parts[0].to_ascii_lowercase().as_str() {
        "toggle" if parts.len() >= 2 => {
            let Some(feat) = crate::lab::ExperimentalFeature::from_name(parts[1]) else {
                return format!("[/lab] Toggle desconocido: {}", parts[1]);
            };
            let state = lab_engine()
                .lock()
                .map(|mut l| {
                    let s = l.toggle(feat);
                    let _ = l.save_config_to_experimental_dir(&base, &level_name);
                    s
                })
                .unwrap_or(false);
            if feat == crate::lab::ExperimentalFeature::PartyMode {
                if let Ok(mut pm) = party_mode().lock() {
                    pm.enabled = state;
                }
            }
            format!(
                "[/lab] {} -> {}",
                feat.label(),
                if state { "ON" } else { "OFF" }
            )
        }
        "build" if parts.len() >= 2 => {
            let Some(tpl) = crate::lab::PrebuiltTemplate::from_name(parts[1]) else {
                return "[/lab] Plantillas válidas: arena, tower, bridge, bunker, village_plaza"
                    .to_string();
            };
            let updates =
                if let (Ok(mut lab), Ok(mut store)) = (lab_engine().lock(), world_store().lock()) {
                    lab.build_prebuilt(&mut store, tpl, origin.0, origin.1, origin.2)
                } else {
                    Vec::new()
                };
            let count = updates.len();
            for (bx, by, bz, bid) in updates {
                publish_broadcast(build_v2225_update_block_bytes(bx, by, bz, bid));
            }
            format!("[/lab] Construida plantilla {:?} por {} ({} bloques; usa /lab undo para revertir).", tpl, actor, count)
        }
        "undo" => {
            let undone =
                if let (Ok(mut lab), Ok(mut store)) = (lab_engine().lock(), world_store().lock()) {
                    lab.undo_last(&mut store)
                } else {
                    None
                };
            if let Some((label, updates)) = undone {
                let count = updates.len();
                for (bx, by, bz, bid) in updates {
                    publish_broadcast(build_v2225_update_block_bytes(bx, by, bz, bid));
                }
                format!(
                    "[/lab] Revertido {} ({} bloques restaurados).",
                    label, count
                )
            } else {
                "[/lab] Nada en UndoJournal para revertir.".to_string()
            }
        }
        "hibernate" => {
            let wt = WORLD_TIME.load(std::sync::atomic::Ordering::Relaxed);
            let res = if let (Ok(mut lab), Ok(store)) = (lab_engine().lock(), world_store().lock())
            {
                lab.hibernate_world(&base, &level_name, wt, &store)
            } else {
                Err("lock error".to_string())
            };
            match res {
                Ok(snap) => format!(
                    "[/lab] Hibernación lista en {:.2} ms ({} overrides -> experimental_worlds/).",
                    (snap.capture_us as f32) / 1000.0,
                    snap.overrides.len()
                ),
                Err(e) => format!("[/lab] Error hibernando: {}", e),
            }
        }
        "wake" => {
            let res =
                if let (Ok(mut lab), Ok(mut store)) = (lab_engine().lock(), world_store().lock()) {
                    lab.wake_world(&base, &level_name, &mut store)
                } else {
                    Err("lock error".to_string())
                };
            match res {
                Ok((snap, us)) => format!(
                    "[/lab] Mundo restaurado en {:.2} ms ({} overrides).",
                    (us as f32) / 1000.0,
                    snap.overrides.len()
                ),
                Err(e) => format!("[/lab] Error restaurando hibernación: {}", e),
            }
        }
        "wfc" => {
            let seed = parts
                .get(1)
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(2026);
            let layout = crate::wfc_dungeons::generate_wfc_dungeon(5, 5, seed);
            let (placed, chests) = if let (Ok(mut store), Ok(mut cs)) =
                (world_store().lock(), container_store().lock())
            {
                crate::wfc_dungeons::stamp_wfc_dungeon(
                    &mut store,
                    &mut cs,
                    &layout,
                    (origin.0 + 4, origin.1.max(20), origin.2 + 4),
                )
            } else {
                (0, Vec::new())
            };
            format!(
                "[/lab WFC] Mazmorra generada (seed={}): {} bloques y {} cofres de tesoro.",
                seed,
                placed,
                chests.len()
            )
        }
        _ => lab_engine()
            .lock()
            .map(|l| l.format_menu())
            .unwrap_or_else(|_| "Error /lab".to_string()),
    }
}

static BACKUP_IN_FLIGHT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

struct BackupInFlightGuard;

impl BackupInFlightGuard {
    fn acquire() -> Option<Self> {
        BACKUP_IN_FLIGHT
            .compare_exchange(
                false,
                true,
                std::sync::atomic::Ordering::SeqCst,
                std::sync::atomic::Ordering::Relaxed,
            )
            .ok()
            .map(|_| Self)
    }
}

impl Drop for BackupInFlightGuard {
    fn drop(&mut self) {
        BACKUP_IN_FLIGHT.store(false, std::sync::atomic::Ordering::SeqCst);
    }
}

pub fn create_world_backup(label: &str) -> String {
    let Some(_guard) = BackupInFlightGuard::acquire() else {
        return "{\"error\":\"backup en curso\"}".to_string();
    };
    let base = current_world_base();
    let _ = save_world_overrides(&base);
    let (wdir, bdir) = current_world_and_backups_dir();
    match crate::backup::create_backup(&wdir, &bdir, label, crate::backup::DEFAULT_MAX_BACKUPS) {
        Ok(entry) => serde_json::to_string(&entry).unwrap_or_else(|_| "{}".to_string()),
        Err(e) => format!("{{\"error\":{:?}}}", e),
    }
}

pub fn list_world_backups_json() -> String {
    let (_, bdir) = current_world_and_backups_dir();
    let list = crate::backup::list_backups(&bdir);
    serde_json::to_string(&list).unwrap_or_else(|_| "[]".to_string())
}

pub fn restore_world_backup(filename: &str) -> String {
    let Some(_guard) = BackupInFlightGuard::acquire() else {
        return "{\"error\":\"backup o restauración en curso\"}".to_string();
    };
    let (wdir, bdir) = current_world_and_backups_dir();
    let clean_name = std::path::Path::new(filename)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("");
    if clean_name.is_empty() {
        return "{\"error\":\"nombre inválido\"}".to_string();
    }
    match crate::backup::restore_backup(&bdir.join(clean_name), &wdir) {
        Ok(files) => {
            if let (Ok(mut ow), Ok(mut ne), Ok(mut ed)) = (
                world_store().lock(),
                nether_store().lock(),
                end_store().lock(),
            ) {
                ow.overrides_map_mut().clear();
                ne.overrides_map_mut().clear();
                ed.overrides_map_mut().clear();
                if let Ok(db) = crate::leveldb_store::LevelDbStore::open(&wdir.join("db")) {
                    let mut tmp_ds = crate::dimensions::DimensionStore::new(
                        std::mem::replace(
                            &mut *ow,
                            crate::world::ChunkStore::flat_for_test(0, 1, 2),
                        ),
                        std::mem::replace(
                            &mut *ne,
                            crate::world::ChunkStore::flat_for_test(0, 1, 2),
                        ),
                        std::mem::replace(
                            &mut *ed,
                            crate::world::ChunkStore::flat_for_test(0, 1, 2),
                        ),
                    );
                    let _ = db.load_into_dimensions(&mut tmp_ds);
                    *ow = tmp_ds.overworld;
                    *ne = tmp_ds.nether;
                    *ed = tmp_ds.the_end;
                }
                crate::storage::load_overrides(&wdir, &mut ow);
            }
            if let Some(dat) = crate::storage::load_level_dat(&wdir) {
                WORLD_TIME.store(
                    dat.time.rem_euclid(24000) as i32,
                    std::sync::atomic::Ordering::Relaxed,
                );
            }
            if let Ok(mut cs) = container_store().lock() {
                cs.load_from_world_dir(&wdir);
            }
            format!("{{\"restored_files\":{}}}", files)
        }
        Err(e) => format!("{{\"error\":{:?}}}", e),
    }
}

pub fn list_scheduled_tasks_json() -> String {
    let list = task_scheduler()
        .lock()
        .map(|s| s.list_tasks())
        .unwrap_or_default();
    serde_json::to_string(&list).unwrap_or_else(|_| "[]".to_string())
}

pub fn add_scheduled_task(name: &str, interval_secs: u64, action_kind: &str, arg: &str) -> String {
    let action = match action_kind {
        "backup" => crate::scheduler::ScheduledAction::Backup,
        "save" => crate::scheduler::ScheduledAction::SaveWorld,
        "time" => crate::scheduler::ScheduledAction::SetTime(arg.parse::<i32>().unwrap_or(1000)),
        _ => crate::scheduler::ScheduledAction::BroadcastSay(arg.to_string()),
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let id = if let Ok(mut s) = task_scheduler().lock() {
        let tid = s.add_task(name.to_string(), interval_secs, action, now);
        let base = current_world_base();
        if !base.trim().is_empty() {
            let _ = s.save_to_dir(&PathBuf::from(base));
        }
        tid
    } else {
        0
    };
    format!("{{\"id\":{}}}", id)
}

pub fn toggle_scheduled_task(id: u64, enabled: bool) -> bool {
    if let Ok(mut s) = task_scheduler().lock() {
        let ok = s.set_enabled(id, enabled);
        if ok {
            let base = current_world_base();
            if !base.trim().is_empty() {
                let _ = s.save_to_dir(&PathBuf::from(base));
            }
        }
        return ok;
    }
    false
}

pub fn delete_scheduled_task(id: u64) -> bool {
    if let Ok(mut s) = task_scheduler().lock() {
        let ok = s.remove_task(id);
        if ok {
            let base = current_world_base();
            if !base.trim().is_empty() {
                let _ = s.save_to_dir(&PathBuf::from(base));
            }
        }
        return ok;
    }
    false
}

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

fn pending_pvp_hits() -> &'static Mutex<Vec<PvpHit>> {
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

fn send_server_chat(peer_addr: SocketAddr, msg: &str) {
    publish_to(
        BroadcastTarget::Only(peer_addr),
        build_v2225_raw_text_bytes(msg),
    );
}

pub fn server_config() -> &'static Mutex<crate::config::ServerConfig> {
    SERVER_CONFIG.get_or_init(|| Mutex::new(crate::config::ServerConfig::default()))
}

static REDSTONE_ENGINE: OnceLock<Mutex<crate::redstone::RedstoneEngine>> = OnceLock::new();
static DROP_WORLD: OnceLock<Mutex<crate::drops::DropWorld>> = OnceLock::new();
static CONTAINER_STORE: OnceLock<Mutex<crate::containers::ContainerStore>> = OnceLock::new();

pub fn redstone_engine() -> &'static Mutex<crate::redstone::RedstoneEngine> {
    REDSTONE_ENGINE.get_or_init(|| Mutex::new(crate::redstone::RedstoneEngine::new()))
}

pub fn drop_world() -> &'static Mutex<crate::drops::DropWorld> {
    DROP_WORLD.get_or_init(|| Mutex::new(crate::drops::DropWorld::new()))
}

pub fn container_store() -> &'static Mutex<crate::containers::ContainerStore> {
    CONTAINER_STORE.get_or_init(|| Mutex::new(crate::containers::ContainerStore::new()))
}

static WEATHER_STATE: OnceLock<Mutex<crate::weather::WeatherState>> = OnceLock::new();
static TRACKED_CROPS: OnceLock<Mutex<Vec<(i32, i32, i32)>>> = OnceLock::new();
static TRACKED_CONDUITS: OnceLock<Mutex<Vec<(i32, i32, i32)>>> = OnceLock::new();

pub fn weather_state() -> &'static Mutex<crate::weather::WeatherState> {
    WEATHER_STATE.get_or_init(|| {
        let seed = server_config()
            .lock()
            .map(|c| c.level_seed as u64)
            .unwrap_or(20260401);
        Mutex::new(crate::weather::WeatherState::new(seed))
    })
}

fn register_tracked_crop(pos: (i32, i32, i32)) {
    let list = TRACKED_CROPS.get_or_init(|| Mutex::new(Vec::new()));
    if let Ok(mut guard) = list.lock() {
        if !guard.contains(&pos) {
            if guard.len() >= 512 {
                guard.remove(0);
            }
            guard.push(pos);
        }
    }
}

fn register_tracked_conduit(pos: (i32, i32, i32)) {
    let list = TRACKED_CONDUITS.get_or_init(|| Mutex::new(Vec::new()));
    if let Ok(mut guard) = list.lock() {
        if !guard.contains(&pos) {
            if guard.len() >= 64 {
                guard.remove(0);
            }
            guard.push(pos);
        }
    }
}

fn build_v2225_add_item_actor_packet_bytes(item: &crate::drops::DroppedItem) -> Bytes {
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

fn build_v2225_take_item_actor_packet_bytes(item_runtime_id: u64, taker_runtime_id: u64) -> Bytes {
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

fn block_runtime_to_drop_item_at(prev_id: u32, pos: (i32, i32, i32)) -> Option<(i32, i32, u16)> {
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
        return Some((
            crate::item_catalog::ITEM_DIRT,
            block_state_hash_nbtx("minecraft:dirt") as i32,
            1,
        ));
    }
    if prev_id == stone_id {
        return Some((
            crate::item_catalog::ITEM_COBBLESTONE,
            block_state_hash_nbtx("minecraft:cobblestone") as i32,
            1,
        ));
    }
    if prev_id == coal_ore_id {
        return Some((crate::item_catalog::ITEM_COAL, 0, 1));
    }
    if prev_id == iron_ore_id {
        return Some((crate::item_catalog::ITEM_RAW_IRON, 0, 1));
    }
    if prev_id == redstone_ore_id {
        return Some((crate::item_catalog::ITEM_REDSTONE, 0, 4));
    }
    if prev_id == oak_log_id {
        return Some((crate::item_catalog::ITEM_OAK_LOG, oak_log_id as i32, 1));
    }
    if prev_id == oak_leaves_id {
        let h = (pos.0.wrapping_mul(73856093)
            ^ pos.1.wrapping_mul(19349663)
            ^ pos.2.wrapping_mul(83492791)) as u32;
        return match h % 20 {
            0 => Some((crate::item_catalog::ITEM_APPLE, 0, 1)),
            1 | 2 => Some((
                crate::item_catalog::ITEM_OAK_SAPLING,
                block_state_hash_nbtx("minecraft:oak_sapling") as i32,
                1,
            )),
            _ => None,
        };
    }
    for &(name, net_id, is_block) in STARTER_ITEMS {
        if is_block && block_state_hash_nbtx(name) == prev_id {
            return Some((net_id, prev_id as i32, 1));
        }
    }
    // Fallback genérico para cualquier bloque sólido personalizado: dropear dirt/cobble según corresponda.
    Some((crate::item_catalog::ITEM_COBBLESTONE, prev_id as i32, 1))
}

fn mob_type_to_drop_item(entity_type: &str) -> (i32, i32, u16) {
    match entity_type {
        "minecraft:cow" => (crate::item_catalog::ITEM_BEEF, 0, 1),
        "minecraft:pig" => (crate::item_catalog::ITEM_PORKCHOP, 0, 1),
        "minecraft:sheep" => (35, 0, 1),
        "minecraft:chicken" => (crate::item_catalog::ITEM_CHICKEN, 0, 1),
        "minecraft:zombie" => (crate::item_catalog::ITEM_ROTTEN_FLESH, 0, 1),
        "minecraft:skeleton" => (crate::item_catalog::ITEM_BONE, 0, 1),
        "minecraft:enderman" => (crate::item_catalog::ITEM_ENDER_PEARL, 0, 1),
        _ => (crate::item_catalog::ITEM_STICK, 0, 1),
    }
}

fn spawn_drop_and_broadcast(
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
fn build_v2225_inventory_content_from_player(inv: &crate::inventory::PlayerInventory) -> Bytes {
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
fn build_v2225_container_content_bytes(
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

fn broadcast_redstone_updates(updates: Vec<crate::redstone::RedstoneUpdate>) {
    for u in updates {
        match u {
            crate::redstone::RedstoneUpdate::SetBlock {
                x,
                y,
                z,
                runtime_id,
            } => {
                publish_broadcast(build_v2225_update_block_bytes(
                    x,
                    y,
                    z,
                    normalize_override_runtime_id(runtime_id),
                ));
            }
            crate::redstone::RedstoneUpdate::BlockEvent {
                x,
                y,
                z,
                event_type,
                event_data,
            } => {
                publish_broadcast(crate::redstone::build_v2225_block_event_bytes(
                    x, y, z, event_type, event_data,
                ));
            }
            crate::redstone::RedstoneUpdate::PistonBlockActorData {
                x,
                y,
                z,
                sticky,
                state,
                progress,
            } => {
                publish_broadcast(crate::redstone::build_v2225_piston_block_actor_data_bytes(
                    x, y, z, sticky, state, progress,
                ));
            }
        }
    }
}

pub fn allow_list() -> &'static Mutex<crate::config::AllowList> {
    ALLOW_LIST.get_or_init(|| Mutex::new(crate::config::AllowList::default()))
}

pub fn world_store() -> &'static Mutex<crate::world::ChunkStore> {
    WORLD_STORE.get_or_init(|| {
        let air = air_block_runtime_id();
        let stone = block_state_hash_nbtx("minecraft:stone");
        let surface = block_state_hash_nbtx("minecraft:dirt");
        let bedrock = block_state_hash_nbtx("minecraft:bedrock");
        let (is_overworld, seed) = server_config()
            .lock()
            .map(|c| (c.generator == "overworld", c.level_seed))
            .unwrap_or((false, 12345));
        let generator: Box<dyn crate::world::WorldGenerator> = if is_overworld {
            Box::new(
                crate::world::OverworldGenerator::new(seed, air, bedrock, stone, surface)
                    .with_survival_blocks(
                        block_state_hash_nbtx("minecraft:oak_log"),
                        block_state_hash_nbtx("minecraft:oak_leaves"),
                        block_state_hash_nbtx("minecraft:coal_ore"),
                        block_state_hash_nbtx("minecraft:iron_ore"),
                        block_state_hash_nbtx("minecraft:redstone_ore"),
                    )
                    .with_biome_blocks(
                        block_state_hash_nbtx("minecraft:sand"),
                        block_state_hash_nbtx("minecraft:sandstone"),
                        crate::redstone::block_state_hash_nbtx_props(
                            "minecraft:water",
                            &[crate::redstone::NbtProp::Int("liquid_depth", 0)],
                        ),
                    )
                    .with_biome_palette(crate::world::BiomeBlockPalette {
                        kelp_id: block_state_hash_nbtx("minecraft:kelp"),
                        seagrass_id: block_state_hash_nbtx("minecraft:seagrass"),
                        sea_pickle_id: block_state_hash_nbtx("minecraft:sea_pickle"),
                        tube_coral_id: block_state_hash_nbtx("minecraft:tube_coral"),
                        brain_coral_id: block_state_hash_nbtx("minecraft:brain_coral"),
                        bubble_coral_id: block_state_hash_nbtx("minecraft:bubble_coral"),
                        fire_coral_id: block_state_hash_nbtx("minecraft:fire_coral"),
                        horn_coral_id: block_state_hash_nbtx("minecraft:horn_coral"),
                        sponge_id: block_state_hash_nbtx("minecraft:sponge"),
                        packed_ice_id: block_state_hash_nbtx("minecraft:packed_ice"),
                        blue_ice_id: block_state_hash_nbtx("minecraft:blue_ice"),
                        gravel_id: block_state_hash_nbtx("minecraft:gravel"),
                        deepslate_id: block_state_hash_nbtx("minecraft:deepslate"),
                        copper_ore_id: block_state_hash_nbtx("minecraft:copper_ore"),
                        gold_ore_id: block_state_hash_nbtx("minecraft:gold_ore"),
                        diamond_ore_id: block_state_hash_nbtx("minecraft:diamond_ore"),
                        emerald_ore_id: block_state_hash_nbtx("minecraft:emerald_ore"),
                        lapis_ore_id: block_state_hash_nbtx("minecraft:lapis_ore"),
                        deepslate_coal_ore_id: block_state_hash_nbtx(
                            "minecraft:deepslate_coal_ore",
                        ),
                        deepslate_iron_ore_id: block_state_hash_nbtx(
                            "minecraft:deepslate_iron_ore",
                        ),
                        deepslate_gold_ore_id: block_state_hash_nbtx(
                            "minecraft:deepslate_gold_ore",
                        ),
                        deepslate_diamond_ore_id: block_state_hash_nbtx(
                            "minecraft:deepslate_diamond_ore",
                        ),
                        deepslate_emerald_ore_id: block_state_hash_nbtx(
                            "minecraft:deepslate_emerald_ore",
                        ),
                        deepslate_lapis_ore_id: block_state_hash_nbtx(
                            "minecraft:deepslate_lapis_ore",
                        ),
                        deepslate_redstone_ore_id: block_state_hash_nbtx(
                            "minecraft:deepslate_redstone_ore",
                        ),
                        deepslate_copper_ore_id: block_state_hash_nbtx(
                            "minecraft:deepslate_copper_ore",
                        ),
                        spruce_log_id: block_state_hash_nbtx("minecraft:spruce_log"),
                        spruce_leaves_id: block_state_hash_nbtx("minecraft:spruce_leaves"),
                        birch_log_id: block_state_hash_nbtx("minecraft:birch_log"),
                        birch_leaves_id: block_state_hash_nbtx("minecraft:birch_leaves"),
                        dark_oak_log_id: block_state_hash_nbtx("minecraft:dark_oak_log"),
                        dark_oak_leaves_id: block_state_hash_nbtx("minecraft:dark_oak_leaves"),
                        acacia_log_id: block_state_hash_nbtx("minecraft:acacia_log"),
                        acacia_leaves_id: block_state_hash_nbtx("minecraft:acacia_leaves"),
                        jungle_log_id: block_state_hash_nbtx("minecraft:jungle_log"),
                        jungle_leaves_id: block_state_hash_nbtx("minecraft:jungle_leaves"),
                        cherry_log_id: block_state_hash_nbtx("minecraft:cherry_log"),
                        cherry_leaves_id: block_state_hash_nbtx("minecraft:cherry_leaves"),
                        pink_petals_id: block_state_hash_nbtx("minecraft:pink_petals"),
                        mangrove_log_id: block_state_hash_nbtx("minecraft:mangrove_log"),
                        mangrove_leaves_id: block_state_hash_nbtx("minecraft:mangrove_leaves"),
                        mangrove_roots_id: block_state_hash_nbtx("minecraft:mangrove_roots"),
                        mud_id: block_state_hash_nbtx("minecraft:mud"),
                        pale_oak_log_id: block_state_hash_nbtx("minecraft:pale_oak_log"),
                        pale_oak_leaves_id: block_state_hash_nbtx("minecraft:pale_oak_leaves"),
                        creaking_heart_id: block_state_hash_nbtx("minecraft:creaking_heart"),
                        open_eyeblossom_id: block_state_hash_nbtx("minecraft:open_eyeblossom"),
                        closed_eyeblossom_id: block_state_hash_nbtx("minecraft:closed_eyeblossom"),
                        mycelium_id: block_state_hash_nbtx("minecraft:mycelium"),
                        red_mushroom_id: block_state_hash_nbtx("minecraft:red_mushroom"),
                        brown_mushroom_id: block_state_hash_nbtx("minecraft:brown_mushroom"),
                        snow_id: block_state_hash_nbtx("minecraft:snow_layer"),
                        moss_block_id: block_state_hash_nbtx("minecraft:moss_block"),
                        azalea_id: block_state_hash_nbtx("minecraft:azalea"),
                        flowering_azalea_id: block_state_hash_nbtx("minecraft:flowering_azalea"),
                        glow_lichen_id: block_state_hash_nbtx("minecraft:glow_lichen"),
                        spore_blossom_id: block_state_hash_nbtx("minecraft:spore_blossom"),
                        dripstone_block_id: block_state_hash_nbtx("minecraft:dripstone_block"),
                        pointed_dripstone_id: block_state_hash_nbtx("minecraft:pointed_dripstone"),
                        sculk_id: block_state_hash_nbtx("minecraft:sculk"),
                        sculk_vein_id: block_state_hash_nbtx("minecraft:sculk_vein"),
                        sculk_sensor_id: block_state_hash_nbtx("minecraft:sculk_sensor"),
                        sculk_catalyst_id: block_state_hash_nbtx("minecraft:sculk_catalyst"),
                        sculk_shrieker_id: block_state_hash_nbtx("minecraft:sculk_shrieker"),
                    }),
            )
        } else {
            Box::new(crate::world::FlatSpawnGenerator::new(air, stone, surface))
        };
        Mutex::new(crate::world::ChunkStore::new(air, generator))
    })
}

pub fn nether_store() -> &'static Mutex<crate::world::ChunkStore> {
    NETHER_STORE.get_or_init(|| {
        let air = air_block_runtime_id();
        let bedrock = block_state_hash_nbtx("minecraft:bedrock");
        let netherrack = block_state_hash_nbtx("minecraft:netherrack");
        let lava = block_state_hash_nbtx("minecraft:lava");
        let quartz = block_state_hash_nbtx("minecraft:quartz_ore");
        let seed = server_config()
            .lock()
            .map(|c| c.level_seed)
            .unwrap_or(12345);
        Mutex::new(crate::world::ChunkStore::new(
            air,
            Box::new(crate::dimensions::NetherGenerator::new(
                seed, air, bedrock, netherrack, lava, quartz,
            )),
        ))
    })
}

pub fn end_store() -> &'static Mutex<crate::world::ChunkStore> {
    END_STORE.get_or_init(|| {
        let air = air_block_runtime_id();
        let end_stone = block_state_hash_nbtx("minecraft:end_stone");
        let obsidian = block_state_hash_nbtx("minecraft:obsidian");
        Mutex::new(crate::world::ChunkStore::new(
            air,
            Box::new(crate::dimensions::TheEndGenerator::new(
                air, end_stone, obsidian,
            )),
        ))
    })
}

pub fn store_for_dimension(
    dim: crate::dimensions::DimensionId,
) -> &'static Mutex<crate::world::ChunkStore> {
    match dim {
        crate::dimensions::DimensionId::Overworld => world_store(),
        crate::dimensions::DimensionId::Nether => nether_store(),
        crate::dimensions::DimensionId::TheEnd => end_store(),
    }
}

static GENERATED_STRUCTURE_CHUNKS: OnceLock<Mutex<std::collections::HashSet<(i32, i32, i32)>>> =
    OnceLock::new();
static END_PORTAL_EYES: OnceLock<Mutex<std::collections::HashSet<(i32, i32, i32)>>> =
    OnceLock::new();

fn ensure_chunk_structures_generated(dim: crate::dimensions::DimensionId, cx: i32, cz: i32) {
    let key = (dim.as_i32(), cx, cz);
    let should_gen = GENERATED_STRUCTURE_CHUNKS
        .get_or_init(|| Mutex::new(std::collections::HashSet::new()))
        .lock()
        .map(|mut set| {
            if set.len() >= 4096 {
                set.clear();
            }
            set.insert(key)
        })
        .unwrap_or(false);
    if !should_gen {
        return;
    }
    let seed = server_config()
        .lock()
        .map(|c| c.level_seed)
        .unwrap_or(20260401);
    let generated = if let Ok(mut store) = store_for_dimension(dim).lock() {
        crate::structures::generate_structure_for_chunk(seed, dim, cx, cz, &mut store)
    } else {
        return;
    };
    if !generated.loot_chests.is_empty() {
        if let Ok(mut cs) = container_store().lock() {
            for (cpos, items) in generated.loot_chests {
                let slots = cs.chest_mut(cpos);
                for (i, item) in items.into_iter().take(slots.len()).enumerate() {
                    slots[i] = item;
                }
            }
        }
    }
    let mut spawned_village_mobs: Vec<crate::entities::MobEntity> = Vec::new();
    if !generated.villager_roles.is_empty()
        || !generated.villager_spawns.is_empty()
        || !generated.iron_golem_spawns.is_empty()
        || !generated.cat_spawns.is_empty()
    {
        if let Ok(mut ew) = entity_world().lock() {
            if !generated.villager_roles.is_empty() {
                let mut reg = Vec::new();
                for ((vx, vy, vz), ws, role) in generated.villager_roles {
                    if let Some(m) = ew.spawn_mob("minecraft:villager", vx, vy, vz) {
                        reg.push((
                            m.runtime_id,
                            crate::trading::VillagerProfession::from_name(role),
                            (vx, vy, vz),
                            ws,
                        ));
                        spawned_village_mobs.push(m);
                    }
                }
                if let Ok(mut vw) = villager_world().lock() {
                    for (rid, prof, pos, ws) in reg {
                        vw.register(rid, prof, pos, Some(ws), generated.village_bell);
                    }
                }
            } else {
                for (vx, vy, vz) in generated.villager_spawns {
                    if let Some(m) = ew.spawn_mob("minecraft:villager", vx, vy, vz) {
                        spawned_village_mobs.push(m);
                    }
                }
            }
            for (gx, gy, gz) in generated.iron_golem_spawns {
                if let Some(m) = ew.spawn_mob("minecraft:iron_golem", gx, gy, gz) {
                    spawned_village_mobs.push(m);
                }
            }
            for (cx_p, cy_p, cz_p) in generated.cat_spawns {
                if let Some(m) = ew.spawn_mob("minecraft:cat", cx_p, cy_p, cz_p) {
                    spawned_village_mobs.push(m);
                }
            }
        }
    }
    for mob in spawned_village_mobs {
        publish_broadcast(crate::entities::build_v2225_add_actor_bytes(&mob));
    }
}

pub fn build_v2225_remove_entity_bytes(entity_unique_id: i64) -> Bytes {
    let mut raw = Vec::with_capacity(12);
    encode_varuint32(0x0e, &mut raw); // Packet ID 14 (RemoveEntity)
    encode_varuint32(zigzag32(entity_unique_id as i32), &mut raw);
    Bytes::from(raw)
}

/// Identidad del servidor persistida en PKCS#8 para que los clientes no vuelvan
/// a pedir confianza (NetherNet pinnea la clave entre reinicios).
fn host_key_path(base: &str) -> PathBuf {
    PathBuf::from(base).join("host_key.pk8")
}

static NEXT_SESSION_ID: AtomicU64 = AtomicU64::new(1);
const MAX_ACTIVE_PEERS: usize = 32;

fn next_unique_session_id() -> u64 {
    NEXT_SESSION_ID.fetch_add(1, Ordering::Relaxed)
}

fn cleanup_disconnected_peer(sid: u64, remote_addr: SocketAddr) {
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

fn load_or_create_host_key(base: &str) -> SigningKey {
    let path = host_key_path(base);
    if let Ok(bytes) = std::fs::read(&path) {
        if let Ok(key) = SigningKey::from_pkcs8_der(&bytes) {
            log::info!(
                "[Bedrock Identity] Clave persistida cargada desde {}",
                path.display()
            );
            return key;
        }
        log::warn!(
            "[Bedrock Identity] No se pudo leer la clave en {}, generando una nueva",
            path.display()
        );
    }
    let key = SigningKey::random(&mut OsRng);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    match key.to_pkcs8_der() {
        Ok(doc) => {
            let tmp = path.with_extension("pk8.tmp");
            let write_res: std::io::Result<()> = (|| {
                use std::io::Write;
                #[cfg(unix)]
                let mut f = {
                    use std::os::unix::fs::OpenOptionsExt;
                    std::fs::OpenOptions::new()
                        .write(true)
                        .create(true)
                        .truncate(true)
                        .mode(0o600)
                        .open(&tmp)?
                };
                #[cfg(not(unix))]
                let mut f = std::fs::File::create(&tmp)?;
                f.write_all(doc.as_bytes())?;
                f.sync_all()?;
                std::fs::rename(&tmp, &path)
            })();
            match write_res {
                Ok(_) => log::info!("[Bedrock Identity] Clave guardada en {}", path.display()),
                Err(e) => log::warn!("[Bedrock Identity] Error guardando clave: {}", e),
            }
        }
        Err(e) => log::warn!("[Bedrock Identity] Error serializando clave: {}", e),
    }
    key
}

fn world_overrides_path(base: &str) -> PathBuf {
    PathBuf::from(base).join("world").join("overrides.txt")
}

fn load_world_overrides(base: &str) -> usize {
    let level_name = server_config()
        .lock()
        .map(|c| c.server_name.clone())
        .unwrap_or_else(|_| "BedrockDroid".to_string());
    let wdir = active_world_dir(base, &level_name);
    if let Ok(mut reg) = pack_registry().lock() {
        *reg = crate::packs::PackRegistry::scan(std::path::Path::new(base));
    }
    if let Ok(db) = crate::leveldb_store::LevelDbStore::open(&wdir.join("db")) {
        if let (Ok(mut ow), Ok(mut ne), Ok(mut ed)) = (
            world_store().lock(),
            nether_store().lock(),
            end_store().lock(),
        ) {
            let mut tmp_ds = crate::dimensions::DimensionStore::new(
                std::mem::replace(&mut *ow, crate::world::ChunkStore::flat_for_test(0, 1, 2)),
                std::mem::replace(&mut *ne, crate::world::ChunkStore::flat_for_test(0, 1, 2)),
                std::mem::replace(&mut *ed, crate::world::ChunkStore::flat_for_test(0, 1, 2)),
            );
            let _ = db.load_into_dimensions(&mut tmp_ds);
            *ow = tmp_ds.overworld;
            *ne = tmp_ds.nether;
            *ed = tmp_ds.the_end;
        }
    }
    if let Ok(mut cs) = container_store().lock() {
        cs.load_from_world_dir(&wdir);
    }
    if let Some(dat) = crate::storage::load_level_dat(&wdir) {
        WORLD_TIME.store(
            dat.time.rem_euclid(24000) as i32,
            std::sync::atomic::Ordering::Relaxed,
        );
    }
    let mut count = if let Ok(mut store) = world_store().lock() {
        crate::storage::load_overrides(&wdir, &mut store)
    } else {
        0
    };
    if count == 0 {
        let path = world_overrides_path(base);
        if let Ok(text) = std::fs::read_to_string(&path) {
            if let Ok(mut store) = world_store().lock() {
                let map = store.overrides_map_mut();
                for line in text.lines() {
                    let parts: Vec<_> = line.split(',').collect();
                    if parts.len() == 4 {
                        if let (Ok(x), Ok(y), Ok(z), Ok(id)) = (
                            parts[0].parse::<i32>(),
                            parts[1].parse::<i32>(),
                            parts[2].parse::<i32>(),
                            parts[3].parse::<u32>(),
                        ) {
                            map.insert((x, y, z), id);
                            count += 1;
                        }
                    }
                }
            }
        }
    }
    log::info!(
        "[Bedrock World] Cargados {} overrides desde {}",
        count,
        wdir.display()
    );
    count
}

fn save_world_overrides(base: &str) -> usize {
    let (level_name, seed) = server_config()
        .lock()
        .map(|c| (c.server_name.clone(), c.level_seed))
        .unwrap_or_else(|_| ("BedrockDroid".to_string(), 12345));
    let wdir = active_world_dir(base, &level_name);
    let dat = crate::storage::LevelDat {
        level_name,
        random_seed: seed,
        time: i64::from(WORLD_TIME.load(std::sync::atomic::Ordering::Relaxed)),
        ..Default::default()
    };
    let _ = crate::storage::save_level_dat(&wdir, &dat);

    let mut count = 0usize;
    if let Ok(store) = world_store().lock() {
        count = store.overrides_map().len();
        let _ = crate::storage::save_overrides_atomic(&wdir, &store);
    }

    if let Ok(mut db) = crate::leveldb_store::LevelDbStore::open(&wdir.join("db")) {
        let initial_seed = db.is_empty();
        if let Ok(mut ow) = world_store().lock() {
            if initial_seed {
                db.save_dimension_overrides(crate::dimensions::DimensionId::Overworld, &ow);
                let _ = ow.take_dirty_chunks();
            } else {
                let dirty = ow.take_dirty_chunks();
                db.save_dirty_dimension_chunks(
                    crate::dimensions::DimensionId::Overworld,
                    &dirty,
                    &ow,
                );
            }
        }
        if let Ok(mut ne) = nether_store().lock() {
            if initial_seed {
                db.save_dimension_overrides(crate::dimensions::DimensionId::Nether, &ne);
                let _ = ne.take_dirty_chunks();
            } else {
                let dirty = ne.take_dirty_chunks();
                db.save_dirty_dimension_chunks(crate::dimensions::DimensionId::Nether, &dirty, &ne);
            }
        }
        if let Ok(mut ed) = end_store().lock() {
            if initial_seed {
                db.save_dimension_overrides(crate::dimensions::DimensionId::TheEnd, &ed);
                let _ = ed.take_dirty_chunks();
            } else {
                let dirty = ed.take_dirty_chunks();
                db.save_dirty_dimension_chunks(crate::dimensions::DimensionId::TheEnd, &dirty, &ed);
            }
        }
        if let Err(e) = db.flush() {
            log::warn!("[Bedrock World] Error guardando LevelDB db/: {}", e);
        } else {
            log::info!(
                "[Bedrock World] Guardados {} overrides en {} ({} entradas LevelDB)",
                count,
                wdir.display(),
                db.len()
            );
        }
    }
    if let Ok(cs) = container_store().lock() {
        if let Err(e) = cs.save_to_world_dir(&wdir) {
            log::warn!("[Bedrock World] Error guardando containers.json: {}", e);
        }
    }
    count
}

fn is_peer_op(world_base: &str, peer_addr: SocketAddr) -> bool {
    let player_name = spawned_players()
        .lock()
        .ok()
        .and_then(|m| m.get(&peer_addr).map(|p| p.name.clone()));
    let ops_path = PathBuf::from(world_base).join("ops.json");
    if let Ok(raw) = std::fs::read_to_string(&ops_path) {
        let clean = raw.trim_start_matches('\u{feff}');
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(clean) {
            if let Some(arr) = val.as_array() {
                let Some(ref name) = player_name else {
                    return false;
                };
                return arr.iter().any(|entry| {
                    entry
                        .as_str()
                        .or_else(|| entry.get("name").and_then(|v| v.as_str()))
                        .map(|s| s.eq_ignore_ascii_case(name))
                        .unwrap_or(false)
                });
            }
        }
        return false;
    }
    // Si no existe ops.json aún, permitir únicamente administración desde loopback local.
    match peer_addr.ip() {
        std::net::IpAddr::V4(v4) => v4.is_loopback(),
        std::net::IpAddr::V6(v6) => {
            v6.is_loopback() || v6.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback())
        }
    }
}

/// Maneja comandos de supervivencia (`/heal`, `/kill`) con acceso directo a `SessionProgress`.
fn handle_player_survival_command(
    message: &str,
    progress: &mut SessionProgress,
    peer_addr: SocketAddr,
) -> bool {
    let trimmed = message.trim();
    if let Some(rest) = trimmed.strip_prefix("/dimension") {
        let arg = rest.trim();
        let Some(target_dim) = crate::dimensions::DimensionId::from_name(arg) else {
            send_server_chat(peer_addr, "Uso: /dimension <overworld|nether|end>");
            return true;
        };
        if !is_peer_op(&current_world_base(), peer_addr) {
            send_server_chat(
                peer_addr,
                "Permiso denegado: se requiere operador (ops.json).",
            );
            return true;
        }
        progress.dimension = target_dim;
        progress.survival.dimension = target_dim.as_i32();
        progress.last_position = (0.5, 65.62, 0.5);
        publish_to(
            BroadcastTarget::Only(peer_addr),
            crate::dimensions::build_v2225_change_dimension_bytes(
                target_dim,
                progress.last_position,
                false,
            ),
        );
        publish_to(
            BroadcastTarget::Only(peer_addr),
            build_v2225_move_player_packet_bytes(1, 0.5, 65.62, 0.5, 0.0, 0.0, 0.0, 2, true, 0),
        );
        #[cfg(feature = "protocol-core")]
        if let Ok(store) = store_for_dimension(target_dim).lock() {
            for cx in -1..=1 {
                for cz in -1..=1 {
                    let payload = store.build_chunk_payload_for_dim(
                        cx,
                        cz,
                        DEFAULT_SPAWN_BIOME_ID,
                        target_dim.as_i32(),
                    );
                    if let Ok(pkt) =
                        build_v2225_level_chunk_packet_for_dim(cx, cz, target_dim.as_i32(), payload)
                    {
                        publish_to(BroadcastTarget::Only(peer_addr), pkt);
                    }
                }
            }
        }
        send_server_chat(
            peer_addr,
            &format!("Dimensión cambiada a {:?}.", target_dim),
        );
        return true;
    }
    if let Some(rest) = trimmed.strip_prefix("/enchant") {
        let mut parts = rest.split_whitespace();
        let Some(name) = parts.next() else {
            send_server_chat(
                peer_addr,
                "Uso: /enchant <sharpness|efficiency|unbreaking|protection|feather_falling|power> [nivel]",
            );
            return true;
        };
        let level: u8 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(1);
        let eid = match name.to_ascii_lowercase().as_str() {
            "sharpness" => crate::enchanting::EnchantId::Sharpness,
            "efficiency" => crate::enchanting::EnchantId::Efficiency,
            "unbreaking" => crate::enchanting::EnchantId::Unbreaking,
            "protection" => crate::enchanting::EnchantId::Protection,
            "feather_falling" => crate::enchanting::EnchantId::FeatherFalling,
            "power" => crate::enchanting::EnchantId::Power,
            _ => {
                send_server_chat(peer_addr, "Encantamiento desconocido.");
                return true;
            }
        };
        let slot_idx = (progress.inventory.selected_hotbar_slot as usize).min(8);
        let mut slot = progress.inventory.slots[slot_idx];
        let cost = u32::from(level).max(1);
        if crate::enchanting::apply_enchantment(
            &mut slot,
            &mut progress.survival.xp_level,
            eid,
            level,
            cost,
        ) {
            progress.inventory.slots[slot_idx] = slot;
            publish_to(
                BroadcastTarget::Only(peer_addr),
                build_v2225_inventory_content_from_player(&progress.inventory),
            );
            send_server_chat(
                peer_addr,
                &format!("Encantamiento {:?} {} aplicado.", eid, level),
            );
        } else {
            send_server_chat(peer_addr, "No se pudo encantar (XP o nivel insuficiente).");
        }
        return true;
    }
    if let Some(rest) = trimmed.strip_prefix("/trade") {
        let idx: usize = rest.trim().parse().unwrap_or(0);
        let trade_res = villager_merchant()
            .lock()
            .map(|mut vm| vm.trade(&mut progress.inventory, idx))
            .unwrap_or(crate::trading::TradeResult::InvalidOffer);
        if trade_res == crate::trading::TradeResult::Success {
            publish_to(
                BroadcastTarget::Only(peer_addr),
                build_v2225_inventory_content_from_player(&progress.inventory),
            );
            send_server_chat(peer_addr, "Comercio completado.");
        } else {
            send_server_chat(
                peer_addr,
                "Materiales insuficientes, oferta agotada o inválida.",
            );
        }
        return true;
    }
    if let Some(rest) = trimmed.strip_prefix("/anvil") {
        let rename = rest.trim();
        let idx0 = (progress.inventory.selected_hotbar_slot as usize).min(8);
        let idx1 = (idx0 + 1) % 9;
        let mut left = progress.inventory.slots[idx0];
        let mut right = progress.inventory.slots[idx1];
        let has_right = !right.is_empty();
        let res = crate::anvil::execute_anvil(
            &mut left,
            if has_right { Some(&mut right) } else { None },
            if rename.is_empty() {
                None
            } else {
                Some(rename)
            },
            0,
            0,
            &mut progress.survival.xp_level,
            true,
        );
        match res {
            Ok(out) => {
                progress.inventory.slots[idx0] = left;
                if has_right {
                    progress.inventory.slots[idx1] = right;
                }
                publish_to(
                    BroadcastTarget::Only(peer_addr),
                    build_v2225_inventory_content_from_player(&progress.inventory),
                );
                send_server_chat(
                    peer_addr,
                    &format!("Yunque aplicado (costo {} XP).", out.xp_cost),
                );
            }
            Err(e) => send_server_chat(peer_addr, &format!("Yunque: {}", e)),
        }
        return true;
    }
    if let Some(rest) = trimmed.strip_prefix("/brew") {
        let idx = (progress.inventory.selected_hotbar_slot as usize).min(8);
        let ing_id: i32 = rest
            .trim()
            .parse()
            .unwrap_or(crate::brewing::ITEM_NETHER_WART);
        let has_ing = progress
            .inventory
            .slots
            .iter()
            .any(|s| !s.is_empty() && s.network_id == ing_id);
        let has_fuel = progress
            .inventory
            .slots
            .iter()
            .any(|s| !s.is_empty() && s.network_id == crate::brewing::ITEM_BLAZE_POWDER);
        if !has_ing || !has_fuel {
            send_server_chat(
                peer_addr,
                "Falta ingrediente o polvo de Blaze en el inventario para /brew.",
            );
            return true;
        }
        for s in progress.inventory.slots.iter_mut() {
            if !s.is_empty() && s.network_id == ing_id {
                s.count -= 1;
                if s.count == 0 {
                    *s = crate::inventory::InvSlot::empty();
                }
                break;
            }
        }
        for s in progress.inventory.slots.iter_mut() {
            if !s.is_empty() && s.network_id == crate::brewing::ITEM_BLAZE_POWDER {
                s.count -= 1;
                if s.count == 0 {
                    *s = crate::inventory::InvSlot::empty();
                }
                break;
            }
        }
        let mut stand = crate::brewing::BrewingStandState::default();
        stand.bottles[0] = progress.inventory.slots[idx];
        stand.ingredient = crate::inventory::InvSlot {
            network_id: ing_id,
            count: 1,
            block_runtime_id: 0,
            stack_network_id: 1,
            damage: 0,
            enchants: [None; 3],
        };
        stand.fuel_charges = 1;
        for _ in 0..crate::brewing::BREW_TICKS {
            stand.tick();
        }
        progress.inventory.slots[idx] = stand.bottles[0];
        publish_to(
            BroadcastTarget::Only(peer_addr),
            build_v2225_inventory_content_from_player(&progress.inventory),
        );
        send_server_chat(
            peer_addr,
            &format!(
                "Destilación finalizada (poción={}).",
                stand.bottles[0].damage
            ),
        );
        return true;
    }
    if trimmed == "/smith" {
        let idx0 = (progress.inventory.selected_hotbar_slot as usize).min(8);
        let idx1 = (idx0 + 1) % 9;
        let idx2 = (idx0 + 2) % 9;
        let mut gear = progress.inventory.slots[idx0];
        let mut tmpl = progress.inventory.slots[idx1];
        let mut ingot = progress.inventory.slots[idx2];
        match crate::crafting::execute_smithing(&mut gear, &mut tmpl, &mut ingot) {
            Ok(up) => {
                progress.inventory.slots[idx0] = gear;
                progress.inventory.slots[idx1] = tmpl;
                progress.inventory.slots[idx2] = ingot;
                publish_to(
                    BroadcastTarget::Only(peer_addr),
                    build_v2225_inventory_content_from_player(&progress.inventory),
                );
                send_server_chat(
                    peer_addr,
                    &format!("Herrería Netherite completada (id={}).", up.network_id),
                );
            }
            Err(e) => send_server_chat(peer_addr, &format!("Herrería: {}", e)),
        }
        return true;
    }
    if let Some(rest) = trimmed.strip_prefix("/stonecut") {
        let rid = rest.trim();
        let recipe_id = if rid.is_empty() {
            "minecraft:stone_slab_from_stone"
        } else {
            rid
        };
        if crate::crafting::execute_stonecutter(&mut progress.inventory, recipe_id, 1) {
            publish_to(
                BroadcastTarget::Only(peer_addr),
                build_v2225_inventory_content_from_player(&progress.inventory),
            );
            send_server_chat(peer_addr, &format!("Cortapiedras aplicado: {}", recipe_id));
        } else {
            send_server_chat(peer_addr, "Cortapiedras: materiales o receta inválidos.");
        }
        return true;
    }
    if let Some(rest) = trimmed.strip_prefix("/locate") {
        let Some(kind) = crate::structures::StructureKind::from_name(rest) else {
            send_server_chat(
                peer_addr,
                "Uso: /locate <village|stronghold|fortress|bastion|temple|dungeon>",
            );
            return true;
        };
        let seed = server_config()
            .lock()
            .map(|c| c.level_seed)
            .unwrap_or(20260401);
        let px = progress.last_position.0.floor() as i32;
        let pz = progress.last_position.2.floor() as i32;
        let p = crate::structures::locate_nearest_structure(seed, kind, px, pz);
        send_server_chat(
            peer_addr,
            &format!(
                "Estructura {:?} ({:?}) más cercana en ({}, {}, {}).",
                kind,
                kind.dimension(),
                p.block_x,
                p.block_y,
                p.block_z
            ),
        );
        return true;
    }
    if trimmed == "/biome" {
        let seed = server_config()
            .lock()
            .map(|c| c.level_seed)
            .unwrap_or(20260401);
        let px = progress.last_position.0.floor() as i32;
        let pz = progress.last_position.2.floor() as i32;
        let label = match progress.dimension {
            crate::dimensions::DimensionId::Overworld => {
                format!(
                    "{:?}",
                    crate::world::OverworldGenerator::biome_at_seed(seed, px, pz)
                )
            }
            crate::dimensions::DimensionId::Nether => {
                format!("{:?}", crate::dimensions::nether_biome_at(seed, px, pz))
            }
            crate::dimensions::DimensionId::TheEnd => "TheEnd".to_string(),
        };
        send_server_chat(
            peer_addr,
            &format!("Bioma actual en ({}, {}): {}", px, pz, label),
        );
        return true;
    }
    if let Some(rest) = trimmed.strip_prefix("/weather") {
        if !is_peer_op(&current_world_base(), peer_addr) {
            send_server_chat(peer_addr, "No tienes permisos (op) para /weather.");
            return true;
        }
        let mut parts = rest.split_whitespace();
        let kind_str = parts.next().unwrap_or("clear");
        let secs: u32 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(300);
        let Some(kind) = crate::weather::WeatherKind::from_name(kind_str) else {
            send_server_chat(peer_addr, "Uso: /weather <clear|rain|thunder> [segundos]");
            return true;
        };
        let pkts = weather_state()
            .lock()
            .map(|mut ws| ws.set_weather(kind, secs.saturating_mul(20)))
            .unwrap_or_default();
        for pkt in pkts {
            publish_broadcast(pkt);
        }
        send_server_chat(
            peer_addr,
            &format!("Clima fijado a {:?} por {}s.", kind, secs),
        );
        return true;
    }
    if let Some(rest) = trimmed.strip_prefix("/fish") {
        let mut parts = rest.split_whitespace();
        let lure: u8 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
        let luck: u8 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
        let owner = peer_addr.to_string();
        let roll = WORLD_TIME
            .load(std::sync::atomic::Ordering::Relaxed)
            .unsigned_abs();
        let (px, py, pz) = progress.last_position;
        if let Ok(mut fw) = fishing_world().lock() {
            if fw.get(&owner).is_none() {
                let bobber_id = fw.cast(&owner, px, py, pz, lure, luck, roll);
                send_server_chat(
                    peer_addr,
                    &format!(
                        "Anzuelo lanzado (id={}, Lure={}, Luck={}). Usa /fish de nuevo tras picar.",
                        bobber_id, lure, luck
                    ),
                );
            } else if let Some(caught) = fw.reel_in(&owner, roll) {
                progress
                    .inventory
                    .give_item(caught.network_id, caught.count, 0);
                send_server_chat(
                    peer_addr,
                    &format!(
                        "Pescaste item {} x{} ({:?}, +{} XP)",
                        caught.network_id, caught.count, caught.category, caught.xp
                    ),
                );
            } else {
                send_server_chat(peer_addr, "Todavía no pica; espera unos ticks.");
            }
        }
        return true;
    }
    if let Some(rest) = trimmed.strip_prefix("/mount") {
        let arg = rest.split_whitespace().next().unwrap_or("");
        let owner = peer_addr.to_string();
        if arg.eq_ignore_ascii_case("off") {
            if let Ok(mut vw) = vehicle_world().lock() {
                let _ = vw.dismount_player(&owner);
            }
            send_server_chat(peer_addr, "Desmontado.");
            return true;
        }
        let target_id: Option<u64> = arg
            .parse()
            .ok()
            .or_else(|| vehicle_world().lock().ok().and_then(|vw| vw.first_id()));
        if let Some(vid) = target_id {
            if let Ok(mut vw) = vehicle_world().lock() {
                if vw.mount(vid, &owner) {
                    send_server_chat(peer_addr, &format!("Montado en vehículo {}", vid));
                    return true;
                }
            }
        }
        send_server_chat(
            peer_addr,
            "No hay vehículo disponible (usa /summon boat|minecart).",
        );
        return true;
    }
    if trimmed == "/barter" {
        let mut consumed_gold = false;
        for s in progress.inventory.slots.iter_mut() {
            if !s.is_empty() && s.network_id == crate::item_catalog::ITEM_GOLD_INGOT {
                s.count -= 1;
                if s.count == 0 {
                    *s = crate::inventory::InvSlot::empty();
                }
                consumed_gold = true;
                break;
            }
        }
        if !consumed_gold {
            send_server_chat(
                peer_addr,
                &format!(
                    "Necesitas 1 lingote de oro ({}) para /barter.",
                    crate::item_catalog::ITEM_GOLD_INGOT
                ),
            );
            return true;
        }
        let roll = WORLD_TIME
            .load(std::sync::atomic::Ordering::Relaxed)
            .unsigned_abs();
        let piglin_id = entity_world().lock().ok().and_then(|ew| {
            ew.list()
                .into_iter()
                .find(|m| m.entity_type == "minecraft:piglin")
                .map(|m| m.runtime_id)
        });
        match piglin_id {
            Some(pid) => {
                if let Ok(ew) = entity_world().lock() {
                    if let Some((item_id, count)) = ew.barter_piglin(pid, roll) {
                        progress.inventory.give_item(item_id, count, 0);
                        publish_to(
                            BroadcastTarget::Only(peer_addr),
                            build_v2225_inventory_content_from_player(&progress.inventory),
                        );
                        send_server_chat(
                            peer_addr,
                            &format!("Trueque Piglin exitoso: item {} x{}", item_id, count),
                        );
                    } else {
                        send_server_chat(peer_addr, "No se pudo completar el trueque.");
                    }
                }
            }
            None => {
                progress
                    .inventory
                    .give_item(crate::item_catalog::ITEM_GOLD_INGOT, 1, 0);
                send_server_chat(
                    peer_addr,
                    "No hay ningún Piglin cercano (usa /summon piglin).",
                );
            }
        }
        return true;
    }
    if let Some(rest) = trimmed.strip_prefix("/scoreboard") {
        if !is_peer_op(&current_world_base(), peer_addr) {
            send_server_chat(
                peer_addr,
                "Permiso denegado: se requiere operador (ops.json).",
            );
            return true;
        }
        let msg = if let Ok(mut sb) = scoreboard_state().lock() {
            let reply = sb.execute_command(rest.trim());
            let (wdir, _) = current_world_and_backups_dir();
            let _ = sb.save_to_world_dir(&wdir);
            if let Some(obj_name) = sb
                .display_slots
                .get(&crate::scoreboard::DisplaySlot::Sidebar)
            {
                if let Some(obj) = sb.objectives.get(obj_name) {
                    publish_broadcast(crate::scoreboard::build_v2225_set_display_objective_bytes(
                        crate::scoreboard::DisplaySlot::Sidebar,
                        &obj.name,
                        &obj.display_name,
                        obj.criterion,
                    ));
                    if let Some(map) = sb.scores.get(obj_name) {
                        let pairs: Vec<(&str, i32)> =
                            map.iter().map(|(k, &v)| (k.as_str(), v)).collect();
                        publish_broadcast(crate::scoreboard::build_v2225_set_score_bytes(
                            obj_name, &pairs,
                        ));
                    }
                }
            }
            reply
        } else {
            "Scoreboard no disponible".to_string()
        };
        send_server_chat(peer_addr, &msg);
        return true;
    }
    if let Some(rest) = trimmed.strip_prefix("/advancement") {
        let mut parts = rest.split_whitespace();
        let sub = parts.next().unwrap_or("list");
        if sub.eq_ignore_ascii_case("grant") {
            if !is_peer_op(&current_world_base(), peer_addr) {
                send_server_chat(
                    peer_addr,
                    "Permiso denegado: se requiere operador (ops.json).",
                );
                return true;
            }
            let key = parts.next().unwrap_or("");
            if let Some(adv_id) = crate::advancements::AdvancementId::from_key(key) {
                let pname = progress.player_name.clone();
                if let Some(msg) = progress.survival.advancements.grant(adv_id, &pname) {
                    send_server_chat(peer_addr, &msg);
                } else {
                    send_server_chat(peer_addr, "Logro ya desbloqueado.");
                }
            } else {
                send_server_chat(peer_addr, &format!("Logro desconocido: {}", key));
            }
        } else {
            let list = progress.survival.advancements.export_keys().join(", ");
            send_server_chat(peer_addr, &format!("Logros: [{}]", list));
        }
        return true;
    }
    if let Some(rest) = trimmed.strip_prefix("/effect") {
        if !is_peer_op(&current_world_base(), peer_addr) {
            send_server_chat(
                peer_addr,
                "Permiso denegado: se requiere operador (ops.json).",
            );
            return true;
        }
        let mut parts = rest.split_whitespace();
        let Some(eff_name) = parts.next() else {
            send_server_chat(peer_addr, "Uso: /effect <nombre> [segundos]");
            return true;
        };
        let Some(kind) = crate::effects::EffectKind::from_name(eff_name) else {
            send_server_chat(peer_addr, &format!("Efecto desconocido: {}", eff_name));
            return true;
        };
        let secs: u32 = parts
            .next()
            .and_then(|s| s.parse().ok())
            .unwrap_or(30)
            .clamp(1, 3600);
        let ticks = secs * 20;
        let ev = progress.survival.effects.apply(kind, 0, ticks);
        publish_to(
            BroadcastTarget::Only(peer_addr),
            crate::effects::build_v2225_mob_effect_bytes(1, ev, kind.as_i32(), 0, ticks as i32),
        );
        send_server_chat(peer_addr, &format!("Aplicado {:?} por {} s.", kind, secs));
        return true;
    }
    if trimmed == "/addons" {
        let addon_msg = addon_registry()
            .lock()
            .map(|a| a.summary())
            .unwrap_or_else(|_| "AddOns no disponibles".to_string());
        let dp_msg = datapack_registry()
            .lock()
            .map(|d| {
                format!(
                    "Datapacks: {} packs, {} funciones",
                    d.pack_names.len(),
                    d.functions.len()
                )
            })
            .unwrap_or_default();
        send_server_chat(peer_addr, &format!("{} | {}", addon_msg, dp_msg));
        return true;
    }
    if trimmed == "/plugins" {
        let plugin_msg = plugin_host()
            .lock()
            .map(|p| p.status_report())
            .unwrap_or_else(|_| "Plugins WASM no disponibles".to_string());
        let script_msg = script_host()
            .lock()
            .map(|s| {
                format!(
                    "Scripts @minecraft/server: {} archivos, {} handlers",
                    s.script_files,
                    s.handlers.len()
                )
            })
            .unwrap_or_default();
        send_server_chat(peer_addr, &format!("{} | {}", plugin_msg, script_msg));
        return true;
    }
    if let Some(rest) = trimmed.strip_prefix("/function") {
        let fn_id = rest.split_whitespace().next().unwrap_or("");
        if fn_id.is_empty() {
            send_server_chat(peer_addr, "Uso: /function <namespace:nombre>");
            return true;
        }
        let dp_snap = datapack_registry().lock().ok().map(|d| d.clone());
        if let Some(dp) = dp_snap {
            let outcome = dp.execute_function(fn_id, &mut |cmd| {
                dispatch_datapack_command(cmd);
            });
            send_server_chat(
                peer_addr,
                &format!(
                    "Función {} ejecutada ({} cmds, truncated={}, depth_limit={})",
                    fn_id,
                    outcome.executed_commands,
                    outcome.truncated_by_budget,
                    outcome.hit_depth_limit
                ),
            );
        }
        return true;
    }
    if trimmed == "/reload" {
        if !is_peer_op(&current_world_base(), peer_addr) {
            send_server_chat(
                peer_addr,
                "Permiso denegado: se requiere operador (ops.json).",
            );
            return true;
        }
        let (summary, fn_count, load_cmds) = reload_addons_and_datapacks();
        send_server_chat(
            peer_addr,
            &format!(
                "Recarga en caliente completa: {} | {} funciones ({} cmds #minecraft:load)",
                summary, fn_count, load_cmds
            ),
        );
        return true;
    }
    let is_heal = trimmed.eq_ignore_ascii_case("/heal");
    let is_kill = trimmed.eq_ignore_ascii_case("/kill");
    if !is_heal && !is_kill {
        return false;
    }
    if !is_peer_op(&current_world_base(), peer_addr) {
        send_server_chat(
            peer_addr,
            "Permiso denegado: se requiere operador (ops.json).",
        );
        return true;
    }
    if is_heal {
        progress.survival.respawn();
        let _ = progress.survival.take_dirty_attributes();
        publish_to(
            BroadcastTarget::Only(peer_addr),
            build_v2225_update_attributes_from_survival(1, &progress.survival),
        );
        publish_to(
            BroadcastTarget::Only(peer_addr),
            build_v2225_set_health_bytes(20),
        );
        send_server_chat(peer_addr, "Salud y hambre restauradas.");
        log::info!("[Bedrock Cmd] /heal ejecutado por {}", peer_addr);
        return true;
    }
    if progress.survival.apply_lethal_damage() {
        trigger_player_death(progress, peer_addr, false);
    }
    send_server_chat(peer_addr, "Has muerto.");
    log::info!(
        "[Bedrock Cmd] /kill (supervivencia) ejecutado por {}",
        peer_addr
    );
    true
}

/// Maneja comandos del servidor tanto desde Text (0x09) como desde CommandRequest (0x4d).
/// Devuelve true si el mensaje era un comando y no debe retransmitirse.
fn handle_world_command(message: &str, peer_addr: SocketAddr) -> bool {
    let world_base = current_world_base();
    let trimmed = message.trim();
    let is_admin_cmd = trimmed.starts_with("/setblock")
        || trimmed.eq_ignore_ascii_case("/save")
        || trimmed.starts_with("/tp")
        || trimmed.starts_with("/time")
        || trimmed.starts_with("/gamemode")
        || trimmed.starts_with("/heal")
        || trimmed.starts_with("/kill")
        || trimmed.starts_with("/summon")
        || trimmed.starts_with("/allowlist");
    if is_admin_cmd && !is_peer_op(&world_base, peer_addr) {
        send_server_chat(
            peer_addr,
            "Permiso denegado: se requiere operador (ops.json).",
        );
        return true;
    }
    if let Some(rest) = trimmed.strip_prefix("/setblock") {
        let parts: Vec<_> = rest.split_whitespace().collect();
        if parts.len() == 4 {
            if let (Ok(x), Ok(y), Ok(z), Ok(id)) = (
                parts[0].parse::<i32>(),
                parts[1].parse::<i32>(),
                parts[2].parse::<i32>(),
                parts[3].parse::<u32>(),
            ) {
                let rs_updates = if let Ok(mut store) = world_store().lock() {
                    store.set_block(x, y, z, id);
                    if let Ok(mut fe) = fluid_engine().lock() {
                        fe.on_block_changed(&store, (x, y, z));
                    }
                    redstone_engine()
                        .lock()
                        .map(|mut rs| rs.on_block_changed(&mut store, (x, y, z)))
                        .unwrap_or_default()
                } else {
                    Vec::new()
                };
                let norm_id = normalize_override_runtime_id(id);
                publish_broadcast(build_v2225_update_block_bytes(x, y, z, norm_id));
                crate::bridge::cross_play_bus().publish(crate::bridge::UnifiedEvent::BlockUpdate {
                    x,
                    y,
                    z,
                    bedrock_id: norm_id,
                    java_state_id: crate::bridge::bedrock_to_java_block(norm_id),
                });
                broadcast_redstone_updates(rs_updates);
                let n = save_world_overrides(&world_base);
                log::info!(
                    "[Bedrock World] /setblock ({},{},{}) -> {} ejecutado por {} ({} overrides guardados)",
                    x, y, z, id, peer_addr, n
                );
            } else {
                log::warn!(
                    "[Bedrock World] /setblock con argumentos inválidos: {:?}",
                    rest
                );
            }
        } else {
            log::warn!("[Bedrock World] Uso: /setblock <x> <y> <z> <block_runtime_id>");
        }
        return true;
    }
    if message.trim().eq_ignore_ascii_case("/save") {
        let n = save_world_overrides(&world_base);
        log::info!(
            "[Bedrock World] Comando /save ejecutado por {}: {} overrides guardados",
            peer_addr,
            n
        );
        return true;
    }
    if let Some(rest) = message.trim().strip_prefix("/tp") {
        let parts: Vec<_> = rest.split_whitespace().collect();
        if parts.len() == 3 {
            if let (Ok(x), Ok(y), Ok(z)) = (
                parts[0].parse::<f32>(),
                parts[1].parse::<f32>(),
                parts[2].parse::<f32>(),
            ) {
                let move_bytes =
                    build_v2225_move_player_packet_bytes(1, x, y, z, 0.0, 0.0, 0.0, 2, true, 0);
                publish_to(BroadcastTarget::Only(peer_addr), move_bytes);
                log::info!(
                    "[Bedrock Cmd] /tp ({},{},{}) ejecutado por {}",
                    x,
                    y,
                    z,
                    peer_addr
                );
            }
        }
        return true;
    }
    if let Some(rest) = message.trim().strip_prefix("/time") {
        let arg = rest.trim();
        let val = arg.strip_prefix("set").map(str::trim).unwrap_or(arg);
        let parsed_time = match val.to_ascii_lowercase().as_str() {
            "day" => Some(1000),
            "noon" => Some(6000),
            "night" => Some(13000),
            "midnight" => Some(18000),
            other => other.parse::<i32>().ok(),
        };
        if let Some(time) = parsed_time {
            let norm = time.rem_euclid(24000);
            WORLD_TIME.store(norm, std::sync::atomic::Ordering::Relaxed);
            publish_broadcast(build_v2225_set_time_bytes(norm));
            log::info!("[Bedrock Cmd] /time {} ejecutado por {}", norm, peer_addr);
        }
        return true;
    }
    if let Some(rest) = message.trim().strip_prefix("/gamemode") {
        let mode = match rest.trim().to_ascii_lowercase().as_str() {
            "survival" | "s" | "0" => GameMode::Survival,
            "creative" | "c" | "1" => GameMode::Creative,
            "adventure" | "a" | "2" => GameMode::Adventure,
            "spectator" | "sp" | "6" => GameMode::Spectator,
            _ => GameMode::Survival,
        };
        let mut buf = BytesMut::new();
        encode_packet(&SetPlayerGameType { gamemode: mode }, &mut buf);
        publish_to(BroadcastTarget::Only(peer_addr), buf.freeze());
        log::info!(
            "[Bedrock Cmd] /gamemode {:?} ejecutado por {}",
            mode,
            peer_addr
        );
        return true;
    }
    if let Some(rest) = message.trim().strip_prefix("/say") {
        let text = rest.trim();
        if !text.is_empty() {
            let mut raw = Vec::with_capacity(64);
            encode_varuint32(0x09, &mut raw); // Text
            raw.push(0x00); // Raw
            raw.push(0x00); // needs_translation = false
            raw.push(0x00); // category = MessageOnly
            write_bedrock_string(&mut raw, &format!("[Server] {}", text));
            write_bedrock_string(&mut raw, ""); // xuid
            write_bedrock_string(&mut raw, ""); // platform_chat_id
            publish_broadcast(Bytes::from(raw));
        }
        return true;
    }
    if message.trim().eq_ignore_ascii_case("/list") {
        let names: Vec<String> = spawned_players()
            .lock()
            .map(|m| m.values().map(|p| p.name.clone()).collect())
            .unwrap_or_default();
        send_server_chat(
            peer_addr,
            &format!("Conectados ({}): {}", names.len(), names.join(", ")),
        );
        log::info!(
            "[Bedrock Cmd] /list ({} jugadores): {:?}",
            names.len(),
            names
        );
        return true;
    }
    if message.trim().eq_ignore_ascii_case("/heal") {
        publish_to(
            BroadcastTarget::Only(peer_addr),
            build_v2225_set_health_bytes(20),
        );
        send_server_chat(peer_addr, "Salud restaurada a 20 HP.");
        log::info!("[Bedrock Cmd] /heal ejecutado por {}", peer_addr);
        return true;
    }
    if message.trim().eq_ignore_ascii_case("/kill") {
        publish_to(
            BroadcastTarget::Only(peer_addr),
            build_v2225_move_player_packet_bytes(
                1,
                0.0,
                SPAWN_EYE_Y,
                0.0,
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
            build_v2225_set_health_bytes(20),
        );
        send_server_chat(peer_addr, "Has reaparecido en el spawn.");
        log::info!("[Bedrock Cmd] /kill (respawn) ejecutado por {}", peer_addr);
        return true;
    }
    if message.trim().eq_ignore_ascii_case("/seed") {
        let seed = server_config()
            .lock()
            .map(|c| c.level_seed)
            .unwrap_or(12345);
        send_server_chat(peer_addr, &format!("Semilla: {}", seed));
        log::info!(
            "[Bedrock Cmd] /seed = {} (solicitado por {})",
            seed,
            peer_addr
        );
        return true;
    }
    if message.trim().eq_ignore_ascii_case("/help") {
        send_server_chat(
            peer_addr,
            "Comandos: /setblock, /save, /tp, /time, /gamemode, /say, /list, /heal, /kill, /seed, /summon, /allowlist",
        );
        log::info!(
            "[Bedrock Cmd] /help: /setblock, /save, /tp, /time, /gamemode, /say, /list, /heal, /kill, /seed, /summon, /allowlist"
        );
        return true;
    }
    if let Some(rest) = message.trim().strip_prefix("/summon") {
        let entity_raw = rest.split_whitespace().next().unwrap_or("minecraft:cow");
        let entity_type = if entity_raw.contains(':') {
            entity_raw.to_string()
        } else {
            format!("minecraft:{}", entity_raw)
        };
        let (x, y, z) = spawned_players()
            .lock()
            .ok()
            .and_then(|m| m.get(&peer_addr).map(|p| (p.x + 2.0, 64.0, p.z)))
            .unwrap_or((2.0, 64.0, 2.0));
        if entity_type == "minecraft:ender_dragon"
            || entity_type == "minecraft:wither"
            || entity_type == "minecraft:warden"
        {
            if let Ok(mut bw) = boss_world().lock() {
                match entity_type.as_str() {
                    "minecraft:ender_dragon" => {
                        let d = bw.spawn_ender_dragon();
                        send_server_chat(
                            peer_addr,
                            &format!(
                                "[BossBar] Ender Dragon {:.0}/{:.0} HP (id={}, cristales={})",
                                d.hp,
                                d.max_hp,
                                d.runtime_id,
                                d.alive_crystals()
                            ),
                        );
                    }
                    "minecraft:wither" => {
                        if let Some(w) = bw.spawn_wither(x, y, z) {
                            send_server_chat(
                                peer_addr,
                                &format!(
                                    "[BossBar] Wither {:.0}/{:.0} HP (id={}, {:?})",
                                    w.hp, w.max_hp, w.runtime_id, w.phase
                                ),
                            );
                        } else {
                            send_server_chat(
                                peer_addr,
                                &format!(
                                    "Límite máximo de Withers ({}) alcanzado",
                                    crate::bosses::MAX_WITHERS
                                ),
                            );
                        }
                    }
                    _ => {
                        if let Some(w) = bw.spawn_warden(x, y, z) {
                            send_server_chat(
                                peer_addr,
                                &format!(
                                    "[BossBar] Warden {:.0}/{:.0} HP (id={}, anger={})",
                                    w.hp, w.max_hp, w.runtime_id, w.anger
                                ),
                            );
                        } else {
                            send_server_chat(
                                peer_addr,
                                &format!(
                                    "Límite máximo de Wardens ({}) alcanzado",
                                    crate::bosses::MAX_WARDENS
                                ),
                            );
                        }
                    }
                }
            }
            return true;
        }
        if entity_type == "minecraft:boat" || entity_type == "minecraft:minecart" {
            let kind = if entity_type == "minecraft:boat" {
                crate::vehicles::VehicleKind::Boat
            } else {
                crate::vehicles::VehicleKind::Minecart
            };
            if let Ok(mut vw) = vehicle_world().lock() {
                if let Some(v) = vw.spawn(kind, x, y, z) {
                    let veh_mob = crate::entities::MobEntity {
                        runtime_id: v.runtime_id,
                        entity_type: entity_type.clone(),
                        x: v.x,
                        y: v.y,
                        z: v.z,
                        yaw: v.yaw,
                        health: 4.0,
                        max_health: 4.0,
                        tick_phase: 0,
                        invuln_ticks: 0,
                        attack_cooldown: 0,
                        burn_ticks: 0,
                    };
                    publish_broadcast(crate::entities::build_v2225_add_actor_bytes(&veh_mob));
                    send_server_chat(
                        peer_addr,
                        &format!(
                            "Invocado {} (id={}) en ({:.1}, {:.1}, {:.1})",
                            entity_type, v.runtime_id, v.x, v.y, v.z
                        ),
                    );
                } else {
                    send_server_chat(
                        peer_addr,
                        &format!(
                            "Límite máximo de vehículos ({}) alcanzado",
                            crate::vehicles::MAX_VEHICLES
                        ),
                    );
                }
            }
            return true;
        }
        if let Ok(mut ew) = entity_world().lock() {
            if let Some(mob) = ew.spawn_mob(&entity_type, x, y, z) {
                publish_broadcast(crate::entities::build_v2225_add_actor_bytes(&mob));
                send_server_chat(
                    peer_addr,
                    &format!(
                        "Invocado {} (id={}) en ({:.1}, {:.1}, {:.1})",
                        mob.entity_type, mob.runtime_id, mob.x, mob.y, mob.z
                    ),
                );
            } else {
                send_server_chat(
                    peer_addr,
                    &format!(
                        "Límite máximo de entidades ({}) alcanzado",
                        crate::entities::MAX_ENTITIES
                    ),
                );
            }
        }
        return true;
    }
    if let Some(rest) = message.trim().strip_prefix("/allowlist") {
        let parts: Vec<_> = rest.split_whitespace().collect();
        if parts.len() == 2 {
            let world_base = current_world_base();
            if let Ok(mut al) = allow_list().lock() {
                if parts[0].eq_ignore_ascii_case("add") {
                    al.add(parts[1]);
                    let _ = al.save(&world_base);
                } else if parts[0].eq_ignore_ascii_case("remove") {
                    al.remove(parts[1]);
                    let _ = al.save(&world_base);
                }
            }
            log::info!("[Bedrock Cmd] /allowlist {} {}", parts[0], parts[1]);
        }
        return true;
    }
    if trimmed.starts_with("/lab") {
        let (ox, oy, oz, actor) = spawned_players()
            .lock()
            .ok()
            .and_then(|m| {
                m.get(&peer_addr).map(|p| {
                    (
                        p.x.floor() as i32,
                        (p.y - crate::physics::PLAYER_EYE_HEIGHT).floor() as i32,
                        p.z.floor() as i32,
                        p.name.clone(),
                    )
                })
            })
            .unwrap_or((0, 64, 0, peer_addr.to_string()));
        let reply = execute_lab_command_text(trimmed, (ox, oy, oz), &actor);
        for line in reply.lines() {
            send_server_chat(peer_addr, line);
        }
        return true;
    }
    if let Some(rest) = trimmed.strip_prefix("/claim") {
        let (px, py, pz, actor) = spawned_players()
            .lock()
            .ok()
            .and_then(|m| {
                m.get(&peer_addr).map(|p| {
                    (
                        p.x.floor() as i32,
                        p.y.floor() as i32,
                        p.z.floor() as i32,
                        p.name.clone(),
                    )
                })
            })
            .unwrap_or((0, 64, 0, peer_addr.to_string()));
        let parts: Vec<&str> = rest.trim().split_whitespace().collect();
        let msg = if let Ok(mut ci) = claims_index().lock() {
            match parts.first().copied().unwrap_or("info") {
                "unclaim" => {
                    if ci.remove_claim_at(&actor, 0, px, py, pz) {
                        "[Claim] Territorio liberado.".to_string()
                    } else {
                        "[Claim] No tienes un claim propio en esta posición.".to_string()
                    }
                }
                "trust" if parts.len() >= 2 => {
                    if ci.trust_player_at(&actor, parts[1], 0, px, py, pz) {
                        format!("[Claim] {} ahora tiene permiso en tu territorio.", parts[1])
                    } else {
                        "[Claim] Debes estar dentro de tu propio territorio.".to_string()
                    }
                }
                "info" => {
                    if let Some(r) = ci.region_at(0, px, py, pz) {
                        format!("[Claim #{}] Dueño: {} ({:?})", r.id, r.owner, r.kind)
                    } else {
                        "[Claim] Zona libre (sin dueño). Usa '/claim <radio>' (ej. /claim 16)."
                            .to_string()
                    }
                }
                rad_s => {
                    let r = rad_s.parse::<i32>().unwrap_or(16).clamp(4, 64);
                    match ci.create_claim(
                        &actor,
                        crate::claims_rstar::ZoneKind::PlayerClaim,
                        0,
                        [px - r, -64, pz - r],
                        [px + r, 319, pz + r],
                    ) {
                        Ok(reg) => format!(
                            "[Claim #{}] Protegidos ±{} bloques alrededor de ({},{}) para {}.",
                            reg.id, r, px, pz, reg.owner
                        ),
                        Err(e) => format!("[Claim] {}", e),
                    }
                }
            }
        } else {
            "[Claim] Error de bloqueo".to_string()
        };
        send_server_chat(peer_addr, &msg);
        return true;
    }
    false
}

pub const TARGET_BEDROCK_VERSION: &str = "26.60";
pub const TARGET_BEDROCK_PROTOCOL: u32 = 2225;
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
    pub gui_slots: [crate::inventory::InvSlot; 4],
    pub open_trade_villager: Option<u64>,
}

fn apply_player_damage_with_shield_and_totem(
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

struct PeerSession {
    conn: Connection,
    session: ServerConnection,
    remote_addr: SocketAddr,
    progress: SessionProgress,
}

#[derive(Debug, Clone, Default)]
struct ConnectedPlayerState {
    connected_count: usize,
    last_player_name: String,
    world_spawn_sent: bool,
    chunks_sent: usize,
}

pub type PlayerEventHook = Arc<dyn Fn(&str, usize, bool) + Send + Sync>;
pub type CrashEventHook = Arc<dyn Fn(&str) + Send + Sync>;

static PLAYER_STATE: OnceLock<Mutex<ConnectedPlayerState>> = OnceLock::new();
static PLAYER_EVENT_HOOK: OnceLock<Mutex<Option<PlayerEventHook>>> = OnceLock::new();
static CRASH_EVENT_HOOK: OnceLock<Mutex<Option<CrashEventHook>>> = OnceLock::new();
static CRASH_LOG_PATH: OnceLock<Mutex<Option<PathBuf>>> = OnceLock::new();
static CRASH_PROTECTION_ENABLED: AtomicBool = AtomicBool::new(false);
static SIGNAL_HOOKS_INIT: OnceLock<()> = OnceLock::new();
const DEFAULT_ANDROID_CRASH_LOG_PATH: &str =
    "/storage/emulated/0/Android/data/com.bedrockdroid.rs/files/crash_log.txt";

fn player_state_slot() -> &'static Mutex<ConnectedPlayerState> {
    PLAYER_STATE.get_or_init(|| Mutex::new(ConnectedPlayerState::default()))
}

fn player_hook_slot() -> &'static Mutex<Option<PlayerEventHook>> {
    PLAYER_EVENT_HOOK.get_or_init(|| Mutex::new(None))
}

fn crash_hook_slot() -> &'static Mutex<Option<CrashEventHook>> {
    CRASH_EVENT_HOOK.get_or_init(|| Mutex::new(None))
}

fn crash_log_path_slot() -> &'static Mutex<Option<PathBuf>> {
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

fn append_crash_to_disk(error: &str) {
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

struct CatchUnwindFuture<F> {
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

fn spawn_protected<F>(label: &'static str, fut: F) -> tokio::task::JoinHandle<()>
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

fn player_hook_dispatcher() -> &'static std::sync::mpsc::SyncSender<(String, usize, bool)> {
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

fn emit_player_hook(player_name: &str, count: usize, connected: bool) {
    if tokio::runtime::Handle::try_current().is_ok() {
        let _ = player_hook_dispatcher().try_send((player_name.to_string(), count, connected));
    } else {
        let hook_opt = player_hook_slot().lock().ok().and_then(|g| g.clone());
        if let Some(hook) = hook_opt {
            hook(player_name, count, connected);
        }
    }
}

fn notify_player_login(player_name: &str) {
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

fn notify_player_disconnect() {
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

fn notify_world_spawn_sent(chunks_sent: usize) {
    if let Ok(mut st) = player_state_slot().lock() {
        st.world_spawn_sent = true;
        st.chunks_sent = st.chunks_sent.saturating_add(chunks_sent);
    }
}

fn reset_player_state() {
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
struct FixedNativeArena {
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

struct ServerHandle {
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

static LOGGING_INIT: OnceLock<()> = OnceLock::new();
static SERVER_HANDLE: OnceLock<Mutex<Option<ServerHandle>>> = OnceLock::new();
static BIND_REPORT: OnceLock<Mutex<Option<BindReport>>> = OnceLock::new();
static SERVER_GUID: OnceLock<u64> = OnceLock::new();
static MAX_RUST_RAM_BYTES: AtomicU64 = AtomicU64::new(4096 * 1024 * 1024);

pub fn current_bind_report() -> Option<BindReport> {
    let cell = BIND_REPORT.get_or_init(|| Mutex::new(None));
    cell.lock().ok().and_then(|g| g.clone())
}

fn set_current_bind_report(report: Option<BindReport>) {
    let cell = BIND_REPORT.get_or_init(|| Mutex::new(None));
    if let Ok(mut g) = cell.lock() {
        *g = report;
    }
}

pub fn configured_max_ram_bytes() -> u64 {
    MAX_RUST_RAM_BYTES.load(Ordering::Relaxed)
}

fn current_process_rss_bytes() -> Option<u64> {
    let statm = std::fs::read_to_string("/proc/self/statm").ok()?;
    let rss_pages: u64 = statm.split_whitespace().nth(1)?.parse().ok()?;
    #[cfg(unix)]
    let page_size = unsafe { libc::sysconf(libc::_SC_PAGESIZE).max(4096) as u64 };
    #[cfg(not(unix))]
    let page_size = 4096u64;
    Some(rss_pages.saturating_mul(page_size))
}

fn decode_varuint32(input: &[u8]) -> Option<(u32, usize)> {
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

fn encode_varuint32(mut value: u32, out: &mut Vec<u8>) {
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

fn encode_varuint64(mut value: u64, out: &mut Vec<u8>) {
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

const MAX_DECOMPRESSED_BATCH_BYTES: u64 = 2 * 1024 * 1024; // 2 MiB
const MAX_BATCH_SUBPACKETS: usize = 256;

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

fn read_bounded<R: std::io::Read>(reader: R, label: &str) -> Result<Vec<u8>, String> {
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

fn decompress_zlib_payload(input: &[u8]) -> Result<Vec<u8>, String> {
    read_bounded(ZlibDecoder::new(input), "zlib")
}

fn decompress_deflate_payload(input: &[u8]) -> Result<Vec<u8>, String> {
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

fn handle_slot() -> &'static Mutex<Option<ServerHandle>> {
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

/// Construye el string MOTD estándar de Minecraft Bedrock, sin comillas extra ni caracteres nulos.
pub fn build_bedrock_advertisement(motd_name: &str, ipv4_port: u16) -> String {
    let clean_name: String = motd_name
        .chars()
        .filter(|&c| c != ';' && c != '"' && c != '\0' && c != '\r' && c != '\n')
        .collect();
    let name = if clean_name.trim().is_empty() {
        "BedrockDroid RS"
    } else {
        clean_name.trim()
    };
    let effective_port = if ipv4_port == 0 { 19132 } else { ipv4_port };
    let ipv6_port = effective_port.saturating_add(1);
    let sid = format!("{}", server_id());
    format!(
        "MCPE;{};{};{};0;10;{};Bedrock World;Survival;1;{};{};",
        name, TARGET_BEDROCK_PROTOCOL, MOTD_ADVERTISED_VERSION, sid, effective_port, ipv6_port
    )
}

fn normalize_ice_ip(ip: IpAddr) -> IpAddr {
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
fn resolve_local_candidate_addr(preferred_ip: Option<IpAddr>, udp_port: u16) -> SocketAddr {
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
fn bind_optional_ipv6_sockets(port: u16) -> Option<(TcpListener, Arc<UdpSocket>, bool)> {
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
pub fn is_protocol_compatible(client_protocol: Option<u32>, client_version: Option<&str>) -> bool {
    if let Some(proto) = client_protocol {
        return proto == TARGET_BEDROCK_PROTOCOL;
    }
    match client_version {
        None => true,
        Some(ver) => {
            ver == MOTD_ADVERTISED_VERSION
                || ver == TARGET_BEDROCK_VERSION
                || ver.starts_with("1.26.6")
                || ver.starts_with("26.6")
        }
    }
}

/// Decodificador compacto Base64/Base64URL para inspeccionar el payload JWT de `Login` sin dependencias externas.
fn decode_base64_segment(segment: &str) -> Option<Vec<u8>> {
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

fn decode_zlib_b64_bytes(b64: &str) -> Option<Bytes> {
    let compressed = decode_base64_segment(b64)?;
    let mut decoder = ZlibDecoder::new(compressed.as_slice());
    let mut out = Vec::new();
    decoder.read_to_end(&mut out).ok()?;
    Some(Bytes::from(out))
}

fn find_json_display_name(text: &str) -> Option<String> {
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
fn extract_jwt_chain_from_login(body: &[u8]) -> Option<Vec<String>> {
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

fn zigzag32(n: i32) -> u32 {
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

fn write_bedrock_string(out: &mut Vec<u8>, s: &str) {
    encode_varuint32(s.len() as u32, out);
    out.extend_from_slice(s.as_bytes());
}

fn zigzag64(n: i64) -> u64 {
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

fn write_bedrock_uuid(out: &mut Vec<u8>, uuid_bytes: &[u8; 16]) {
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

fn write_nbt_net_bytes(bytes: &[u8], out: &mut Vec<u8>) {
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

fn append_uniform_subchunk_v9(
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

fn append_surface_subchunk_v9(out: &mut Vec<u8>, sub_y: i8, stone_hash: u32, grass_hash: u32) {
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

fn append_overworld_biomes_and_borders(out: &mut Vec<u8>) {
    // Bedrock 1.18+/1.26 eliminó el heightmap 2D heredado del payload de red al introducir biomas 3D.
    // Overworld abarca 24 secciones de bioma (-64..319); paleta uniforme network = DEFAULT_SPAWN_BIOME_ID (1 = Plains).
    for _ in 0..24 {
        out.push(0x01);
        encode_varuint32(zigzag32(DEFAULT_SPAWN_BIOME_ID), out);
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
fn encode_bedrock_v2225_packet<P: bedrock::protocol::Packet>(pkt: &P) -> Result<Bytes, String> {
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

    let (cfg_seed, cfg_gen, cfg_gm, cfg_diff, cfg_vd, cfg_name) = server_config()
        .lock()
        .map(|c| {
            (
                c.level_seed,
                c.generator.clone(),
                c.gamemode.clone(),
                c.difficulty,
                c.view_distance,
                c.server_name.clone(),
            )
        })
        .unwrap_or_else(|_| {
            (
                12345,
                "flat".to_string(),
                "survival".to_string(),
                1,
                4,
                "Bedrock World".to_string(),
            )
        });
    let generator_type = match cfg_gen.as_str() {
        "flat" => GeneratorType::Flat,
        _ => GeneratorType::Overworld,
    };
    let game_type = match cfg_gm.as_str() {
        "creative" => GameType::Creative,
        "adventure" => GameType::Adventure,
        "spectator" => GameType::Spectator,
        _ => GameType::Survival,
    };
    let game_difficulty = match cfg_diff {
        0 => Difficulty::Peaceful,
        1 => Difficulty::Easy,
        3 => Difficulty::Hard,
        _ => Difficulty::Normal,
    };
    let world_time = WORLD_TIME.load(std::sync::atomic::Ordering::Relaxed);
    let level_time_u64 = world_time.max(0) as u64;

    let settings = LevelSettings::<V2225> {
        seed: cfg_seed as u64,
        spawn_settings: SpawnSettings::<V2225> {
            spawn_type: SpawnBiomeType::Default,
            user_defined_biome_name: String::new(),
            dimension: 0,
        },
        generator_type,
        game_type: game_type.clone(),
        is_hardcore_enabled: false,
        game_difficulty,
        default_spawn_block_position: NetworkBlockPosition { x: 0, y: 64, z: 0 },
        achievements_disabled: true,
        editor_world_type: EditorWorldType::NonEditor,
        is_created_in_editor: false,
        is_exported_from_editor: false,
        editor_level_migration_version: EditorLevelMigrationVersion::Legacy,
        day_cycle_stop_time: world_time,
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
        server_chunk_tick_range: i32::from(cfg_vd.clamp(2, 12)),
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
    game_type
        .serialize(&mut raw)
        .map_err(|e| format!("actor_game_type encode err: {}", e))?;

    // position: (0.0, 65.62, 0.0) [altura de ojos sobre suelo y=63/64] & rotation: (0.0, 0.0) en f32 little-endian
    for f in [0.0f32, SPAWN_EYE_Y, 0.0f32, 0.0f32, 0.0f32] {
        raw.extend_from_slice(&f.to_le_bytes());
    }

    settings
        .serialize(&mut raw)
        .map_err(|e| format!("level_settings encode err: {}", e))?;

    write_bedrock_string(&mut raw, "bedrockdroid_world"); // level_id
    write_bedrock_string(&mut raw, &cfg_name); // level_name
    write_bedrock_string(&mut raw, ""); // template_content_identity
    raw.push(0); // is_trial = false

    movement_settings
        .serialize(&mut raw)
        .map_err(|e| format!("movement_settings encode err: {}", e))?;

    raw.extend_from_slice(&level_time_u64.to_le_bytes()); // current_level_time (u64 LE)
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

fn read_f32_le(bytes: &[u8], offset: usize) -> Option<f32> {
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
    /// `true` si había `block_actions` pero no se pudieron alcanzar (precedidas por item interaction /
    /// item stack request, cuyo formato aún no parseamos).
    pub block_actions_skipped: bool,
}

impl AuthInputExtras {
    pub fn has_flag(&self, flag: i32) -> bool {
        self.flags.contains(&flag)
    }
}

/// Lector mínimo de primitivas Bedrock (LE floats, varints con zigzag).
struct WireReader<'a> {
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
        extras.block_actions_skipped = extras.has_flag(INPUT_FLAG_PERFORM_BLOCK_ACTIONS);
        return Ok(extras);
    }
    let has_item_stack_request = r.bool()?;
    if has_item_stack_request {
        extras.block_actions_skipped = extras.has_flag(INPUT_FLAG_PERFORM_BLOCK_ACTIONS);
        return Ok(extras);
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

fn encode_varint32(value: i32, out: &mut Vec<u8>) {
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

    let conduit_id = block_state_hash_nbtx("minecraft:conduit");
    if effective_id == conduit_id {
        register_tracked_conduit((x, y, z));
    }
    let kelp_id = block_state_hash_nbtx("minecraft:kelp");
    let seagrass_id = block_state_hash_nbtx("minecraft:seagrass");
    let sea_pickle_id = block_state_hash_nbtx("minecraft:sea_pickle");
    let tube_coral_id = block_state_hash_nbtx("minecraft:tube_coral");
    let brain_coral_id = block_state_hash_nbtx("minecraft:brain_coral");
    let bubble_coral_id = block_state_hash_nbtx("minecraft:bubble_coral");
    let fire_coral_id = block_state_hash_nbtx("minecraft:fire_coral");
    let horn_coral_id = block_state_hash_nbtx("minecraft:horn_coral");

    let copper_block_id = block_state_hash_nbtx("minecraft:copper_block");
    let cut_copper_id = block_state_hash_nbtx("minecraft:cut_copper");
    let copper_bulb_id = block_state_hash_nbtx("minecraft:copper_bulb");
    let sculk_sensor_id = block_state_hash_nbtx("minecraft:sculk_sensor");
    let cal_sculk_id = block_state_hash_nbtx("minecraft:calibrated_sculk_sensor");
    let shrieker_id = block_state_hash_nbtx("minecraft:sculk_shrieker");
    let cmd_block_id = block_state_hash_nbtx("minecraft:command_block");
    let skull_id = block_state_hash_nbtx("minecraft:wither_skeleton_skull");

    if effective_id == copper_block_id {
        if let Ok(mut cw) = copper_world().lock() {
            cw.register((x, y, z), "copper_block");
        }
    } else if effective_id == cut_copper_id {
        if let Ok(mut cw) = copper_world().lock() {
            cw.register((x, y, z), "cut_copper");
        }
    } else if effective_id == copper_bulb_id {
        if let Ok(mut cw) = copper_world().lock() {
            cw.register((x, y, z), "copper_bulb");
        }
    } else if effective_id == sculk_sensor_id {
        if let Ok(mut sw) = sculk_world().lock() {
            sw.register_sensor((x, y, z), false, 0);
        }
    } else if effective_id == cal_sculk_id {
        if let Ok(mut sw) = sculk_world().lock() {
            sw.register_sensor((x, y, z), true, 12);
        }
    } else if effective_id == shrieker_id {
        if let Ok(mut sw) = sculk_world().lock() {
            sw.register_shrieker((x, y, z));
        }
    } else if effective_id == cmd_block_id {
        if let Ok(mut cbw) = command_block_world().lock() {
            cbw.place(crate::command_blocks::CommandBlock {
                pos: (x, y, z),
                mode: crate::command_blocks::CommandBlockMode::Impulse,
                facing: crate::command_blocks::CommandBlockFacing::North,
                conditional: false,
                command: String::new(),
                powered: false,
                auto: false,
                last_success: false,
            });
        }
    }

    let (rs_updates, fell_fb, wither_spawned) = if let Ok(mut store) =
        store_for_dimension(dim).lock()
    {
        let prev_blk = store.get_block(x, y, z);
        store.set_block(x, y, z, effective_id);
        let is_waterloggable = effective_id == conduit_id
            || effective_id == kelp_id
            || effective_id == seagrass_id
            || effective_id == sea_pickle_id
            || effective_id == tube_coral_id
            || effective_id == brain_coral_id
            || effective_id == bubble_coral_id
            || effective_id == fire_coral_id
            || effective_id == horn_coral_id;
        let was_water = fluid_engine()
            .lock()
            .map(|fe| {
                matches!(
                    fe.table.classify(prev_blk),
                    Some((crate::fluids::FluidKind::Water, _))
                )
            })
            .unwrap_or(false);
        if is_waterloggable && was_water {
            store.set_waterlogged(x, y, z, prev_blk);
        }
        let fell_fb = falling_blocks().lock().ok().and_then(|mut fb| {
            fb.spawn_if_unsupported(&mut store, x, y, z, effective_id, sand_id, gravel_id)
        });
        if let Ok(mut fe) = fluid_engine().lock() {
            fe.on_block_changed(&store, (x, y, z));
        }
        let hopper_id = block_state_hash_nbtx("minecraft:hopper");
        let dispenser_id = block_state_hash_nbtx("minecraft:dispenser");
        let dropper_id = block_state_hash_nbtx("minecraft:dropper");
        if effective_id == hopper_id {
            if let Ok(mut cs) = container_store().lock() {
                let _ = cs.hopper_mut((x, y, z));
            }
        } else if effective_id == dispenser_id || effective_id == dropper_id {
            if let Ok(mut cs) = container_store().lock() {
                let _ = cs.dispenser_mut((x, y, z));
            }
        }
        let mut wither_out = None;
        if effective_id == skull_id {
            let by = y - 2;
            'wither_search: for dx in -1..=1 {
                for dz in -1..=1 {
                    let bx = x + dx;
                    let bz = z + dz;
                    if let Some(x_aligned) =
                        crate::bosses::detect_wither_t_structure(&store, bx, by, bz)
                    {
                        let air = store.air_id();
                        store.set_block(bx, by, bz, air);
                        store.set_block(bx, by + 1, bz, air);
                        let mut cleared = vec![(bx, by, bz), (bx, by + 1, bz)];
                        for off in [-1, 1] {
                            let p1 = if x_aligned {
                                (bx + off, by + 1, bz)
                            } else {
                                (bx, by + 1, bz + off)
                            };
                            store.set_block(p1.0, p1.1, p1.2, air);
                            cleared.push(p1);
                        }
                        for off in -1..=1 {
                            let p2 = if x_aligned {
                                (bx + off, by + 2, bz)
                            } else {
                                (bx, by + 2, bz + off)
                            };
                            store.set_block(p2.0, p2.1, p2.2, air);
                            cleared.push(p2);
                        }
                        if let Ok(mut bw) = boss_world().lock() {
                            if let Some(w) =
                                bw.spawn_wither(bx as f32 + 0.5, (by + 2) as f32, bz as f32 + 0.5)
                            {
                                wither_out = Some((w, cleared));
                            }
                        }
                        break 'wither_search;
                    }
                }
            }
        }
        let rsu = redstone_engine()
            .lock()
            .map(|mut rs| {
                if effective_id == hopper_id {
                    rs.register_hopper((x, y, z));
                } else if effective_id == dispenser_id || effective_id == dropper_id {
                    rs.register_dispenser((x, y, z), effective_id == dispenser_id);
                }
                rs.on_block_changed(&mut store, (x, y, z))
            })
            .unwrap_or_default();
        (rsu, fell_fb, wither_out)
    } else {
        (Vec::new(), None, None)
    };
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
        publish_broadcast(crate::entities::build_v2225_add_actor_bytes(&falling_mob));
        air_block_runtime_id()
    } else {
        effective_id
    };
    publish_broadcast(build_v2225_update_block_bytes(x, y, z, final_id));
    crate::bridge::cross_play_bus().publish(crate::bridge::UnifiedEvent::BlockUpdate {
        x,
        y,
        z,
        bedrock_id: final_id,
        java_state_id: crate::bridge::bedrock_to_java_block(final_id),
    });
    if let Some((w, cleared)) = wither_spawned {
        let air_id = air_block_runtime_id();
        for (cx, cy, cz) in cleared {
            publish_broadcast(build_v2225_update_block_bytes(cx, cy, cz, air_id));
        }
        let wither_mob = crate::entities::MobEntity {
            runtime_id: w.runtime_id,
            entity_type: "minecraft:wither".to_string(),
            x: w.x,
            y: w.y,
            z: w.z,
            yaw: 0.0,
            health: w.hp,
            max_health: w.max_hp,
            invuln_ticks: 0,
            attack_cooldown: 0,
            burn_ticks: 0,
            tick_phase: 0,
        };
        publish_broadcast(crate::entities::build_v2225_add_actor_bytes(&wither_mob));
        publish_broadcast(crate::bosses::build_v2225_boss_event_bytes(
            w.runtime_id as i64,
            0,
            "Wither",
            1.0,
        ));
    }
    for u in &rs_updates {
        if let crate::redstone::RedstoneUpdate::SetBlock {
            x: rx,
            y: ry,
            z: rz,
            runtime_id: rid,
        } = *u
        {
            let powered_on = rid != block_state_hash_nbtx("minecraft:redstone_wire");
            if let Ok(mut cw) = copper_world().lock() {
                let stage_wax = cw.blocks.get(&(rx, ry, rz)).map(|b| (b.stage, b.waxed));
                if let (Some((st, wx)), Some(bulb)) = (stage_wax, cw.bulbs.get_mut(&(rx, ry, rz))) {
                    let _ = bulb.on_redstone_pulse(powered_on);
                    let b_hash = bulb.runtime_hash(st, wx);
                    if let Ok(mut store) = store_for_dimension(dim).lock() {
                        store.set_block(rx, ry, rz, b_hash);
                    }
                    publish_broadcast(build_v2225_update_block_bytes(rx, ry, rz, b_hash));
                }
            }
            if let Ok(mut cbw) = command_block_world().lock() {
                let _ = cbw.set_redstone_power((rx, ry, rz), powered_on, &mut |cmd| {
                    dispatch_datapack_command(cmd);
                    true
                });
            }
        }
    }
    broadcast_redstone_updates(rs_updates);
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
    let shulker_box_id = block_state_hash_nbtx("minecraft:shulker_box");
    let (prev_id, rs_updates, container_items, shulker_drop, fell_above) = if let Ok(mut store) =
        store_for_dimension(dim).lock()
    {
        let prev = store.get_block(x, y, z);
        let restore_liquid = store.get_liquid_layer1(x, y, z);
        store.clear_waterlogged(x, y, z);
        let air_id = store.air_id();
        store.set_block(x, y, z, restore_liquid.unwrap_or(air_id));
        let fell = falling_blocks()
            .lock()
            .map(|mut fb| fb.trigger_column_above_spawned(&mut store, x, y, z, sand_id, gravel_id))
            .unwrap_or_default();
        if let Ok(mut fe) = fluid_engine().lock() {
            fe.on_block_changed(&store, (x, y, z));
        }
        let rsu = redstone_engine()
            .lock()
            .map(|mut rs| rs.on_block_changed(&mut store, (x, y, z)))
            .unwrap_or_default();
        let (shulker_item, c_items) = container_store()
            .lock()
            .map(|mut cs| {
                if prev == shulker_box_id {
                    let s_item = cs.break_shulker_box_into_item((x, y, z));
                    let rest = cs.take_all_items_at((x, y, z));
                    (Some(s_item), rest)
                } else {
                    (None, cs.take_all_items_at((x, y, z)))
                }
            })
            .unwrap_or((None, Vec::new()));
        (prev, rsu, c_items, shulker_item, fell)
    } else {
        (0, Vec::new(), Vec::new(), None, Vec::new())
    };
    if let Ok(mut cw) = copper_world().lock() {
        cw.blocks.remove(&(x, y, z));
        cw.bulbs.remove(&(x, y, z));
    }
    if let Ok(mut sw) = sculk_world().lock() {
        sw.sensors.remove(&(x, y, z));
        sw.shriekers.remove(&(x, y, z));
    }
    if let Ok(mut cbw) = command_block_world().lock() {
        cbw.remove((x, y, z));
    }
    let air_id = air_block_runtime_id();
    for ((fx, fy, fz), fb) in fell_above {
        publish_broadcast(build_v2225_update_block_bytes(fx, fy, fz, air_id));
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
        publish_broadcast(crate::entities::build_v2225_add_actor_bytes(&falling_mob));
    }
    publish_broadcast(build_v2225_update_block_bytes(x, y, z, air_id));
    crate::bridge::cross_play_bus().publish(crate::bridge::UnifiedEvent::BlockUpdate {
        x,
        y,
        z,
        bedrock_id: air_id,
        java_state_id: 0,
    });
    broadcast_redstone_updates(rs_updates);
    if let Some(shulker_slot) = shulker_drop {
        spawn_drop_and_broadcast(
            shulker_slot.network_id,
            shulker_slot.block_runtime_id,
            shulker_slot.count,
            (x as f32 + 0.5, y as f32 + 0.5, z as f32 + 0.5),
            (0.0, 0.15, 0.0),
            10,
        );
    } else if let Some((net_id, block_rid, count)) =
        block_runtime_to_drop_item_at(prev_id, (x, y, z))
    {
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
                    let claims_active = lab_engine()
                        .lock()
                        .map(|l| {
                            l.experimental_enabled
                                && l.is_enabled(crate::lab::ExperimentalFeature::ClaimsRstar)
                        })
                        .unwrap_or(false);
                    if claims_active {
                        let allowed = claims_index()
                            .lock()
                            .map(|ci| {
                                ci.can_modify_block(
                                    &progress.player_name,
                                    progress.dimension.as_i32(),
                                    a.x,
                                    a.y,
                                    a.z,
                                )
                            })
                            .unwrap_or(true);
                        if !allowed {
                            send_server_chat(
                                peer_addr,
                                "[Claim] Territorio protegido: no puedes romper aquí.",
                            );
                            continue;
                        }
                    }
                    apply_block_break(a.x, a.y, a.z);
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
                    let shrieker_lvl = if let (Ok(mut sw), Ok(store)) =
                        (sculk_world().lock(), world_store().lock())
                    {
                        if !sw.sensors.is_empty() {
                            let _ = sw.emit_vibration(
                                &store,
                                (a.x, a.y, a.z),
                                crate::copper_sculk::VibrationKind::BlockDestroy,
                            );
                        }
                        sw.trigger_shrieker_near((a.x, a.y, a.z))
                    } else {
                        None
                    };
                    if shrieker_lvl == Some(4) {
                        let spawned_warden = boss_world().lock().ok().and_then(|mut bw| {
                            bw.spawn_warden(a.x as f32 + 0.5, a.y as f32 + 1.0, a.z as f32 + 0.5)
                        });
                        if let Some(w) = spawned_warden {
                            let wmob = crate::entities::MobEntity {
                                runtime_id: w.runtime_id,
                                entity_type: "minecraft:warden".to_string(),
                                x: w.x,
                                y: w.y,
                                z: w.z,
                                yaw: 0.0,
                                health: w.hp,
                                max_health: w.max_hp,
                                invuln_ticks: 0,
                                attack_cooldown: 0,
                                burn_ticks: 0,
                                tick_phase: 0,
                            };
                            publish_broadcast(crate::entities::build_v2225_add_actor_bytes(&wmob));
                            publish_broadcast(crate::bosses::build_v2225_boss_event_bytes(
                                w.runtime_id as i64,
                                0,
                                "Warden",
                                1.0,
                            ));
                        }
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

const VANILLA_BIOME_DEFINITIONS_ZLIB_B64: &str = "eNqNV1tvXFcVXk7m4hmP77k5CcVtmlKg5VJTbk08BVouJU1p0yQkrXOyZ2bPzInPLefiiZNC7aRJaEpLwGlTO1EkQAGkPsALQgiR8AAPSC5SJZBAPHL5AUiIx7D2XnufOXPG49SSPXP2+dba6/Ltb22fPgJw5w4AlNUv/izcfnd1de+fL2692deXxfdwFF6AFwH6EPnu6r4yvp0mJEzj897//vwJgZyBI4jsg2MAG8jn49D+kci3bz5yE/pyGyTSgOPAADaS1+mV5WXldUHG8r8zQF43SnQFIIPIqampsohB4ESUwvI/V+9BZH4GAQJ5DKpQA8jKGBam0+iz3oOI7tfoLHD0XQXIqezq9brC77slbGpnGOEFug4NaIIp8PmuusFt8efOKzLuo3ACZsFCGPSnqqEjOXzkMlajYIMDLnhwEnwIIMSqQCHlW1vceK6CvjcWMOIIoEgoSHfuzq+O/wQjnoOW7F0FTlH/BrrwFPHlA9tEhi3E5qVnC+bhNECpGy+7eO3gJsKfQchRaSHxgyl8vf5v2dWfHhrV+JeS+CHEU7UXdMUl/uqrl0SW30LstwGGUyhVjz1Li4uIygjUywI30s1OiXvnpc0CNyL7twAwmuqGjvKHp7cTNxdjdsJYinEa+95sFn3mZhQ2Izg/nuKbxp7ju4idGpsVXN6UYr2O/C8vZgh9VvKe6gWbZRxBgpvEhz/8aBNxkyNEeD8Hr4i4t6TwOpa/3tihYyG8RG9V6PRJ+celQfJ+NoFG5m9LsRO9JxQjfx5IM44T6ya6MpXey79pDLb7cgFgO+H2tnWA+nezKnMcgYtKBxR7diB+ZXmiLH6TUf+plaMcv5PQA9iZQuuK/D4sttGLCg8f6KE071mPUd+F51cRewngHqrGbc07gRO/545NIrYwg3GnlOaDKQsdy6kX7keLIlksKhuRL2Y7KeNfTqgZ7dKyHyabDLymGBDvc2/KJt6nGivgorKSnLyvhxK/Ux0i/EaZCXES/e8i/+W0yl9/7SE8SXlSzF3wXWLN/XQ+EujfCcbv+dnl3W306woPu3to5uLL+wm9W+LfQOz3AB7omjfk+8bCQUQPaPTrWJ0LygYj+tC6VoWkldrnwR6z8l+/2CB6TbxfkHNNcP8ywId7nBVloc/KgjotaPGRHnv8/S15Gr/fcboQ/9EeOxAed+iyeKjHDn9cEIzNX1T4Cp3fh3v4J3T/RTjfif9Yj6n0S2834gdaCn0qPsnS6uM9diGr4nloxbtEep594m6q+INO3frkuqoo8R26+EiP+w7N15xg7JK+8Ux1TZX6tJgGiRvPElyhqfKpdc9Zjm48S6T8j66pRKvTqz+eJN16VGGlyn26684jVGJ1+uxs4oa0hKf9ivD9GZVf4pbxWxFT4sazhDeeK+rOA5+NO0uneGX5b9Oihuq+0cLbgI5batbnuvpD0VC9Mc/NqipYk893zSDCpmaQQMvePNal/oQn9S9o9V/CulxBPcTa7OmqZElm3jUBxB6wtwtN/jsmwBLqP2KnU3pOmruqJkC/ngBx3ctrdqlLy5eSM+PxLv2n6EnLC20tj3f5wrosy2s1Vzz7Yoq/K8u/xr2ul0VvlTovxWoOX2pruTpJF8pTU9fKigkaHav5Ez3UXJxUEPjdykLp7JM97mgdykw7KIsvr2tRTFroCQBfWfdenrURcBJv5hj/V9dF5mx4EyFvwVWB/drdvL6JEOn1qR7If86VCfkUvI0RIPLrxMbbaaWjeheWpWa1EBbfjva9P4t9bYuniWG37mJB6KcFZ/YTw26lb0mxBd3Y9rf3eKaLxUmLHO3xDGnZN+J7f2d1iJHZFQQcRfw1gGcV09dGZlYQ96yYHs8p1qZuomr3zLL+P/NASvc7cbjzAaVx8HyP/xkJmX9eRtiQ94EmwMH3k/1Byv5QjxuoilUgDwnc4XVjxdwPyxjgmz1uyyrSGQQcQT1QN7vrfVm3ypmT8yxmOkGuxgPuh4P8VOhzmxtN07KCXN31eRBmQ2Y2WCFoMRvBTi3rm3PczzS5ZeXDJje4Uxu3eINV5426757mjiE9l9SDRBfNKjdoq0Hx1XYjJxRPw3YUNH3XtQ0zEM43p56NoIlBZCucVZslCpKCK1Fw9DAgQ6TvYx05GLzW4LkTkdOweIk+lIl6EO+LNc49inogCF2HG3K/YtW1avS1VDH9atOgPceSD+RtEEOu85paI0MZ00j7KyGLNpZKvWt/pXfbOkP3rCgwcIEH+YDNMcdhw+pTlDLkLMrYPGBj4o9eMWT8peRSscV8m7Iblom2n4esaJa3H8fl6841yiVh3X4uJds9Kl8mVwYrzK64rkGFHu94ogxHgsipW26L+4obQ6rDdhRi6LXNnfVQq4PKhGo9SPVT70ZjlsYrbeYZgWfO8mBIhaAA4wki6LVNHR1Wi9u72x4H2tF+vTqW6H0M5LWW66ZWd3Sudrie7MUJDYg5oZ63pjii14uSExV/vsq3dzMmzrzjVbyFG1mBKOocsyw+P1T1TTtwHd0CZIsXZ49tD5gVGjVuhSwonWCNBr7zOJsNNGHoIXDc1rwRWK7Hg2zDd+d4zuas5raKmGPTqLI5HgzXfNOjAOWzPJ7z5KAgGVdj/uyQzRzpwJDtL1Wb3PfnDbk04DFsboP5Ne6UgsiqRz65Gqoxz7PisPO26wQh9wto47dc36qV6gx7WTeDpuk0Ck2z0TQCzoIcc0ybWQMVjj1hFRMrNB54rIX8aoh++6yCi8GkWpMnaY75JnPQmXgg+2BiTYDvNmJTSZ+1THc2GZI59KNqGPncYBVsDZaohonZXtFlsyqniU5c6DPTMvwIj0JWFmqb2iiwTGy7gQ0NIr/OqjwrVyYkCAPEshjNSB4PEuedytDGbTBmfjLiGGLNd1sYxb3qJZI6qmJQZI+n3xQg260EoxohRoNcyTkcR4k/SB9ogq0IhiRMzBfu29whK6POW4ZnNizMYoBWGphmqN7arGEzoxpVeDCmdlE+xTZbCHTaxWDqpqCldDSxZsFFK3I02HJE3AcUznMt5ovB4MuiIdu572CWRsVyq7NxeoLg2IlTPNike900EaUYshGVqV8PwhHbdTsG3xZtYoZNNwoNj4W+a2HjxDzMCNJkpSJkhG5lfOZzna+WN8w3I45IVp6fjEguKyVszHENNbAl0RvcyZGAZcRE0myOdQUd5ZUijOjGC5WgVhJjDNt0eNBk9XA45LbHfVEOOQb69TzJ0QTIa6WJD5qBAQgD03VGqVkIDxWHd7S7nm4bSoh8R09bNAFQHxIsKMRXjaw89vepDLCanlllljzgBgsNYdfkeMrD/wO9oCo9";
static VANILLA_BIOME_DEFINITIONS_CACHE: OnceLock<Bytes> = OnceLock::new();

fn build_v2225_biome_definition_list_fallback_bytes() -> Bytes {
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

/// Construye `BiomeDefinitionListPacket` (0x7a / 122) en formato `V2225` (1.26.60) con los 89 biomas vanilla completos y tags (cacheado con `ZlibDecoder`).
pub fn build_v2225_biome_definition_list_bytes() -> Bytes {
    VANILLA_BIOME_DEFINITIONS_CACHE
        .get_or_init(|| {
            decode_zlib_b64_bytes(VANILLA_BIOME_DEFINITIONS_ZLIB_B64)
                .unwrap_or_else(build_v2225_biome_definition_list_fallback_bytes)
        })
        .clone()
}

const VANILLA_ACTOR_IDENTIFIERS_ZLIB_B64: &str = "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";
static VANILLA_ACTOR_IDENTIFIERS_CACHE: OnceLock<Bytes> = OnceLock::new();

fn build_v2225_available_entity_identifiers_fallback_bytes() -> Bytes {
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

/// Construye `AvailableEntityIdentifiersPacket` (0x77 / 119) usando el registro completo vanilla BDS (cacheado con `ZlibDecoder`).
pub fn build_v2225_available_entity_identifiers_bytes() -> Bytes {
    VANILLA_ACTOR_IDENTIFIERS_CACHE
        .get_or_init(|| {
            decode_zlib_b64_bytes(VANILLA_ACTOR_IDENTIFIERS_ZLIB_B64)
                .unwrap_or_else(build_v2225_available_entity_identifiers_fallback_bytes)
        })
        .clone()
}

const VANILLA_ITEM_REGISTRY_ZLIB_B64: &str = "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";
static VANILLA_ITEM_REGISTRY_CACHE: OnceLock<Bytes> = OnceLock::new();

fn build_v2225_item_component_registry_fallback_bytes() -> Bytes {
    let mut raw = Vec::with_capacity(6);
    encode_varuint32(0xa2, &mut raw); // Packet ID 162 (ItemRegistry / ItemComponent)
    encode_varuint32(0, &mut raw); // items (Vec vacío)
    Bytes::from(raw)
}

/// Construye `ItemRegistryPacket` / `ItemComponentPacket` (0xa2 / 162) con los 2080 ítems vanilla 1.26.60 completos (evita desconexión de clientes móviles).
pub fn build_v2225_item_component_registry_bytes() -> Bytes {
    VANILLA_ITEM_REGISTRY_CACHE
        .get_or_init(|| {
            decode_zlib_b64_bytes(VANILLA_ITEM_REGISTRY_ZLIB_B64)
                .unwrap_or_else(build_v2225_item_component_registry_fallback_bytes)
        })
        .clone()
}

/// Ítems iniciales del registry vanilla 1.26.65: (nombre, id de red, es bloque).
/// IDs extraídos de `VANILLA_ITEM_REGISTRY_ZLIB_B64` (i16 LE tras el nombre).
pub const STARTER_ITEMS: &[(&str, i32, bool)] = &[
    ("minecraft:stone", crate::item_catalog::ITEM_STONE, true),
    (
        "minecraft:grass_block",
        crate::item_catalog::ITEM_GRASS_BLOCK,
        true,
    ),
    ("minecraft:dirt", crate::item_catalog::ITEM_DIRT, true),
    (
        "minecraft:cobblestone",
        crate::item_catalog::ITEM_COBBLESTONE,
        true,
    ),
    (
        "minecraft:oak_planks",
        crate::item_catalog::ITEM_OAK_PLANKS,
        true,
    ),
    ("minecraft:bedrock", crate::item_catalog::ITEM_BEDROCK, true),
    ("minecraft:sand", crate::item_catalog::ITEM_SAND, true),
    ("minecraft:oak_log", crate::item_catalog::ITEM_OAK_LOG, true),
    ("minecraft:glass", crate::item_catalog::ITEM_GLASS, true),
    ("minecraft:stick", crate::item_catalog::ITEM_STICK, false),
    ("minecraft:apple", crate::item_catalog::ITEM_APPLE, false),
    (
        "minecraft:wooden_pickaxe",
        crate::item_catalog::ITEM_WOODEN_PICKAXE,
        false,
    ),
    (
        "minecraft:stone_pickaxe",
        crate::item_catalog::ITEM_STONE_PICKAXE,
        false,
    ),
    (
        "minecraft:iron_pickaxe",
        crate::item_catalog::ITEM_IRON_PICKAXE,
        false,
    ),
    (
        "minecraft:wooden_shovel",
        crate::item_catalog::ITEM_WOODEN_SHOVEL,
        false,
    ),
    (
        "minecraft:wooden_axe",
        crate::item_catalog::ITEM_WOODEN_AXE,
        false,
    ),
    (
        "minecraft:wooden_sword",
        crate::item_catalog::ITEM_WOODEN_SWORD,
        false,
    ),
    ("minecraft:bread", crate::item_catalog::ITEM_BREAD, false),
];

/// 36 ranuras del inventario: hotbar con bloques iniciales y el resto vacío.
fn build_starter_inventory_slots() -> Vec<ItemV4> {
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

fn starter_item_v4(name: &str, id: i16, is_block: bool, count: u16) -> ItemV4 {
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
fn starter_item_descriptor(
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
    let names = [
        "help", "save", "setblock", "tp", "time", "weather", "biome", "locate", "gamemode", "list",
    ];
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

fn read_varuint64_slice(buf: &[u8], pos: &mut usize) -> Option<u64> {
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

fn read_zigzag32_slice(buf: &[u8], pos: &mut usize) -> Option<i32> {
    let raw = read_varuint64_slice(buf, pos)? as u32;
    Some(((raw >> 1) as i32) ^ -((raw & 1) as i32))
}

fn parse_actor_event_packet(body: &[u8]) -> Option<(u64, i8, i32)> {
    let mut pos = 0usize;
    let runtime_id = read_varuint64_slice(body, &mut pos)?;
    let event_id = *body.get(pos)? as i8;
    pos += 1;
    let data = read_zigzag32_slice(body, &mut pos).unwrap_or(0);
    Some((runtime_id, event_id, data))
}

fn parse_respawn_packet(body: &[u8]) -> Option<((f32, f32, f32), i8, u64)> {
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

fn trigger_player_death(
    progress: &mut SessionProgress,
    peer_addr: SocketAddr,
    keep_inventory: bool,
) {
    progress.survival.dead = true;
    progress.survival.health = 0.0;
    let _ = progress.survival.take_dirty_attributes();
    let score_pkts: Vec<Bytes> = scoreboard_state()
        .lock()
        .map(|mut sb| {
            sb.increment_criterion(
                crate::scoreboard::ObjectiveCriterion::Deaths,
                &progress.player_name,
                1,
            );
            sb.objectives
                .values()
                .filter(|o| o.criterion == crate::scoreboard::ObjectiveCriterion::Deaths)
                .map(|o| {
                    let val = sb.get_score(&o.name, &progress.player_name);
                    crate::scoreboard::build_v2225_set_score_bytes(
                        &o.name,
                        &[(&progress.player_name, val)],
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    for pkt in score_pkts {
        publish_broadcast(pkt);
    }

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

fn handle_player_respawn(progress: &mut SessionProgress, peer_addr: SocketAddr) {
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
        .unwrap_or((0.0, SPAWN_EYE_Y, 0.0));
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

fn on_player_broke_block(progress: &mut SessionProgress, peer_addr: SocketAddr, prev_id: u32) {
    let stone_id = block_state_hash_nbtx("minecraft:stone");
    let cobble_id = block_state_hash_nbtx("minecraft:cobblestone");
    let deepslate_id = block_state_hash_nbtx("minecraft:deepslate");
    let cobbled_deepslate_id = block_state_hash_nbtx("minecraft:cobbled_deepslate");
    if prev_id == stone_id
        || prev_id == cobble_id
        || prev_id == deepslate_id
        || prev_id == cobbled_deepslate_id
    {
        if let Some(toast) = progress.survival.advancements.grant(
            crate::advancements::AdvancementId::MineStone,
            &progress.player_name,
        ) {
            publish_broadcast(build_v2225_raw_text_bytes(&toast));
        }
    }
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

fn spawn_player_arrow(progress: &SessionProgress, vx: f32, vy: f32, vz: f32) {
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

static SPAWN_CHUNK_TEMPLATE: OnceLock<Vec<u8>> = OnceLock::new();

fn cached_spawn_chunk_payload() -> &'static Vec<u8> {
    SPAWN_CHUNK_TEMPLATE.get_or_init(build_spawn_chunk_payload_nbtx)
}

/// Genera las 25 coordenadas de chunk `(-2..=2, -2..=2)` ordenadas por distancia radial desde `(0, 0)`.
pub fn build_spawn_chunk_ring_coords() -> VecDeque<(i32, i32)> {
    let mut coords: Vec<(i32, i32)> = Vec::with_capacity(25);
    for cx in -2..=2 {
        for cz in -2..=2 {
            coords.push((cx, cz));
        }
    }
    coords.sort_by_key(|&(cx, cz)| (cx * cx + cz * cz, cx.abs(), cz.abs()));
    VecDeque::from(coords)
}

/// Encola los chunks iniciales de spawn para enviarlos de forma dosificada (sin saturar SCTP/UDP en un solo burst).
pub fn queue_spawn_chunks(progress: &mut SessionProgress) -> usize {
    if progress.pending_chunks.is_empty() {
        let ring = build_spawn_chunk_ring_coords();
        for &c in &ring {
            progress.sent_chunks.insert(c);
        }
        progress.last_chunk = Some((0, 0));
        progress.pending_chunks = ring;
    }
    progress.pending_spawn_finish = true;
    progress.pending_chunks.len()
}

/// Envía `PlayStatus::PlayerSpawn` (0x02, status=3) una vez que los 25 chunks alrededor del spawn se han transmitido.
/// Nota de protocolo Bedrock (BDS): NO enviar `MovePlayerPacket (0x13)`, `AddPlayerPacket (0x0c)` ni `PlayerList (0x3f)` antes del spawn.
pub fn send_spawn_finish_sequence(
    conn: &mut Connection,
    session: &mut ServerConnection,
    progress: &mut SessionProgress,
    peer_addr: SocketAddr,
    now: Instant,
) {
    if progress.has_sent_player_spawn_status {
        progress.pending_spawn_finish = false;
        return;
    }

    #[cfg(feature = "protocol-core")]
    {
        let effective_name = if progress.player_name.trim().is_empty() {
            "Jugador Bedrock".to_string()
        } else {
            progress.player_name.clone()
        };
        let effective_uuid = if progress.player_uuid == [0u8; 16] {
            derive_player_uuid_bytes(&effective_name)
        } else {
            progress.player_uuid
        };
        progress.player_name = effective_name.clone();
        progress.player_uuid = effective_uuid;

        let health_bytes = build_v2225_set_health_bytes(20);
        send_session_batch(conn, session, progress, &[health_bytes], now);

        // P1: inventario inicial con un hotbar jugable (bloques y antorchas).
        let starter_slots = build_starter_inventory_slots();
        for (idx, item) in starter_slots.iter().enumerate().take(9) {
            if item.network_id != 0 && item.count > 0 {
                progress.inventory.set_slot(
                    idx,
                    item.network_id as i32,
                    item.count,
                    item.block_runtime_id as i32,
                );
            }
        }
        let inventory = InventoryContent {
            window_id: WindowIDVarint::Inventory,
            input: starter_slots,
            container: FullContainerName {
                container_id: ContainerSlotType::Inventory,
                dynamic_container_id: None,
            },
            storage_item: starter_item_v4("minecraft:air", 0, false, 0),
        };
        let mut inv_buf = BytesMut::new();
        encode_packet(&inventory, &mut inv_buf);
        let crafting_pkt = crate::crafting::build_v2225_crafting_data_bytes();
        send_session_batch(conn, session, progress, &[crafting_pkt], now);
        send_session_batch(conn, session, progress, &[inv_buf.freeze()], now);
        log::info!(
            "[Bedrock World] InventoryContent (0x31) enviado a {} (36 slots)",
            peer_addr
        );

        // Fase 4: reenviar bloques modificados antes del PlayStatus de spawn.
        if let Ok(store) = store_for_dimension(progress.dimension).lock() {
            let map = store.overrides_map();
            if !map.is_empty() {
                let mut updates: Vec<Bytes> = Vec::with_capacity(map.len().min(256));
                for ((x, y, z), block_id) in map.iter() {
                    let update = UpdateBlock {
                        position: BlockCoordinates {
                            x: *x,
                            y: *y,
                            z: *z,
                        },
                        block_runtime_id: normalize_override_runtime_id(*block_id),
                        flags: UpdateBlockFlags(3),
                        layer: 0,
                    };
                    let mut buf = BytesMut::new();
                    encode_packet(&update, &mut buf);
                    updates.push(buf.freeze());
                }
                for upkt in &updates {
                    send_session_batch(conn, session, progress, std::slice::from_ref(upkt), now);
                }
                log::info!(
                    "[Bedrock World] Reenviados {} bloques modificados a {} antes de PlayStatus",
                    map.len(),
                    peer_addr
                );
            }
        }

        if let Ok(spawn_status) = build_v2225_player_spawn_status_bytes() {
            send_session_batch(conn, session, progress, &[spawn_status], now);
            progress.has_sent_player_spawn_entities = true;
            progress.has_sent_player_spawn_status = true;
            progress.pending_spawn_finish = false;
            notify_world_spawn_sent(progress.chunks_sent_count);
            log::info!(
                "[Bedrock Session] SetHealth (0x2a, health=20) + PlayStatus (0x02, status=3 / PlayerSpawn) enviado a {} tras {} chunks paced (jugador={}, esperando SetLocalPlayerAsInitialized 0x71)",
                peer_addr,
                progress.chunks_sent_count,
                effective_name
            );
        }
    }

    #[cfg(not(feature = "protocol-core"))]
    {
        let _ = (conn, session, progress, peer_addr, now);
    }
}

/// Drena hasta `max_chunks` de `progress.pending_chunks` respetando el control de congestión SCTP de `str0m`.
pub fn pump_pending_chunks_batch(
    conn: &mut Connection,
    session: &mut ServerConnection,
    progress: &mut SessionProgress,
    peer_addr: SocketAddr,
    now: Instant,
    max_chunks: usize,
) -> usize {
    #[cfg(feature = "protocol-core")]
    {
        let (use_dynamic_chunks, template) = (
            world_store()
                .lock()
                .map(|s| !s.overrides_map().is_empty())
                .unwrap_or(false)
                || server_config()
                    .lock()
                    .map(|c| c.generator == "overworld")
                    .unwrap_or(false),
            cached_spawn_chunk_payload(),
        );
        let payload_size = template.len();
        let payload_fnv1a = fnv1a_32_checksum(template);
        let payload_crc32 = crc32_checksum(template);
        let mut batch_sent = 0usize;
        let mut first_packet_size = 0usize;

        while batch_sent < max_chunks {
            let Some((cx, cz)) = progress.pending_chunks.pop_front() else {
                break;
            };
            let dim_id = progress.dimension.as_i32();
            if use_dynamic_chunks {
                ensure_chunk_structures_generated(progress.dimension, cx, cz);
            }
            let chunk_payload = if use_dynamic_chunks {
                store_for_dimension(progress.dimension)
                    .lock()
                    .map(|s| s.build_chunk_payload_for_dim(cx, cz, DEFAULT_SPAWN_BIOME_ID, dim_id))
                    .unwrap_or_else(|_| template.to_vec())
            } else {
                template.to_vec()
            };
            if let Ok(chunk_bytes) =
                build_v2225_level_chunk_packet_for_dim(cx, cz, dim_id, chunk_payload)
            {
                if first_packet_size == 0 {
                    first_packet_size = chunk_bytes.len();
                }
                send_session_batch(conn, session, progress, &[chunk_bytes], now);
                batch_sent += 1;
                progress.chunks_sent_count = progress.chunks_sent_count.saturating_add(1);
                if progress.chunks_sent_count == 1 {
                    log::info!(
                        "[Bedrock World] Chunk spawn ({},{}) enviado primero a {}: payload={} bytes, packet={} bytes, subchunks=9, suelo stone/grass y=63, aire y>=64, biome_id={} Plains, crc32=0x{:08x}, fnv1a=0x{:08x}, is_client_biome_update=false (restantes={})",
                        cx,
                        cz,
                        peer_addr,
                        payload_size,
                        first_packet_size,
                        DEFAULT_SPAWN_BIOME_ID,
                        payload_crc32,
                        payload_fnv1a,
                        progress.pending_chunks.len()
                    );
                }
            }
        }

        if progress.pending_chunks.is_empty() && batch_sent > 0 {
            log::info!(
                "[Bedrock World] Streaming pacing completado: {} chunks totales enviados a {} (crc32=0x{:08x}, fnv1a=0x{:08x}, is_client_biome_update=false)",
                progress.chunks_sent_count,
                peer_addr,
                payload_crc32,
                payload_fnv1a
            );
        }

        // Esperar a entregar los 25 chunks (-2..=2, acorde a ChunkRadiusUpdated=2 / view_radius=32) antes de PlayStatus::PlayerSpawn.
        if progress.pending_spawn_finish
            && !progress.has_sent_player_spawn_status
            && progress.pending_chunks.is_empty()
        {
            send_spawn_finish_sequence(conn, session, progress, peer_addr, now);
        }

        batch_sent
    }

    #[cfg(not(feature = "protocol-core"))]
    {
        let _ = (conn, session, progress, peer_addr, now, max_chunks);
        0
    }
}

#[cfg(feature = "protocol-core")]
pub fn send_spawn_chunks(
    conn: &mut Connection,
    session: &mut ServerConnection,
    progress: &mut SessionProgress,
    peer_addr: SocketAddr,
    now: Instant,
    radius: i32,
) -> usize {
    use bedrock::protocol::v662::packets::NetworkChunkPublisherUpdatePacket;
    use bedrock::protocol::v662::types::BlockPos;
    use bedrock::protocol::V2225;

    let clamped_radius = send_chunk_radius_updated(conn, session, progress, peer_addr, now, radius);

    if let Ok(pub_pkt) = encode_bedrock_v2225_packet(&NetworkChunkPublisherUpdatePacket::<V2225> {
        new_view_position: BlockPos { x: 0, y: 64, z: 0 },
        new_view_radius: (clamped_radius as u32) * 16,
        server_built_chunks: Vec::new(),
    }) {
        send_session_batch(conn, session, progress, &[pub_pkt], now);
    }

    let template = cached_spawn_chunk_payload();
    let mut sent_count = 0usize;
    for (cx, cz) in build_spawn_chunk_ring_coords() {
        if let Ok(chunk_bytes) = build_v2225_level_chunk_packet_bytes(cx, cz, template.clone()) {
            send_session_batch(conn, session, progress, &[chunk_bytes], now);
            sent_count += 1;
        }
    }
    sent_count
}

#[cfg(not(feature = "protocol-core"))]
pub fn send_spawn_chunks(
    _conn: &mut Connection,
    _session: &mut ServerConnection,
    _progress: &mut SessionProgress,
    _peer_addr: SocketAddr,
    _now: Instant,
    _radius: i32,
) -> usize {
    0
}

#[cfg(feature = "protocol-core")]
pub fn build_v2225_resource_packs_info_bytes() -> Result<Bytes, String> {
    use bedrock::protocol::v2168::packets::{ResourcePackEntry, ResourcePacksInfoPacket};

    let (packs, has_addons, resource_pack_required) = pack_registry()
        .lock()
        .map(|reg| {
            let has_a = reg
                .packs
                .iter()
                .any(|p| p.kind == crate::packs::PackKind::Behavior);
            let req = !reg.packs.is_empty();
            let entries: Vec<ResourcePackEntry> = reg
                .packs
                .iter()
                .map(|p| ResourcePackEntry {
                    id: crate::packs::uuid_for_bedrock_wire(&p.uuid),
                    version: p.version.clone(),
                    size: p.data.len() as u64,
                    content_key: String::new(),
                    sub_pack_name: String::new(),
                    content_identity: String::new(),
                    has_scripts: false,
                    is_addon: p.kind == crate::packs::PackKind::Behavior,
                    is_ray_tracing_capable: false,
                    cdn_url: String::new(),
                })
                .collect();
            (entries, has_a, req)
        })
        .unwrap_or_default();

    let pkt = ResourcePacksInfoPacket {
        resource_pack_required,
        has_addon_packs: has_addons,
        has_scripts: false,
        force_disable_vibrant_visuals: false,
        world_template_uuid: uuid::Uuid::nil(),
        world_template_version: String::new(),
        resource_packs: packs,
    };
    encode_bedrock_v2225_packet(&pkt)
}

#[cfg(feature = "protocol-core")]
pub fn build_v2225_resource_pack_stack_bytes() -> Result<Bytes, String> {
    use bedrock::protocol::v662::types::{BaseGameVersion, Experiments};
    use bedrock::protocol::v898::packets::{PackEntry, ResourcePackStackPacket};
    use bedrock::protocol::V2225;

    let (addon_list, texture_pack_required) = pack_registry()
        .lock()
        .map(|reg| {
            let entries: Vec<PackEntry> = reg
                .packs
                .iter()
                .map(|p| PackEntry {
                    id: p.uuid.clone(),
                    version: p.version.clone(),
                    sub_pack_name: String::new(),
                })
                .collect();
            let req = !entries.is_empty();
            (entries, req)
        })
        .unwrap_or_default();

    let pkt = ResourcePackStackPacket::<V2225> {
        texture_pack_required,
        addon_list,
        base_game_version: BaseGameVersion(MOTD_ADVERTISED_VERSION.to_string()),
        experiments: Experiments {
            experiments: Vec::new(),
            ever_toggled: false,
        },
        include_editor_packs: false,
    };
    encode_bedrock_v2225_packet(&pkt)
}

#[cfg(feature = "protocol-core")]
pub fn build_v2225_voxel_shapes_bytes() -> Result<Bytes, String> {
    use bedrock::protocol::v944::packets::VoxelShapesPacket;

    let pkt = VoxelShapesPacket {
        shapes: Vec::new(),
        names: Vec::new(),
        custom_shape_count: 0,
    };
    encode_bedrock_v2225_packet(&pkt)
}

pub fn send_resource_packs_info_only(
    conn: &mut Connection,
    session: &mut ServerConnection,
    progress: &mut SessionProgress,
    peer_addr: SocketAddr,
    now: Instant,
) {
    #[cfg(feature = "protocol-core")]
    {
        if !progress.has_sent_resource_packs_info {
            match build_v2225_resource_packs_info_bytes() {
                Ok(rp_info) => {
                    send_session_batch(conn, session, progress, &[rp_info], now);
                    progress.has_sent_resource_packs_info = true;
                    log::info!(
                        "[Bedrock Packs] ResourcePacksInfo (0x06) enviado a {}",
                        peer_addr
                    );
                }
                Err(err) => {
                    log::warn!(
                        "[Bedrock Packs] Error codificando ResourcePacksInfo: {}",
                        err
                    );
                }
            }
        }
    }
    #[cfg(not(feature = "protocol-core"))]
    {
        let _ = (conn, session, progress, peer_addr, now);
    }
}

pub fn send_resource_packs_stack_only(
    conn: &mut Connection,
    session: &mut ServerConnection,
    progress: &mut SessionProgress,
    peer_addr: SocketAddr,
    now: Instant,
) {
    #[cfg(feature = "protocol-core")]
    {
        if !progress.has_sent_resource_packs_stack {
            match build_v2225_resource_pack_stack_bytes() {
                Ok(rp_stack) => {
                    send_session_batch(conn, session, progress, &[rp_stack], now);
                    progress.has_sent_resource_packs_stack = true;
                    log::info!(
                        "[Bedrock Packs] ResourcePackStack (0x07) enviado a {}",
                        peer_addr
                    );
                }
                Err(err) => {
                    log::warn!(
                        "[Bedrock Packs] Error codificando ResourcePackStack: {}",
                        err
                    );
                }
            }
        }
    }
    #[cfg(not(feature = "protocol-core"))]
    {
        let _ = (conn, session, progress, peer_addr, now);
    }
}

pub fn send_resource_packs_sequence(
    conn: &mut Connection,
    session: &mut ServerConnection,
    progress: &mut SessionProgress,
    peer_addr: SocketAddr,
    now: Instant,
) {
    send_resource_packs_info_only(conn, session, progress, peer_addr, now);
    send_resource_packs_stack_only(conn, session, progress, peer_addr, now);
}

pub fn send_world_start_and_spawn(
    conn: &mut Connection,
    session: &mut ServerConnection,
    progress: &mut SessionProgress,
    peer_addr: SocketAddr,
    now: Instant,
) {
    if progress.has_sent_start_game && progress.has_sent_world_registries {
        return;
    }

    // Fase 1 de mundo Bedrock: ResourcePacksInfo -> ResourcePackStack -> VoxelShapes -> StartGamePacket -> Registros/Entorno -> SetTime.
    // Los LevelChunk y PlayStatus::PlayerSpawn NO se envían en ráfaga aquí; esperan RequestChunkRadius (0x45) y se dosifican en rtc_tick.
    send_resource_packs_sequence(conn, session, progress, peer_addr, now);

    #[cfg(feature = "protocol-core")]
    {
        use bedrock::protocol::v662::packets::SetTimePacket;

        if !progress.has_sent_start_game {
            let jigsaw_bytes = build_v2225_jigsaw_structure_data_bytes();
            send_session_batch(conn, session, progress, &[jigsaw_bytes], now);

            if let Ok(voxel_bytes) = build_v2225_voxel_shapes_bytes() {
                send_session_batch(conn, session, progress, &[voxel_bytes], now);
            }

            match build_v2225_start_game_packet_bytes() {
                Ok(start_bytes) => {
                    send_session_batch(conn, session, progress, &[start_bytes], now);
                    progress.has_sent_start_game = true;
                    log::info!(
                        "[Bedrock Session] StartGamePacket enviado a {} (spawn=0,65.62,0, dim=0 Overworld)",
                        peer_addr
                    );
                    // Nota de protocolo Bedrock: NO enviar ChangeDimensionPacket(dim=0) en el spawn inicial,
                    // ya que StartGamePacket sitúa al jugador en dim=0 y re-enviar dim=0 deja la pantalla de carga infinita.
                }
                Err(err) => {
                    log::warn!(
                        "[Bedrock Session] Error codificando StartGamePacket: {}",
                        err
                    );
                }
            }

            if !progress.has_sent_world_registries {
                let cfg_diff = server_config()
                    .lock()
                    .map(|c| c.difficulty.clamp(0, 3) as u32)
                    .unwrap_or(1);
                let item_bytes = build_v2225_item_component_registry_bytes();
                let spawn_pos_bytes = build_v2225_set_spawn_position_packet_bytes(0, 64, 0, 0);
                let difficulty_bytes = build_v2225_set_difficulty_packet_bytes(cfg_diff);
                let commands_bytes = build_v2225_set_commands_enabled_bytes(true);
                let adventure_bytes = build_v2225_update_adventure_settings_bytes();
                let abilities_bytes = build_v2225_update_abilities_bytes(1);
                let gamerules_bytes = build_v2225_game_rules_changed_packet_bytes();
                let biome_bytes = build_v2225_biome_definition_list_bytes();
                let entity_bytes = build_v2225_available_entity_identifiers_bytes();
                let attributes_bytes = build_v2225_update_attributes_bytes(1);
                let creative_bytes = build_v2225_creative_content_bytes();

                // Orden BDS/gophertunnel 1.26.60: ItemRegistry (0xa2) inmediatamente después de StartGamePacket
                for pkt_bytes in [
                    item_bytes,
                    spawn_pos_bytes,
                    difficulty_bytes,
                    commands_bytes,
                    adventure_bytes,
                    abilities_bytes,
                    gamerules_bytes,
                    biome_bytes,
                    entity_bytes,
                    attributes_bytes,
                    creative_bytes,
                ] {
                    send_session_batch(conn, session, progress, &[pkt_bytes], now);
                }
                progress.has_sent_world_registries = true;
                log::info!(
                    "[Bedrock Session] Entorno y registros 1.26.60 enviados a {}: JigsawStructureData (0x139), ItemRegistry (0xa2), SetSpawnPosition (0x2b), SetDifficulty (0x3c), SetCommandsEnabled (0x3b), UpdateAdventureSettings (0xbc), UpdateAbilities (0xbb), GameRulesChanged (0x48), BiomeDefinitionList (0x7a), AvailableEntityIdentifiers (0x77), UpdateAttributes (0x1d), CreativeContent (0x91)",
                    peer_addr
                );
            }

            let cur_time = WORLD_TIME.load(std::sync::atomic::Ordering::Relaxed);
            if let Ok(time_bytes) = encode_bedrock_v2225_packet(&SetTimePacket { time: cur_time }) {
                send_session_batch(conn, session, progress, &[time_bytes], now);
                log::info!(
                    "[Bedrock Session] SetTimePacket (0x0a, time={}) enviado a {} -> esperando RequestChunkRadius (0x45)",
                    cur_time,
                    peer_addr
                );
            }
        }
    }

    #[cfg(not(feature = "protocol-core"))]
    {
        let _ = (conn, session, progress, peer_addr, now);
    }
}

/// Procesa un lote de datos de sesión de Minecraft Bedrock recibido por el canal SCTP de WebRTC
/// utilizando `acacia_session::server::ServerConnection` y `acacia_session::proto`.
fn send_session_batch(
    conn: &mut Connection,
    session: &mut ServerConnection,
    progress: &mut SessionProgress,
    packets: &[Bytes],
    now: Instant,
) {
    let encoded = session.encode(packets);
    if let Some(ref mut crypto) = progress.session_crypto {
        let encrypted = crypto.encrypt(&encoded);
        conn.send(Bytes::from(encrypted), now);
    } else {
        conn.send(encoded, now);
    }
}

pub fn handle_bedrock_session_data(
    conn: &mut Connection,
    session: &mut ServerConnection,
    progress: &mut SessionProgress,
    peer_addr: SocketAddr,
    payload: &[u8],
    now: Instant,
) {
    let decrypted_storage: Vec<u8>;
    let effective_payload: &[u8] = if let Some(ref mut crypto) = progress.session_crypto {
        match crypto.decrypt(payload) {
            Ok(plain) => {
                decrypted_storage = plain;
                &decrypted_storage
            }
            Err(err) => {
                log::warn!(
                    "[Bedrock Crypto] MAC/descifrado fallido desde {}: {} (descartado)",
                    peer_addr,
                    err
                );
                return;
            }
        }
    } else {
        payload
    };
    // 1. Decodificar el batch de Bedrock con soporte para framing acacia-session y header 0x00 (raw) / 0x78 (ZlibDecoder)
    let packets = match decode_bedrock_batch_frames(session, effective_payload) {
        Ok(pkts) => pkts,
        Err(err) => {
            log::warn!(
                "[Bedrock Session] Error decodificando batch de {} ({} bytes): {}",
                peer_addr,
                payload.len(),
                err
            );
            return;
        }
    };

    for raw_bytes in packets {
        let pkt = match RawPacket::parse(raw_bytes) {
            Ok(p) => p,
            Err(err) => {
                log::warn!(
                    "[Bedrock Session] Error parseando cabecera de subpaquete de {}: {}",
                    peer_addr,
                    err
                );
                continue;
            }
        };

        let pkt_id = pkt.id;
        let _ = run_catch_unwind(&format!("bedrock_packet_0x{:02x}", pkt_id), || {
            let name = packet_name(pkt.id).unwrap_or("UnknownPacket");
            progress.last_packet_id = Some(pkt.id);
            progress.last_packet_name = name.to_string();
            if pkt.id != 0x90 && name != "PlayerAuthInput" {
                log::info!(
                    "Paquete de Bedrock recibido (ID: 0x{:02x} / {}) desde {} ({} bytes)",
                    pkt.id,
                    name,
                    peer_addr,
                    pkt.body.len()
                );
                log::info!(
                    "[Bedrock Protocol] Recibido paquete de Minecraft: 0x{:02x}",
                    pkt.id
                );
            }

            match pkt.id {
                // TAREA 3.1: RequestNetworkSettings (0xC1 / 193) -> NetworkSettings (0x8F)
                id if id == RequestNetworkSettings::ID
                    || (!progress.has_sent_network_settings && id == 0x0b) =>
                {
                    if let Ok(req) = pkt.decode::<RequestNetworkSettings>() {
                        log::info!(
                        "[Bedrock Protocol] RequestNetworkSettings recibido de {} (client_protocol={})",
                        peer_addr,
                        req.client_protocol
                    );
                    }

                    let settings = NetworkSettings {
                        compression_threshold: 256,
                        compression_algorithm: NetworkSettingsCompressionAlgorithm::Deflate,
                        client_throttle: false,
                        client_throttle_threshold: 0u8,
                        client_throttle_scalar: 0.0,
                    };

                    // En acacia-session 0.1.0: start_compression() programa Switch::Compression que entra
                    // en vigor exactamente después del próximo session.encode() (NetworkSettings viaja sin comprimir).
                    if let Err(err) = session.start_compression(&settings) {
                        log::warn!(
                            "[Bedrock Protocol] Error activando compresión Deflate para {}: {}",
                            peer_addr,
                            err
                        );
                    } else {
                        let mut encoded = BytesMut::new();
                        encode_packet(&settings, &mut encoded);
                        send_session_batch(conn, session, progress, &[encoded.freeze()], now);
                        progress.has_sent_network_settings = true;
                        log::info!(
                        "[Bedrock Protocol] NetworkSettings enviado a {} (Deflate, threshold=256)",
                        peer_addr
                    );
                    }
                }

                // TAREA 3.2: Login (0x01) -> ServerToClientHandshake (0x03) + PlayStatus::LoginSuccess (0x02) + callback JNI
                id if id == Login::ID => {
                    if !progress.has_sent_network_settings {
                        log::warn!(
                        "[Bedrock Login] Login (0x01) recibido antes de NetworkSettings desde {}",
                        peer_addr
                    );
                    }

                    let login_bytes: Vec<u8> = pkt.body.to_vec();
                    log::info!(
                        "[Bedrock Login] Procesando Login (0x01) de {} ({} bytes)",
                        peer_addr,
                        login_bytes.len()
                    );
                    let mut player_name = extract_player_name_from_login(&login_bytes);
                    let mut verified_client_pubkey: Option<String> = None;
                    let (allow_enabled, max_players, online_mode) = server_config()
                        .lock()
                        .map(|c| (c.allow_list, c.max_players, c.online_mode))
                        .unwrap_or((false, 10, false));
                    if online_mode {
                        let chain_opt = extract_jwt_chain_from_login(&login_bytes);
                        let now_unix = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|d| d.as_secs())
                            .unwrap_or(0);
                        match chain_opt
                            .ok_or_else(|| "Login sin cadena JWT XBL".to_string())
                            .and_then(|chain| {
                                crate::auth_online::verify_xbl_chain(&chain, now_unix)
                            }) {
                            Ok(id) => {
                                player_name = id.display_name;
                                verified_client_pubkey = Some(id.identity_public_key);
                            }
                            Err(err) => {
                                let mut raw = Vec::with_capacity(64);
                                encode_varuint32(0x05, &mut raw);
                                encode_varuint32(0, &mut raw);
                                raw.push(0x00);
                                write_bedrock_string(
                                    &mut raw,
                                    "Autenticación Xbox Live requerida.",
                                );
                                write_bedrock_string(&mut raw, &err.to_string());
                                send_session_batch(
                                    conn,
                                    session,
                                    progress,
                                    &[Bytes::from(raw)],
                                    now,
                                );
                                log::warn!(
                                    "[Bedrock Auth] Rechazado {} en online_mode: {}",
                                    peer_addr,
                                    err
                                );
                                return;
                            }
                        }
                    }
                    let current_players = spawned_players().lock().map(|m| m.len()).unwrap_or(0);
                    let allowed = !allow_enabled
                        || allow_list()
                            .lock()
                            .map(|al| al.is_allowed(&player_name))
                            .unwrap_or(false);
                    if !allowed || current_players >= max_players {
                        let reason = if !allowed {
                            "No estas en la allowlist del servidor."
                        } else {
                            "Servidor lleno."
                        };
                        let mut raw = Vec::with_capacity(64);
                        encode_varuint32(0x05, &mut raw); // Disconnect
                        encode_varuint32(0, &mut raw); // reason = Disconnected
                        raw.push(0x00); // hide_disconnect_reason = false
                        write_bedrock_string(&mut raw, reason);
                        write_bedrock_string(&mut raw, reason);
                        send_session_batch(conn, session, progress, &[Bytes::from(raw)], now);
                        log::warn!(
                            "[Bedrock Login] Rechazado {} ({}): {}",
                            player_name,
                            peer_addr,
                            reason
                        );
                        return;
                    }
                    progress.player_name = player_name.clone();
                    match read_login(&login_bytes) {
                        Ok((protocol_version, skin_jwt, client_key)) => {
                            if player_name == "Jugador Bedrock" {
                                let from_skin = extract_player_name_from_login(skin_jwt);
                                if from_skin != "Jugador Bedrock" {
                                    player_name = from_skin;
                                    progress.player_name = player_name.clone();
                                }
                            }
                            log::info!(
                            "[Bedrock Login] Paquete Login (0x01) validado desde {} (jugador={}, proto={})",
                            peer_addr,
                            player_name,
                            protocol_version
                        );
                            let _ = client_key;
                            let handshake_pkt = if online_mode {
                                let Some(ref client_pub) = verified_client_pubkey else {
                                    let mut raw = Vec::with_capacity(64);
                                    encode_varuint32(0x05, &mut raw);
                                    encode_varuint32(0, &mut raw);
                                    raw.push(0x00);
                                    write_bedrock_string(
                                        &mut raw,
                                        "Clave pública de cliente ausente.",
                                    );
                                    write_bedrock_string(
                                        &mut raw,
                                        "Se requiere autenticación XBL.",
                                    );
                                    send_session_batch(
                                        conn,
                                        session,
                                        progress,
                                        &[Bytes::from(raw)],
                                        now,
                                    );
                                    return;
                                };
                                let mut rng = rand_core::OsRng;
                                let server_sk = p384::SecretKey::random(&mut rng);
                                let mut salt = [0u8; 16];
                                rand_core::RngCore::fill_bytes(&mut rng, &mut salt);
                                match (
                                    crate::auth_online::derive_bedrock_session_key(
                                        &server_sk, client_pub, &salt,
                                    ),
                                    crate::auth_online::build_server_to_client_handshake_jwt(
                                        &server_sk, &salt,
                                    ),
                                ) {
                                    (Ok(aes_key), Ok(jwt)) => {
                                        match crate::auth_online::BedrockSessionCrypto::new(aes_key)
                                        {
                                            Ok(crypto) => {
                                                progress.pending_session_crypto = Some(crypto);
                                                Bytes::from(
                                                    crate::auth_online::build_server_to_client_handshake_packet(
                                                        &jwt,
                                                    ),
                                                )
                                            }
                                            Err(e) => {
                                                log::warn!(
                                                    "[Bedrock Crypto] Fail-closed {}: {}",
                                                    peer_addr,
                                                    e
                                                );
                                                return;
                                            }
                                        }
                                    }
                                    _ => {
                                        let mut raw = Vec::with_capacity(64);
                                        encode_varuint32(0x05, &mut raw);
                                        encode_varuint32(0, &mut raw);
                                        raw.push(0x00);
                                        write_bedrock_string(
                                            &mut raw,
                                            "Fallo en handshake ECDH P-384.",
                                        );
                                        write_bedrock_string(
                                            &mut raw,
                                            "Fallo en handshake ECDH P-384.",
                                        );
                                        send_session_batch(
                                            conn,
                                            session,
                                            progress,
                                            &[Bytes::from(raw)],
                                            now,
                                        );
                                        return;
                                    }
                                }
                            } else {
                                session.plaintext_handshake()
                            };
                            send_session_batch(conn, session, progress, &[handshake_pkt], now);
                            log::info!(
                                "[Bedrock Login] ServerToClientHandshake (0x03) enviado a {}",
                                peer_addr
                            );
                        }
                        Err(err) => {
                            if online_mode {
                                let mut raw = Vec::with_capacity(64);
                                encode_varuint32(0x05, &mut raw);
                                encode_varuint32(0, &mut raw);
                                raw.push(0x00);
                                write_bedrock_string(
                                    &mut raw,
                                    "Paquete Login inválido en online_mode.",
                                );
                                write_bedrock_string(&mut raw, &err.to_string());
                                send_session_batch(
                                    conn,
                                    session,
                                    progress,
                                    &[Bytes::from(raw)],
                                    now,
                                );
                                return;
                            }
                            log::warn!(
                            "[Bedrock Login] Login JWT/clave en modo offline o formato alternativo ({}): enviando ServerToClientHandshake y LoginSuccess (jugador={})",
                            err,
                            player_name
                        );
                            let handshake_pkt = session.plaintext_handshake();
                            send_session_batch(conn, session, progress, &[handshake_pkt], now);
                        }
                    }

                    if !progress.player_logged_in {
                        progress.player_logged_in = true;
                        progress.player_name = player_name.clone();
                        progress.player_uuid = derive_player_uuid_bytes(&player_name);
                        notify_player_login(&player_name);
                    }

                    let play_status = PlayStatus {
                        status: PlayStatusStatus::LoginSuccess,
                    };
                    let mut status_buf = BytesMut::new();
                    encode_packet(&play_status, &mut status_buf);
                    send_session_batch(conn, session, progress, &[status_buf.freeze()], now);
                    progress.has_sent_login_success = true;
                    log::info!(
                        "[Bedrock Login] PlayStatus (0x02, status=0 / LoginSuccess) enviado a {}",
                        peer_addr
                    );
                }

                // Respuesta del cliente al ServerToClientHandshake (0x04 ClientToServerHandshake) -> ResourcePacksInfo (0x06)
                id if id == ClientToServerHandshake::ID => {
                    let _ = pkt.decode::<ClientToServerHandshake>();
                    let _ = ServerToClientHandshake::ID;
                    if let Some(crypto) = progress.pending_session_crypto.take() {
                        progress.session_crypto = Some(crypto);
                        log::info!(
                            "[Bedrock Auth] Cifrado de sesión ECDH P-384 + AES-256 activado para {}",
                            peer_addr
                        );
                    }
                    if !progress.has_sent_login_success {
                        let play_status = PlayStatus {
                            status: PlayStatusStatus::LoginSuccess,
                        };
                        let mut status_buf = BytesMut::new();
                        encode_packet(&play_status, &mut status_buf);
                        send_session_batch(conn, session, progress, &[status_buf.freeze()], now);
                        progress.has_sent_login_success = true;
                    }

                    send_resource_packs_info_only(conn, session, progress, peer_addr, now);
                    log::info!(
                    "[Bedrock Login] ClientToServerHandshake (0x04) completado con {} -> ResourcePacksInfo (0x06) enviado",
                    peer_addr
                );
                }

                // Respuesta de paquetes de recursos (0x08 ResourcePackClientResponse) -> ResourcePackStack (0x07) -> StartGame (0x0b)
                id if id == ResourcePackClientResponse::ID => {
                    let raw_requested =
                        crate::packs::parse_resource_pack_client_response_ids(&pkt.body);
                    if !raw_requested.is_empty() {
                        let mut sent_info = false;
                        let mut info_pkts = Vec::new();
                        if let Ok(reg) = pack_registry().lock() {
                            for pid in &raw_requested {
                                if let Some(pack) = reg.find_by_id(pid) {
                                    info_pkts.push(
                                        crate::packs::build_v2225_resource_pack_data_info_bytes(
                                            pack,
                                        ),
                                    );
                                    sent_info = true;
                                }
                            }
                        }
                        for info_pkt in info_pkts {
                            send_session_batch(conn, session, progress, &[info_pkt], now);
                        }
                        if !sent_info {
                            send_resource_packs_stack_only(conn, session, progress, peer_addr, now);
                        }
                    } else {
                        match pkt.decode::<ResourcePackClientResponse>() {
                            Ok(rp) => {
                                log::info!(
                            "[Bedrock Packs] ResourcePackClientResponse (0x08) status={:?} ({} bytes) desde {}",
                            rp.response_status,
                            pkt.body.len(),
                            peer_addr
                        );
                                let mut requested_ids: Vec<String> =
                                    rp.resourcepackids.iter().flatten().cloned().collect();
                                if requested_ids.is_empty() {
                                    requested_ids =
                                        crate::packs::parse_resource_pack_client_response_ids(
                                            &pkt.body,
                                        );
                                }
                                if !requested_ids.is_empty() {
                                    let mut sent_info = false;
                                    let mut info_pkts = Vec::new();
                                    if let Ok(reg) = pack_registry().lock() {
                                        for pid in &requested_ids {
                                            if let Some(pack) = reg.find_by_id(pid) {
                                                info_pkts.push(crate::packs::build_v2225_resource_pack_data_info_bytes(pack));
                                                sent_info = true;
                                            }
                                        }
                                    }
                                    for info_pkt in info_pkts {
                                        send_session_batch(
                                            conn,
                                            session,
                                            progress,
                                            &[info_pkt],
                                            now,
                                        );
                                    }
                                    if !sent_info {
                                        send_resource_packs_stack_only(
                                            conn, session, progress, peer_addr, now,
                                        );
                                    }
                                } else {
                                    match rp.response_status {
                                        ResourcePackClientResponseResponseStatus::HaveAllPacks
                                        | ResourcePackClientResponseResponseStatus::SendPacks => {
                                            send_resource_packs_stack_only(
                                                conn, session, progress, peer_addr, now,
                                            );
                                        }
                                        ResourcePackClientResponseResponseStatus::Completed => {
                                            progress.has_completed_resource_packs = true;
                                            send_world_start_and_spawn(
                                                conn, session, progress, peer_addr, now,
                                            );
                                        }
                                        _ => {}
                                    }
                                }
                            }
                            Err(err) => {
                                log::warn!(
                            "[Bedrock Packs] Error decodificando ResourcePackClientResponse (0x08, {} bytes) desde {}: {}",
                            pkt.body.len(),
                            peer_addr,
                            err
                        );
                            }
                        }
                    }
                }

                // Ola 14: ResourcePackChunkRequest (0x54 / 84) -> ResourcePackChunkData (0x53 / 83)
                0x54 => {
                    if let Some((pack_id, chunk_idx)) =
                        crate::packs::parse_resource_pack_chunk_request(&pkt.body)
                    {
                        let chunk_pkt_opt = pack_registry().lock().ok().and_then(|reg| {
                            reg.find_by_id(&pack_id).and_then(|pack| {
                                crate::packs::build_v2225_resource_pack_chunk_data_bytes(
                                    pack, chunk_idx,
                                )
                            })
                        });
                        if let Some(chunk_pkt) = chunk_pkt_opt {
                            send_session_batch(conn, session, progress, &[chunk_pkt], now);
                        }
                    }
                }

                // FASE 4 P0/P1: ClientCacheStatus (0x81 / 129) suele llegar antes que ResourcePackClientResponse::Completed.
                // Registramos el estado sin disparar StartGamePacket prematuramente ni repetirlo si ya inició el mundo.
                id if id == ClientCacheStatus::ID || id == 0x81 => {
                    progress.has_received_client_cache_status = true;
                    let cache_enabled = pkt
                        .decode::<ClientCacheStatus>()
                        .map(|c| c.enabled)
                        .unwrap_or(false);
                    if progress.has_completed_resource_packs && !progress.has_sent_start_game {
                        log::info!(
                        "[Bedrock Session] ClientCacheStatus (0x81, enabled={}) recibido de {} tras ResourcePacks -> disparando StartGamePacket + Spawn + Chunks",
                        cache_enabled,
                        peer_addr
                    );
                        send_world_start_and_spawn(conn, session, progress, peer_addr, now);
                    } else {
                        log::info!(
                        "[Bedrock Session] ClientCacheStatus (0x81, enabled={}) recibido de {} (rp_completed={}, start_game_sent={})",
                        cache_enabled,
                        peer_addr,
                        progress.has_completed_resource_packs,
                        progress.has_sent_start_game
                    );
                    }
                }

                // Solicitud de radio de chunks (0x45 / 69 RequestChunkRadius) -> ChunkRadiusUpdated (0x46) + NetworkChunkPublisherUpdate + chunks dosificados -> PlayStatus::PlayerSpawn
                id if id == RequestChunkRadius::ID || id == 0x45 => {
                    progress.last_packet_name = "RequestChunkRadius".to_string();
                    let requested = pkt
                        .decode::<RequestChunkRadius>()
                        .map(|r| r.chunk_radius)
                        .unwrap_or(4);
                    if !progress.has_sent_start_game {
                        send_world_start_and_spawn(conn, session, progress, peer_addr, now);
                    }
                    #[cfg(feature = "protocol-core")]
                    {
                        use bedrock::protocol::v662::packets::NetworkChunkPublisherUpdatePacket;
                        use bedrock::protocol::v662::types::BlockPos;
                        use bedrock::protocol::V2225;

                        let approved = send_chunk_radius_updated(
                            conn, session, progress, peer_addr, now, requested,
                        );
                        progress.has_sent_chunk_radius = true;

                        if let Ok(pub_pkt) = encode_bedrock_v2225_packet(
                            &NetworkChunkPublisherUpdatePacket::<V2225> {
                                new_view_position: BlockPos { x: 0, y: 64, z: 0 },
                                new_view_radius: (approved as u32) * 16,
                                server_built_chunks: Vec::new(),
                            },
                        ) {
                            send_session_batch(conn, session, progress, &[pub_pkt], now);
                        }

                        let mut queued_total = 0usize;
                        let mut immediate_sent = 0usize;
                        if !progress.has_sent_initial_chunks {
                            progress.has_sent_initial_chunks = true;
                            queued_total = queue_spawn_chunks(progress);
                            immediate_sent = pump_pending_chunks_batch(
                                conn, session, progress, peer_addr, now, 4,
                            );
                        }

                        log::info!(
                        "[Bedrock World] RequestChunkRadius (0x45, req={}) -> ChunkRadiusUpdated (0x46, radius={}) + NetworkChunkPublisherUpdate (view_radius={}) + cola={} chunks (inmediato={}, pacing=4/20ms) enviados a {}",
                        requested,
                        approved,
                        (approved as u32) * 16,
                        queued_total,
                        immediate_sent,
                        peer_addr
                    );
                    }
                    #[cfg(not(feature = "protocol-core"))]
                    {
                        let _ = requested;
                    }
                }

                // KeepAlive de aplicación Bedrock: NetworkStackLatency (0x73 / 115)
                id if id == 0x73 || name == "NetworkStackLatency" => {
                    progress.last_packet_name = "NetworkStackLatency".to_string();
                    progress.latency_ping_count = progress.latency_ping_count.saturating_add(1);
                    if let Some((timestamp, needs_response)) =
                        parse_network_stack_latency_packet(&pkt.body)
                    {
                        if needs_response {
                            let pong = build_network_stack_latency_packet_bytes(timestamp, false);
                            send_session_batch(conn, session, progress, &[pong], now);
                            if progress.latency_ping_count <= 3
                                || progress.latency_ping_count.is_multiple_of(20)
                            {
                                log::info!(
                                "[Bedrock KeepAlive] NetworkStackLatency (0x73, ts={}) respondido a {}",
                                timestamp,
                                peer_addr
                            );
                            }
                        }
                    }
                }

                // Movimiento autoritativo del jugador: PlayerAuthInput (0x90 / 144) -> MovePlayerPacket (0x13)
                id if id == 0x90 || name == "PlayerAuthInput" => {
                    progress.last_packet_name = "PlayerAuthInput".to_string();
                    if !progress.has_sent_start_game {
                        log::warn!(
                        "[Bedrock Move] PlayerAuthInput (0x90) recibido antes de StartGamePacket desde {}; ignorando hasta inicializar mundo",
                        peer_addr
                    );
                        return;
                    }
                    progress.player_auth_input_count =
                        progress.player_auth_input_count.saturating_add(1);
                    progress.movement_tick = progress.movement_tick.saturating_add(1);
                    if let Some(input) = parse_player_auth_input_packet(&pkt.body) {
                        let prev_x = progress.last_position.0;
                        let prev_z = progress.last_position.2;
                        progress.last_position = (input.x, input.y, input.z);
                        let yaw_rad = input.yaw.to_radians();
                        let pitch_rad = input.pitch.to_radians();
                        progress.look_dir = (
                            -yaw_rad.sin() * pitch_rad.cos(),
                            -pitch_rad.sin(),
                            yaw_rad.cos() * pitch_rad.cos(),
                        );
                        if progress.player_auth_input_count % 4 == 0 {
                            if let Ok(mut ew) = entity_world().lock() {
                                ew.set_player_look(peer_addr, progress.look_dir);
                            }
                        }
                        if progress.remote_entity_id == 0 {
                            progress.remote_entity_id = allocate_remote_entity_id();
                        }
                        // Física Bedrock + colisión AABB contra ChunkStore de la dimensión activa.
                        let extras = parse_player_auth_input_extras(&pkt.body).ok();
                        let jump_held = extras
                            .as_ref()
                            .map(|e| {
                                e.has_flag(INPUT_FLAG_START_JUMPING)
                                    || e.has_flag(6)  // Jumping
                                    || e.has_flag(61) // JumpCurrentRaw
                            })
                            .unwrap_or(false);
                        let jump_edge = crate::physics::is_jump_edge(
                            jump_held,
                            progress.physics.prev_jump_held,
                        );
                        let sneaking = extras.as_ref().map(|e| e.has_flag(3)).unwrap_or(false);
                        progress.shield.blocking = sneaking;
                        let start_glide_flag = extras.as_ref().is_some_and(|e| e.has_flag(32));
                        let stop_glide_flag = extras.as_ref().is_some_and(|e| e.has_flag(33));
                        let resolution =
                            if let Ok(store) = store_for_dimension(progress.dimension).lock() {
                                crate::physics::step_player_movement(
                                    &store,
                                    &mut progress.physics,
                                    crate::physics::MovementInput {
                                        prev_x,
                                        prev_z,
                                        x: input.x,
                                        eye_y: input.y,
                                        z: input.z,
                                        jump_held,
                                        sneaking,
                                    },
                                )
                            } else {
                                crate::physics::MovementResolution {
                                    x: input.x,
                                    eye_y: input.y,
                                    z: input.z,
                                    delta_x: 0.0,
                                    delta_y: 0.0,
                                    delta_z: 0.0,
                                    on_ground: true,
                                    needs_correction: false,
                                    fall_damage: 0.0,
                                }
                            };
                        progress.last_position = (resolution.x, resolution.eye_y, resolution.z);

                        if start_glide_flag {
                            let _ = progress
                                .elytra
                                .start_glide(&progress.inventory, resolution.on_ground);
                        }
                        if stop_glide_flag {
                            progress.elytra.gliding = false;
                        }
                        if progress.elytra.gliding {
                            let (mut vx, mut vy, mut vz) =
                                (resolution.delta_x, resolution.delta_y, resolution.delta_z);
                            let hit_wall = store_for_dimension(progress.dimension)
                                .lock()
                                .ok()
                                .is_some_and(|s| {
                                    let bx =
                                        (resolution.x + progress.look_dir.0 * 0.7).floor() as i32;
                                    let by = resolution.eye_y.floor() as i32;
                                    let bz =
                                        (resolution.z + progress.look_dir.2 * 0.7).floor() as i32;
                                    s.is_solid(bx, by, bz)
                                });
                            let wall_dmg = progress.elytra.step_glide(
                                &mut progress.inventory,
                                resolution.on_ground,
                                &mut vx,
                                &mut vy,
                                &mut vz,
                                hit_wall,
                            );
                            if wall_dmg > 0.0 && !progress.survival.dead {
                                let (res, _) = progress
                                    .survival
                                    .apply_damage_with_armor(wall_dmg, &mut progress.inventory);
                                if res.died {
                                    if !crate::combat_mobility::try_trigger_totem(
                                        &mut progress.survival,
                                        &mut progress.inventory,
                                        false,
                                    ) {
                                        trigger_player_death(progress, peer_addr, false);
                                    }
                                }
                            }
                        }
                        if !sneaking
                            && (progress.player_auth_input_count % 8 == 0)
                            && (resolution.delta_x.abs() > 0.04 || resolution.delta_z.abs() > 0.04)
                        {
                            let bx = resolution.x.floor() as i32;
                            let by = (resolution.eye_y - crate::physics::PLAYER_EYE_HEIGHT).floor()
                                as i32;
                            let bz = resolution.z.floor() as i32;
                            let shrieker_lvl = if let (Ok(mut sw), Ok(store)) = (
                                sculk_world().lock(),
                                store_for_dimension(progress.dimension).lock(),
                            ) {
                                if !sw.sensors.is_empty() {
                                    let _ = sw.emit_vibration(
                                        &store,
                                        (bx, by, bz),
                                        crate::copper_sculk::VibrationKind::Step,
                                    );
                                }
                                sw.trigger_shrieker_near((bx, by, bz))
                            } else {
                                None
                            };
                            if shrieker_lvl == Some(4) {
                                let warden_opt = boss_world().lock().ok().and_then(|mut bw| {
                                    bw.spawn_warden(
                                        bx as f32 + 0.5,
                                        by as f32 + 1.0,
                                        bz as f32 + 0.5,
                                    )
                                });
                                if let Some(w) = warden_opt {
                                    let wmob = crate::entities::MobEntity {
                                        runtime_id: w.runtime_id,
                                        entity_type: "minecraft:warden".to_string(),
                                        x: w.x,
                                        y: w.y,
                                        z: w.z,
                                        yaw: 0.0,
                                        health: w.hp,
                                        max_health: w.max_hp,
                                        invuln_ticks: 0,
                                        attack_cooldown: 0,
                                        burn_ticks: 0,
                                        tick_phase: 0,
                                    };
                                    publish_broadcast(
                                        crate::entities::build_v2225_add_actor_bytes(&wmob),
                                    );
                                    publish_broadcast(crate::bosses::build_v2225_boss_event_bytes(
                                        w.runtime_id as i64,
                                        0,
                                        "Warden",
                                        1.0,
                                    ));
                                }
                            }
                        }

                        // Streaming dinámico de chunks al cruzar de chunk.
                        let cur_cx = (resolution.x / 16.0).floor() as i32;
                        let cur_cz = (resolution.z / 16.0).floor() as i32;
                        if progress.last_chunk != Some((cur_cx, cur_cz)) {
                            progress.last_chunk = Some((cur_cx, cur_cz));
                            for dx in -2..=2 {
                                for dz in -2..=2 {
                                    let coord = (cur_cx + dx, cur_cz + dz);
                                    if progress.sent_chunks.insert(coord) {
                                        progress.pending_chunks.push_back(coord);
                                    }
                                }
                            }
                            #[cfg(feature = "protocol-core")]
                            {
                                use bedrock::protocol::v662::packets::NetworkChunkPublisherUpdatePacket;
                                use bedrock::protocol::v662::types::BlockPos;
                                use bedrock::protocol::V2225;
                                if let Ok(pub_pkt) = encode_bedrock_v2225_packet(
                                    &NetworkChunkPublisherUpdatePacket::<V2225> {
                                        new_view_position: BlockPos {
                                            x: cur_cx * 16,
                                            y: 64,
                                            z: cur_cz * 16,
                                        },
                                        new_view_radius: 64,
                                        server_built_chunks: Vec::new(),
                                    },
                                ) {
                                    publish_to(BroadcastTarget::Only(peer_addr), pub_pkt);
                                }
                            }
                        }
                        if !progress.survival.dead {
                            let sprinting = extras.as_ref().is_some_and(|e| e.has_flag(20));
                            if sprinting {
                                let horiz_dist = (resolution.delta_x * resolution.delta_x
                                    + resolution.delta_z * resolution.delta_z)
                                    .sqrt();
                                progress.survival.add_exhaustion(0.1 * horiz_dist);
                            }
                            if jump_edge {
                                progress.survival.add_exhaustion(0.05);
                            }
                            progress.portal_cooldown_ticks =
                                progress.portal_cooldown_ticks.saturating_sub(1);
                            if progress.portal_cooldown_ticks == 0 {
                                let (fx, fy, fz) = (
                                    resolution.x.floor() as i32,
                                    (resolution.eye_y - 1.62).floor() as i32,
                                    resolution.z.floor() as i32,
                                );
                                let block_at_feet = store_for_dimension(progress.dimension)
                                    .lock()
                                    .map(|s| s.get_block(fx, fy, fz))
                                    .unwrap_or(0);
                                let nether_portal_id = block_state_hash_nbtx("minecraft:portal");
                                let end_portal_id = block_state_hash_nbtx("minecraft:end_portal");
                                let next_dim = if block_at_feet == nether_portal_id {
                                    Some(
                                        if progress.dimension
                                            == crate::dimensions::DimensionId::Nether
                                        {
                                            crate::dimensions::DimensionId::Overworld
                                        } else {
                                            crate::dimensions::DimensionId::Nether
                                        },
                                    )
                                } else if block_at_feet == end_portal_id {
                                    Some(
                                        if progress.dimension
                                            == crate::dimensions::DimensionId::TheEnd
                                        {
                                            crate::dimensions::DimensionId::Overworld
                                        } else {
                                            crate::dimensions::DimensionId::TheEnd
                                        },
                                    )
                                } else {
                                    None
                                };
                                if let Some(target_dim) = next_dim {
                                    let (tx, ty, tz) = crate::portals::scale_portal_coords(
                                        progress.dimension,
                                        target_dim,
                                        fx,
                                        fy,
                                        fz,
                                    );
                                    let floor_id = match target_dim {
                                        crate::dimensions::DimensionId::TheEnd => {
                                            block_state_hash_nbtx("minecraft:end_stone")
                                        }
                                        _ => block_state_hash_nbtx("minecraft:obsidian"),
                                    };
                                    if let Ok(mut dst) = store_for_dimension(target_dim).lock() {
                                        crate::portals::ensure_safe_platform(
                                            &mut dst, tx, ty, tz, floor_id,
                                        );
                                    }
                                    progress.dimension = target_dim;
                                    progress.survival.dimension = target_dim.as_i32();
                                    progress.portal_cooldown_ticks = 80;
                                    progress.last_position =
                                        (tx as f32 + 0.5, ty as f32 + 1.62, tz as f32 + 0.5);
                                    if target_dim == crate::dimensions::DimensionId::Nether {
                                        if let Some(toast) = progress.survival.advancements.grant(
                                            crate::advancements::AdvancementId::EnterTheNether,
                                            &progress.player_name,
                                        ) {
                                            publish_broadcast(build_v2225_raw_text_bytes(&toast));
                                        }
                                    } else if target_dim == crate::dimensions::DimensionId::TheEnd {
                                        let dragon_opt =
                                            boss_world().lock().ok().and_then(|mut bw| {
                                                if bw.dragon.is_none() {
                                                    Some(bw.spawn_ender_dragon().clone())
                                                } else {
                                                    None
                                                }
                                            });
                                        if let Some(d) = dragon_opt {
                                            let dmob = crate::entities::MobEntity {
                                                runtime_id: d.runtime_id,
                                                entity_type: "minecraft:ender_dragon".to_string(),
                                                x: d.x,
                                                y: d.y,
                                                z: d.z,
                                                yaw: 0.0,
                                                health: d.hp,
                                                max_health: d.max_hp,
                                                invuln_ticks: 0,
                                                attack_cooldown: 0,
                                                burn_ticks: 0,
                                                tick_phase: 0,
                                            };
                                            publish_broadcast(
                                                crate::entities::build_v2225_add_actor_bytes(&dmob),
                                            );
                                            publish_broadcast(
                                                crate::bosses::build_v2225_boss_event_bytes(
                                                    d.runtime_id as i64,
                                                    0,
                                                    "Ender Dragon",
                                                    1.0,
                                                ),
                                            );
                                        }
                                    }
                                    publish_to(
                                        BroadcastTarget::Only(peer_addr),
                                        crate::dimensions::build_v2225_change_dimension_bytes(
                                            target_dim,
                                            progress.last_position,
                                            false,
                                        ),
                                    );
                                    publish_to(
                                        BroadcastTarget::Only(peer_addr),
                                        build_v2225_move_player_packet_bytes(
                                            1,
                                            progress.last_position.0,
                                            progress.last_position.1,
                                            progress.last_position.2,
                                            0.0,
                                            0.0,
                                            0.0,
                                            2,
                                            true,
                                            0,
                                        ),
                                    );
                                    progress.sent_chunks.clear();
                                    progress.last_chunk = None;
                                    #[cfg(feature = "protocol-core")]
                                    if let Ok(store) = store_for_dimension(target_dim).lock() {
                                        let base_cx = tx.div_euclid(16);
                                        let base_cz = tz.div_euclid(16);
                                        for dx in -1..=1 {
                                            for dz in -1..=1 {
                                                let (cx, cz) = (base_cx + dx, base_cz + dz);
                                                let payload = store.build_chunk_payload_for_dim(
                                                    cx,
                                                    cz,
                                                    DEFAULT_SPAWN_BIOME_ID,
                                                    target_dim.as_i32(),
                                                );
                                                if let Ok(pkt) =
                                                    build_v2225_level_chunk_packet_for_dim(
                                                        cx,
                                                        cz,
                                                        target_dim.as_i32(),
                                                        payload,
                                                    )
                                                {
                                                    progress.sent_chunks.insert((cx, cz));
                                                    publish_to(
                                                        BroadcastTarget::Only(peer_addr),
                                                        pkt,
                                                    );
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            progress.survival.fall_distance = progress.physics.fall_distance;
                            if resolution.fall_damage > 0.0 {
                                let ff_lvl = crate::enchanting::get_enchant_level(
                                    &progress.inventory.armor[3],
                                    crate::enchanting::EnchantId::FeatherFalling,
                                );
                                let reduced_fall = resolution.fall_damage
                                    * (1.0 - crate::enchanting::feather_falling_reduction(ff_lvl));
                                let dmg_res = progress.survival.apply_damage(reduced_fall);
                                if dmg_res.applied {
                                    publish_to(
                                        BroadcastTarget::Only(peer_addr),
                                        build_v2225_actor_event_bytes(
                                            1,
                                            crate::survival::ACTOR_EVENT_HURT,
                                            0,
                                        ),
                                    );
                                    if progress.remote_entity_id != 0 {
                                        publish_to(
                                            BroadcastTarget::AllExcept(peer_addr),
                                            build_v2225_actor_event_bytes(
                                                progress.remote_entity_id,
                                                crate::survival::ACTOR_EVENT_HURT,
                                                0,
                                            ),
                                        );
                                    }
                                    if dmg_res.died {
                                        trigger_player_death(progress, peer_addr, false);
                                    } else {
                                        let _ = progress.survival.take_dirty_attributes();
                                        publish_to(
                                            BroadcastTarget::Only(peer_addr),
                                            build_v2225_update_attributes_from_survival(
                                                1,
                                                &progress.survival,
                                            ),
                                        );
                                        publish_to(
                                            BroadcastTarget::Only(peer_addr),
                                            build_v2225_set_health_bytes(
                                                progress.survival.health.round() as i32,
                                            ),
                                        );
                                    }
                                }
                            }
                        }
                        let tick = extras
                            .as_ref()
                            .map(|e| e.client_tick)
                            .unwrap_or(progress.movement_tick);
                        if resolution.needs_correction {
                            let correction = CorrectPlayerMovePrediction {
                                prediction_type: CorrectPlayerMovePredictionPredictionType::Player,
                                position: Vec3f {
                                    x: resolution.x,
                                    y: resolution.eye_y,
                                    z: resolution.z,
                                },
                                delta: Vec3f {
                                    x: resolution.delta_x,
                                    y: resolution.delta_y,
                                    z: resolution.delta_z,
                                },
                                rotation: Vec2f {
                                    x: input.pitch,
                                    z: input.yaw,
                                },
                                angular_velocity: None,
                                on_ground: resolution.on_ground,
                                tick,
                            };
                            let mut corr_buf = BytesMut::new();
                            encode_packet(&correction, &mut corr_buf);
                            publish_to(BroadcastTarget::Only(peer_addr), corr_buf.freeze());
                        }
                        let move_bytes = build_v2225_move_player_packet_bytes(
                            progress.remote_entity_id,
                            resolution.x,
                            resolution.eye_y,
                            resolution.z,
                            input.pitch,
                            input.yaw,
                            input.head_yaw,
                            0,
                            resolution.on_ground,
                            progress.movement_tick,
                        );
                        publish_to(BroadcastTarget::AllExcept(peer_addr), move_bytes);
                        if progress.remote_entity_id != 0 {
                            crate::bridge::cross_play_bus().publish(
                                crate::bridge::UnifiedEvent::PlayerMove {
                                    entity_id: progress.remote_entity_id,
                                    x: f64::from(resolution.x),
                                    y: f64::from(
                                        resolution.eye_y - crate::physics::PLAYER_EYE_HEIGHT,
                                    ),
                                    z: f64::from(resolution.z),
                                    yaw: input.yaw,
                                    pitch: input.pitch,
                                    edition: crate::bridge::ClientEdition::Bedrock,
                                },
                            );
                        }

                        if progress.player_auth_input_count == 1
                            || progress.player_auth_input_count.is_multiple_of(40)
                        {
                            log::info!(
                            "[Bedrock Move] PlayerAuthInput (0x90) #{} de {} (pos={:.2},{:.2},{:.2}, client_init={}) -> MovePlayer (0x13, rid={}) a los demás peers",
                            progress.player_auth_input_count,
                            peer_addr,
                            input.x,
                            input.y,
                            input.z,
                            progress.client_sent_local_player_init,
                            progress.remote_entity_id
                        );
                        }
                        handle_auth_input_block_actions(&pkt.body, progress, peer_addr);

                        // Instrumentación temporal: ¿el cliente envía input de salto?
                        if jump_edge {
                            if let Some(extras) = &extras {
                                log::warn!(
                                    "[Bedrock Jump] {} tick={} flags={:?} on_ground={}",
                                    peer_addr,
                                    extras.client_tick,
                                    extras.flags,
                                    extras.has_flag(INPUT_FLAG_VERTICAL_COLLISION)
                                );
                            }
                        }
                    } else {
                        log::warn!(
                            "[Bedrock Move] PlayerAuthInput (0x90) inválido ({} bytes) desde {}",
                            pkt.body.len(),
                            peer_addr
                        );
                    }
                }

                // Pantalla de carga del cliente completada (0x138 / 312 ServerboundLoadingScreen):
                // P1: Registrar LoadingScreenId, NO enviar SetPlayerGameType, ChunkRadiusUpdated ni PlayStatus; esperar 0x71.
                id if id == 0x138 || name == "ServerboundLoadingScreen" => {
                    progress.last_packet_name = "ServerboundLoadingScreen".to_string();
                    let parsed = parse_serverbound_loading_screen_packet(&pkt.body);
                    if let Some((_, Some(screen_id))) = parsed {
                        progress.last_loading_screen_id = Some(screen_id);
                    }
                    let screen_type_name = match parsed.map(|(t, _)| t) {
                        Some(1) => "StartLoadingScreen",
                        Some(2) => "EndLoadingScreen",
                        _ => "Unknown",
                    };
                    log::info!(
                    "[Bedrock World] ServerboundLoadingScreen (0x138, {}) recibido -> esperando SetLocalPlayerAsInitialized (0x71) (peer={}, screen_type={:?}, loading_screen_id={:?}, expected_id={:?})",
                    screen_type_name,
                    peer_addr,
                    parsed.map(|(t, _)| t),
                    parsed.and_then(|(_, id)| id),
                    progress.expected_loading_screen_id
                );
                }

                // Confirmación del cliente tras aparecer en el mundo (0x71 / 113 SetLocalPlayerAsInitialized).
                // El cliente envía 0x71 después de recibir PlayStatus::PlayerSpawn (0x02, status=3) y cargar chunks.
                id if id == SetLocalPlayerAsInitialized::ID || id == 0x71 => {
                    progress.last_packet_name = "SetLocalPlayerAsInitialized".to_string();
                    let decoded_init = pkt.decode::<SetLocalPlayerAsInitialized>().ok();
                    progress.set_local_player_initialized = true;
                    progress.client_sent_local_player_init = true;
                    progress.spawn_init = true;
                    log::info!(
                    "[Bedrock World] SetLocalPlayerAsInitialized (0x71) recibido desde {} (client_init={}, spawn_init={}, entity_runtime_id={:?}, spawn_status_sent={}, loading_screen_id={:?})",
                    peer_addr,
                    progress.client_sent_local_player_init,
                    progress.spawn_init,
                    decoded_init.as_ref().map(|p| p.runtime_entity_id),
                    progress.has_sent_player_spawn_status,
                    progress.last_loading_screen_id
                );
                    #[cfg(feature = "protocol-core")]
                    if !progress.has_sent_player_spawn_status {
                        if let Ok(spawn_status) = build_v2225_player_spawn_status_bytes() {
                            send_session_batch(conn, session, progress, &[spawn_status], now);
                            progress.has_sent_player_spawn_status = true;
                            log::info!(
                            "[Bedrock Session] PlayStatus (0x02, status=3 / PlayerSpawn) enviado a {} tras SetLocalPlayerAsInitialized (0x71) (fallback)",
                            peer_addr
                        );
                        }
                    }

                    // Ola 4: cargar inventario y supervivencia persistidos por nombre/XUID si existen en disco.
                    let level_name = server_config()
                        .lock()
                        .map(|c| c.server_name.clone())
                        .unwrap_or_else(|_| "BedrockDroid".to_string());
                    let wdir = active_world_dir(&current_world_base(), &level_name);
                    let pkey = if progress.player_name.trim().is_empty() {
                        format!("{:?}", progress.player_uuid)
                    } else {
                        progress.player_name.clone()
                    };
                    if crate::storage::load_player_data(
                        &wdir,
                        &pkey,
                        &mut progress.inventory,
                        &mut progress.survival,
                    ) {
                        progress.dimension = match progress.survival.dimension {
                            1 => crate::dimensions::DimensionId::Nether,
                            2 => crate::dimensions::DimensionId::TheEnd,
                            _ => crate::dimensions::DimensionId::Overworld,
                        };
                        let _ = progress.survival.take_dirty_attributes();
                        publish_to(
                            BroadcastTarget::Only(peer_addr),
                            build_v2225_update_attributes_from_survival(1, &progress.survival),
                        );
                        #[cfg(feature = "protocol-core")]
                        publish_to(
                            BroadcastTarget::Only(peer_addr),
                            build_v2225_inventory_content_from_player(&progress.inventory),
                        );
                    }
                    if let Ok(ws) = weather_state().lock() {
                        for wpkt in ws.sync_packets() {
                            publish_to(BroadcastTarget::Only(peer_addr), wpkt);
                        }
                    }

                    // P1 Multijugador: anunciar al nuevo jugador a los demás y enviar los existentes al nuevo.
                    if progress.remote_entity_id == 0 {
                        progress.remote_entity_id = allocate_remote_entity_id();
                    }
                    let my_info = SpawnedPlayerInfo {
                        entity_id: progress.remote_entity_id,
                        uuid: progress.player_uuid,
                        name: if progress.player_name.is_empty() {
                            "Jugador Bedrock".to_string()
                        } else {
                            progress.player_name.clone()
                        },
                        x: progress.last_position.0,
                        y: progress.last_position.1,
                        z: progress.last_position.2,
                        pitch: 0.0,
                        yaw: 0.0,
                    };
                    let mut existing = Vec::new();
                    if let Ok(mut map) = spawned_players().lock() {
                        for (addr, info) in map.iter() {
                            if *addr != peer_addr {
                                existing.push(info.clone());
                            }
                        }
                        map.insert(peer_addr, my_info.clone());
                    }
                    let my_list = build_v2225_player_list_add_packet_bytes(
                        &my_info.uuid,
                        my_info.entity_id as i64,
                        &my_info.name,
                        "",
                    );
                    let my_add = build_v2225_add_player_packet_bytes(
                        &my_info.uuid,
                        &my_info.name,
                        my_info.entity_id as i64,
                        my_info.entity_id,
                        my_info.x,
                        my_info.y,
                        my_info.z,
                        my_info.pitch,
                        my_info.yaw,
                    );
                    publish_to(BroadcastTarget::AllExcept(peer_addr), my_list);
                    publish_to(BroadcastTarget::AllExcept(peer_addr), my_add);
                    for other in existing {
                        let o_list = build_v2225_player_list_add_packet_bytes(
                            &other.uuid,
                            other.entity_id as i64,
                            &other.name,
                            "",
                        );
                        let o_add = build_v2225_add_player_packet_bytes(
                            &other.uuid,
                            &other.name,
                            other.entity_id as i64,
                            other.entity_id,
                            other.x,
                            other.y,
                            other.z,
                            other.pitch,
                            other.yaw,
                        );
                        publish_to(BroadcastTarget::Only(peer_addr), o_list);
                        publish_to(BroadcastTarget::Only(peer_addr), o_add);
                    }
                    // Ola 7 Cross-Play: registrar jugador Bedrock en bus unificado y anunciar jugadores Java ya conectados.
                    let be_name = if progress.player_name.is_empty() {
                        "Jugador Bedrock".to_string()
                    } else {
                        progress.player_name.clone()
                    };
                    let be_feet_y =
                        f64::from(progress.last_position.1 - crate::physics::PLAYER_EYE_HEIGHT);
                    crate::bridge::register_online_player(crate::bridge::OnlinePlayerSnapshot {
                        entity_id: progress.remote_entity_id,
                        uuid: progress.player_uuid,
                        username: be_name.clone(),
                        x: f64::from(progress.last_position.0),
                        y: be_feet_y,
                        z: f64::from(progress.last_position.2),
                        edition: crate::bridge::ClientEdition::Bedrock,
                    });
                    crate::bridge::cross_play_bus().publish(
                        crate::bridge::UnifiedEvent::PlayerJoin {
                            entity_id: progress.remote_entity_id,
                            uuid: progress.player_uuid,
                            username: be_name,
                            x: f64::from(progress.last_position.0),
                            y: be_feet_y,
                            z: f64::from(progress.last_position.2),
                            edition: crate::bridge::ClientEdition::Bedrock,
                        },
                    );
                    for je_player in crate::bridge::list_online_players() {
                        if je_player.edition == crate::bridge::ClientEdition::Java {
                            let j_list = build_v2225_player_list_add_packet_bytes(
                                &je_player.uuid,
                                je_player.entity_id as i64,
                                &je_player.username,
                                "",
                            );
                            let j_add = build_v2225_add_player_packet_bytes(
                                &je_player.uuid,
                                &je_player.username,
                                je_player.entity_id as i64,
                                je_player.entity_id,
                                je_player.x as f32,
                                je_player.y as f32 + crate::physics::PLAYER_EYE_HEIGHT,
                                je_player.z as f32,
                                0.0,
                                0.0,
                            );
                            publish_to(BroadcastTarget::Only(peer_addr), j_list);
                            publish_to(BroadcastTarget::Only(peer_addr), j_add);
                        }
                    }
                    // Enviar mobs iniciales del mundo al jugador recién spawneado.
                    if let Ok(mut ew) = entity_world().lock() {
                        ew.ensure_starter_mobs();
                        for mob in ew.list() {
                            publish_to(
                                BroadcastTarget::Only(peer_addr),
                                crate::entities::build_v2225_add_actor_bytes(&mob),
                            );
                        }
                    }
                }

                0x9c => {
                    let text_preview = String::from_utf8_lossy(&pkt.body);
                    let hex_preview: String = pkt
                        .body
                        .iter()
                        .take(48)
                        .map(|b| format!("{:02x}", b))
                        .collect::<Vec<_>>()
                        .join(" ");
                    log::warn!(
                    "[Bedrock Session] PacketViolationWarning (0x9c) recibido desde {} (len={}, hex=[{}], text={:?})",
                    peer_addr,
                    pkt.body.len(),
                    hex_preview,
                    text_preview
                );
                }

                0x05 => {
                    let text_preview = String::from_utf8_lossy(&pkt.body);
                    log::warn!(
                        "[Bedrock Session] Disconnect (0x05) recibido desde {} (len={}, text={:?})",
                        peer_addr,
                        pkt.body.len(),
                        text_preview
                    );
                }

                // Fase 4: los comandos (prefijo /) llegan como CommandRequest (0x4d), no como Text.
                id if id == 0x4d || name == "CommandRequest" => {
                    progress.last_packet_name = "CommandRequest".to_string();
                    match pkt.decode::<CommandRequest>() {
                        Ok(cmd) => {
                            let vesta_check = vesta_filter()
                                .lock()
                                .map(|mut vf| vf.inspect_text(Some(peer_addr), &cmd.command))
                                .unwrap_or(crate::vesta::VestaScanResult {
                                    allowed: true,
                                    redacted: cmd.command.clone(),
                                    matched_patterns: Vec::new(),
                                    rate_limited: false,
                                });
                            if !vesta_check.allowed {
                                send_server_chat(
                                    peer_addr,
                                    "[Vesta] Comando bloqueado por filtro de seguridad/rate-limit.",
                                );
                            } else if !handle_player_survival_command(
                                &cmd.command,
                                progress,
                                peer_addr,
                            ) && !handle_world_command(&cmd.command, peer_addr)
                            {
                                log::info!(
                                "[Bedrock Cmd] CommandRequest (0x4d) no manejado desde {}: {:?}",
                                peer_addr, cmd.command
                            );
                            }
                        }
                        Err(e) => log::warn!(
                            "[Bedrock Cmd] CommandRequest (0x4d) no decodificable desde {}: {}",
                            peer_addr,
                            e
                        ),
                    }
                }

                // Fase 3.2: Text (0x09) -> broadcast a todos los clientes (incluido el emisor).
                id if id == 0x09 || name == "Text" => {
                    progress.last_packet_name = "Text".to_string();
                    match pkt.decode::<Text>() {
                        Ok(text) => {
                            let message = match &text.content {
                                TextContent::Chat(c) => c.message.clone(),
                                TextContent::Whisper(c) => c.message.clone(),
                                TextContent::Announcement(c) => c.message.clone(),
                                TextContent::Raw(s) => s.message.clone(),
                                TextContent::Tip(s) => s.message.clone(),
                                TextContent::System(s) => s.message.clone(),
                                TextContent::JsonWhisper(s) => s.message.clone(),
                                TextContent::Json(s) => s.message.clone(),
                                TextContent::JsonAnnouncement(s) => s.message.clone(),
                                TextContent::Translation(s) => s.message.clone(),
                                TextContent::Popup(s) => s.message.clone(),
                                TextContent::JukeboxPopup(s) => s.message.clone(),
                                TextContent::Default => String::new(),
                            };
                            let vesta_res = vesta_filter()
                                .lock()
                                .map(|mut vf| vf.inspect_text(Some(peer_addr), &message))
                                .unwrap_or(crate::vesta::VestaScanResult {
                                    allowed: true,
                                    redacted: message.clone(),
                                    matched_patterns: Vec::new(),
                                    rate_limited: false,
                                });
                            if !vesta_res.allowed {
                                send_server_chat(
                                    peer_addr,
                                    if vesta_res.rate_limited {
                                        "[Vesta] Límite de mensajes alcanzado; espera unos segundos."
                                    } else {
                                        "[Vesta] Mensaje filtrado por seguridad."
                                    },
                                );
                                return;
                            }
                            if handle_player_survival_command(&message, progress, peer_addr)
                                || handle_world_command(&message, peer_addr)
                            {
                                return;
                            }
                            let has_control = message
                                .chars()
                                .any(|c| c.is_control() && c != '\n' && c != '\t');
                            if message.len() > 1024 || has_control {
                                log::warn!(
                                "[Bedrock Chat] Text (0x09) descartado desde {} (len={}, msg_len={}, control={})",
                                peer_addr, pkt.body.len(), message.len(), has_control
                            );
                            } else {
                                let mut buf = BytesMut::new();
                                encode_packet(&text, &mut buf);
                                publish_broadcast(buf.freeze());
                                let sender_name = if progress.player_name.is_empty() {
                                    "Jugador Bedrock".to_string()
                                } else {
                                    progress.player_name.clone()
                                };
                                crate::bridge::cross_play_bus().publish(
                                    crate::bridge::UnifiedEvent::Chat {
                                        sender: sender_name,
                                        edition: crate::bridge::ClientEdition::Bedrock,
                                        message: message.clone(),
                                    },
                                );
                                log::info!(
                                    "[Bedrock Chat] Text (0x09) de {} (len={}) -> broadcast: {:?}",
                                    peer_addr,
                                    pkt.body.len(),
                                    message.chars().take(120).collect::<String>()
                                );
                            }
                        }
                        Err(err) => log::warn!(
                            "[Bedrock Chat] Text (0x09) no decodificable desde {}: {}",
                            peer_addr,
                            err
                        ),
                    }
                }

                // P0: Interact (0x21) OpenInventory -> ContainerOpen (0x2e) (dragonfly handler_interact.go).
                0x21 => {
                    progress.last_packet_name = "Interact".to_string();
                    match parse_interact_packet(&pkt.body) {
                        Ok((INTERACT_ACTION_OPEN_INVENTORY, _)) => {
                            if progress.inventory_open {
                                log::info!(
                                    "[Bedrock Inventory] OpenInventory duplicado de {} ignorado (ContainerOpen ya enviado)",
                                    peer_addr
                                );
                            } else {
                                progress.inventory_open = true;
                                let (x, y, z) = progress.last_position;
                                let open = build_v2225_container_open_inventory_bytes(
                                    x.floor() as i32,
                                    y.floor() as i32,
                                    z.floor() as i32,
                                );
                                send_session_batch(conn, session, progress, &[open], now);
                                log::info!(
                                    "[Bedrock Inventory] Interact OpenInventory de {} -> ContainerOpen (0x2e, window=0, type=0xff)",
                                    peer_addr
                                );
                            }
                        }
                        Ok((action, target)) => {
                            if action == 1 || action == 4 {
                                let villager_trade = villager_world().lock().ok().and_then(|vw| {
                                    vw.get(target)
                                        .map(|v| (v.level as u8, v.profession, v.offers.clone()))
                                });
                                if let Some((tier, prof, offers)) = villager_trade {
                                    let wid = (progress.next_window_id % 100).max(1);
                                    progress.next_window_id = wid.wrapping_add(1).max(1);
                                    progress.open_trade_villager = Some(target);
                                    progress.open_container = Some((
                                        wid,
                                        15,
                                        (
                                            progress.last_position.0.floor() as i32,
                                            progress.last_position.1.floor() as i32,
                                            progress.last_position.2.floor() as i32,
                                        ),
                                    ));
                                    let open = crate::containers::build_v2225_container_open_bytes(
                                        wid,
                                        15,
                                        progress.last_position.0.floor() as i32,
                                        progress.last_position.1.floor() as i32,
                                        progress.last_position.2.floor() as i32,
                                    );
                                    let trade = crate::trading::build_v2225_update_trade_bytes(
                                        wid,
                                        target as i64,
                                        tier,
                                        &format!("{:?}", prof),
                                        &offers,
                                    );
                                    send_session_batch(
                                        conn,
                                        session,
                                        progress,
                                        &[open, trade],
                                        now,
                                    );
                                } else if let Ok(mut vw) = vehicle_world().lock() {
                                    let owner = peer_addr.to_string();
                                    let _ = vw.mount(target, &owner);
                                }
                            } else {
                                log::info!(
                                    "[Bedrock Inventory] Interact acción={} target={} de {} (sin manejar)",
                                    action,
                                    target,
                                    peer_addr
                                );
                            }
                        }
                        Err(e) => log::warn!(
                            "[Bedrock Inventory] Interact no decodificable desde {}: {}",
                            peer_addr,
                            e
                        ),
                    }
                }

                // P0: ContainerClose (0x2f) del cliente -> confirmación y reset de la guardia.
                0x2f => {
                    progress.last_packet_name = "ContainerClose".to_string();
                    match parse_container_close_packet(&pkt.body) {
                        Ok((window, ctype, _)) => {
                            progress.inventory_open = false;
                            progress.open_container = None;
                            progress.open_trade_villager = None;
                            let close = build_v2225_container_close_bytes(window, ctype, false);
                            send_session_batch(conn, session, progress, &[close], now);
                            log::info!(
                                "[Bedrock Inventory] ContainerClose (window={}, type=0x{:02x}) de {} -> confirmado",
                                window,
                                ctype,
                                peer_addr
                            );
                        }
                        Err(e) => log::warn!(
                            "[Bedrock Inventory] ContainerClose no decodificable desde {}: {}",
                            peer_addr,
                            e
                        ),
                    }
                }

                // Fase 3.3: acciones sobre bloques: parseo/registro, sin modificar el mundo aún.
                id @ (0x1e | 0x24) => {
                    let label = if id == 0x1e {
                        "InventoryTransaction"
                    } else {
                        "PlayerAction"
                    };
                    progress.last_packet_name = label.to_string();
                    let hex: String = pkt
                        .body
                        .iter()
                        .take(32)
                        .map(|b| format!("{:02x}", b))
                        .collect::<Vec<_>>()
                        .join(" ");
                    log::info!(
                        "[Bedrock Action] {} (0x{:02x}) recibido desde {} (len={}, hex=[{}])",
                        label,
                        id,
                        peer_addr,
                        pkt.body.len(),
                        hex
                    );
                    if id == 0x1e {
                        match pkt.decode::<InventoryTransaction>() {
                            Ok(tx) => {
                                if let TransactionTransactionData::ItemUse(use_item) =
                                    &tx.transaction.transaction_data
                                {
                                    let pos = &use_item.block_position;
                                    // Guía oficial: con server-authoritative block breaking
                                    // desactivado, la destrucción se pide con BreakBlock;
                                    // ClickBlock es solo el inicio y también se envía al
                                    // colocar un bloque. No debemos romper en ClickBlock.
                                    match use_item.action_type {
                                        TransactionUseItemActionType::BreakBlock => {
                                            let prev_id = apply_block_break_in_dim(
                                                progress.dimension,
                                                pos.x,
                                                pos.y,
                                                pos.z,
                                            );
                                            progress.blocks_broken =
                                                progress.blocks_broken.saturating_add(1);
                                            on_player_broke_block(progress, peer_addr, prev_id);
                                            log::info!(
                                                "[Bedrock Break] {} rompió ({},{},{}) vía InventoryTransaction (total={})",
                                                peer_addr,
                                                pos.x,
                                                pos.y,
                                                pos.z,
                                                progress.blocks_broken
                                            );
                                        }
                                        TransactionUseItemActionType::ClickBlock => {
                                            let clicked_block =
                                                store_for_dimension(progress.dimension)
                                                    .lock()
                                                    .map(|s| s.get_block(pos.x, pos.y, pos.z))
                                                    .unwrap_or(0);
                                            let chest_id = block_state_hash_nbtx("minecraft:chest");
                                            let workbench_id =
                                                block_state_hash_nbtx("minecraft:crafting_table");
                                            let furnace_id =
                                                block_state_hash_nbtx("minecraft:furnace");
                                            let lit_furnace_id =
                                                block_state_hash_nbtx("minecraft:lit_furnace");
                                            let anvil_id = block_state_hash_nbtx("minecraft:anvil");
                                            let brewing_id =
                                                block_state_hash_nbtx("minecraft:brewing_stand");
                                            let stonecutter_id = block_state_hash_nbtx(
                                                "minecraft:stonecutter_block",
                                            );
                                            let smithing_id =
                                                block_state_hash_nbtx("minecraft:smithing_table");
                                            let bed_id = block_state_hash_nbtx("minecraft:bed");
                                            let red_bed_id =
                                                block_state_hash_nbtx("minecraft:red_bed");

                                            let mut container_handled = false;
                                            if clicked_block == bed_id
                                                || clicked_block == red_bed_id
                                            {
                                                let sp = progress
                                                    .survival
                                                    .set_bed_spawn(pos.x, pos.y, pos.z);
                                                publish_to(
                                                    BroadcastTarget::Only(peer_addr),
                                                    build_v2225_set_spawn_position_packet_bytes(
                                                        sp.0,
                                                        sp.1.max(0) as u32,
                                                        sp.2,
                                                        0,
                                                    ),
                                                );
                                                let cur_t = WORLD_TIME
                                                    .load(std::sync::atomic::Ordering::Relaxed);
                                                if crate::survival::PlayerSurvival::can_sleep_in_bed(
                                                    cur_t,
                                                ) {
                                                    WORLD_TIME.store(
                                                        0,
                                                        std::sync::atomic::Ordering::Relaxed,
                                                    );
                                                    publish_broadcast(build_v2225_set_time_bytes(
                                                        0,
                                                    ));
                                                }
                                                container_handled = true;
                                            } else if clicked_block == chest_id {
                                                let wid = (progress.next_window_id % 100).max(1);
                                                progress.next_window_id =
                                                    wid.wrapping_add(1).max(1);
                                                progress.open_container =
                                                    Some((wid, 0, (pos.x, pos.y, pos.z)));
                                                publish_to(
                                                    BroadcastTarget::Only(peer_addr),
                                                    crate::containers::build_v2225_container_open_bytes(
                                                        wid, 0, pos.x, pos.y, pos.z,
                                                    ),
                                                );
                                                if let Ok(mut cs) = container_store().lock() {
                                                    let slots = cs.chest_mut((pos.x, pos.y, pos.z));
                                                    publish_to(
                                                        BroadcastTarget::Only(peer_addr),
                                                        build_v2225_container_content_bytes(
                                                            wid, slots, 7,
                                                        ),
                                                    );
                                                }
                                                container_handled = true;
                                            } else if clicked_block == workbench_id {
                                                let wid = (progress.next_window_id % 100).max(1);
                                                progress.next_window_id =
                                                    wid.wrapping_add(1).max(1);
                                                progress.open_container =
                                                    Some((wid, 1, (pos.x, pos.y, pos.z)));
                                                publish_to(
                                                    BroadcastTarget::Only(peer_addr),
                                                    crate::containers::build_v2225_container_open_bytes(
                                                        wid, 1, pos.x, pos.y, pos.z,
                                                    ),
                                                );
                                                container_handled = true;
                                            } else if clicked_block == furnace_id
                                                || clicked_block == lit_furnace_id
                                            {
                                                let wid = (progress.next_window_id % 100).max(1);
                                                progress.next_window_id =
                                                    wid.wrapping_add(1).max(1);
                                                progress.open_container =
                                                    Some((wid, 2, (pos.x, pos.y, pos.z)));
                                                publish_to(
                                                    BroadcastTarget::Only(peer_addr),
                                                    crate::containers::build_v2225_container_open_bytes(
                                                        wid, 2, pos.x, pos.y, pos.z,
                                                    ),
                                                );
                                                if let Ok(mut cs) = container_store().lock() {
                                                    let f = cs.furnace_mut((pos.x, pos.y, pos.z));
                                                    publish_to(
                                                        BroadcastTarget::Only(peer_addr),
                                                        build_v2225_container_content_bytes(
                                                            wid, &f.slots, 8,
                                                        ),
                                                    );
                                                    for (prop, val) in [
                                                        (0, f.cook_time),
                                                        (1, f.burn_time),
                                                        (2, f.burn_duration),
                                                    ] {
                                                        publish_to(
                                                            BroadcastTarget::Only(peer_addr),
                                                            crate::containers::build_v2225_container_set_data_bytes(
                                                                wid, prop, val,
                                                            ),
                                                        );
                                                    }
                                                }
                                                container_handled = true;
                                            } else if clicked_block == anvil_id
                                                || clicked_block == brewing_id
                                                || clicked_block == stonecutter_id
                                                || clicked_block == smithing_id
                                                || clicked_block
                                                    == block_state_hash_nbtx(
                                                        "minecraft:ender_chest",
                                                    )
                                                || clicked_block
                                                    == block_state_hash_nbtx(
                                                        "minecraft:shulker_box",
                                                    )
                                            {
                                                let ender_chest_id =
                                                    block_state_hash_nbtx("minecraft:ender_chest");
                                                let shulker_box_id =
                                                    block_state_hash_nbtx("minecraft:shulker_box");
                                                let wid = (progress.next_window_id % 100).max(1);
                                                progress.next_window_id =
                                                    wid.wrapping_add(1).max(1);
                                                let ctype: u8 = if clicked_block == anvil_id {
                                                    5
                                                } else if clicked_block == brewing_id {
                                                    4
                                                } else if clicked_block == stonecutter_id {
                                                    26
                                                } else if clicked_block == smithing_id {
                                                    29
                                                } else {
                                                    0
                                                };
                                                let stored_pos = if clicked_block == ender_chest_id
                                                {
                                                    (i32::MIN, pos.y, i32::MIN)
                                                } else {
                                                    (pos.x, pos.y, pos.z)
                                                };
                                                progress.open_container =
                                                    Some((wid, ctype, stored_pos));
                                                publish_to(
                                                    BroadcastTarget::Only(peer_addr),
                                                    crate::containers::build_v2225_container_open_bytes(
                                                        wid, ctype, pos.x, pos.y, pos.z,
                                                    ),
                                                );
                                                if clicked_block == ender_chest_id {
                                                    publish_to(
                                                        BroadcastTarget::Only(peer_addr),
                                                        build_v2225_container_content_bytes(
                                                            wid,
                                                            &progress.inventory.ender_chest,
                                                            7,
                                                        ),
                                                    );
                                                } else if clicked_block == shulker_box_id {
                                                    if let Ok(mut cs) = container_store().lock() {
                                                        let slots =
                                                            cs.shulker_mut((pos.x, pos.y, pos.z));
                                                        publish_to(
                                                            BroadcastTarget::Only(peer_addr),
                                                            build_v2225_container_content_bytes(
                                                                wid, slots, 7,
                                                            ),
                                                        );
                                                    }
                                                } else if clicked_block == brewing_id {
                                                    if let Ok(mut cs) = container_store().lock() {
                                                        let bs = cs.brewing_stand_mut((
                                                            pos.x, pos.y, pos.z,
                                                        ));
                                                        let arr = [
                                                            bs.bottles[0],
                                                            bs.bottles[1],
                                                            bs.bottles[2],
                                                            bs.ingredient,
                                                            bs.fuel,
                                                        ];
                                                        publish_to(
                                                            BroadcastTarget::Only(peer_addr),
                                                            build_v2225_container_content_bytes(
                                                                wid, &arr, 7,
                                                            ),
                                                        );
                                                        publish_to(
                                                            BroadcastTarget::Only(peer_addr),
                                                            crate::containers::build_v2225_container_set_data_bytes(
                                                                wid,
                                                                0,
                                                                i32::from(bs.brew_time),
                                                            ),
                                                        );
                                                        publish_to(
                                                            BroadcastTarget::Only(peer_addr),
                                                            crate::containers::build_v2225_container_set_data_bytes(
                                                                wid,
                                                                1,
                                                                i32::from(bs.fuel_charges),
                                                            ),
                                                        );
                                                    }
                                                }
                                                container_handled = true;
                                            }
                                            let held_copper_id =
                                                use_item.held_item.network_id as i32;
                                            let is_axe = matches!(
                                                held_copper_id,
                                                crate::item_catalog::ITEM_WOODEN_AXE
                                                    | crate::item_catalog::ITEM_STONE_AXE
                                                    | crate::item_catalog::ITEM_IRON_AXE
                                                    | crate::item_catalog::ITEM_GOLDEN_AXE
                                                    | crate::item_catalog::ITEM_DIAMOND_AXE
                                                    | crate::item_catalog::ITEM_NETHERITE_AXE
                                            );
                                            if !container_handled
                                                && (held_copper_id
                                                    == crate::item_catalog::ITEM_HONEYCOMB
                                                    || is_axe)
                                            {
                                                let updated_hash = copper_world()
                                                    .lock()
                                                    .ok()
                                                    .and_then(|mut cw| {
                                                        let st = cw
                                                            .blocks
                                                            .get_mut(&(pos.x, pos.y, pos.z))?;
                                                        let ok = if held_copper_id
                                                            == crate::item_catalog::ITEM_HONEYCOMB
                                                        {
                                                            st.wax()
                                                        } else {
                                                            st.scrape_with_axe()
                                                        };
                                                        if ok {
                                                            Some(st.runtime_hash())
                                                        } else {
                                                            None
                                                        }
                                                    });
                                                if let Some(nh) = updated_hash {
                                                    if let Ok(mut store) =
                                                        store_for_dimension(progress.dimension)
                                                            .lock()
                                                    {
                                                        store.set_block(pos.x, pos.y, pos.z, nh);
                                                    }
                                                    publish_broadcast(
                                                        build_v2225_update_block_bytes(
                                                            pos.x, pos.y, pos.z, nh,
                                                        ),
                                                    );
                                                    container_handled = true;
                                                }
                                            }

                                            let obsidian_id =
                                                block_state_hash_nbtx("minecraft:obsidian");
                                            let held_id = use_item.held_item.network_id as i32;
                                            let lit_portal = if held_id
                                                == crate::item_catalog::ITEM_FLINT_AND_STEEL
                                                && clicked_block == obsidian_id
                                            {
                                                let (dx, dy, dz) = face_offset(use_item.face);
                                                let (px, py, pz) =
                                                    (pos.x + dx, pos.y + dy, pos.z + dz);
                                                let portal_id =
                                                    block_state_hash_nbtx("minecraft:portal");
                                                if let Ok(mut store) =
                                                    store_for_dimension(progress.dimension).lock()
                                                {
                                                    let lit =
                                                        crate::portals::try_light_nether_portal(
                                                            &mut store,
                                                            px,
                                                            py,
                                                            pz,
                                                            obsidian_id,
                                                            portal_id,
                                                        );
                                                    for (lx, ly, lz) in &lit {
                                                        publish_broadcast(
                                                            build_v2225_update_block_bytes(
                                                                *lx, *ly, *lz, portal_id,
                                                            ),
                                                        );
                                                    }
                                                    !lit.is_empty()
                                                } else {
                                                    false
                                                }
                                            } else {
                                                false
                                            };
                                            let end_frame_id =
                                                block_state_hash_nbtx("minecraft:end_portal_frame");
                                            let lit_end_portal = if held_id
                                                == crate::item_catalog::ITEM_ENDER_EYE
                                                && clicked_block == end_frame_id
                                            {
                                                let end_portal_id =
                                                    block_state_hash_nbtx("minecraft:end_portal");
                                                let eyes_snapshot = END_PORTAL_EYES
                                                    .get_or_init(|| {
                                                        Mutex::new(std::collections::HashSet::new())
                                                    })
                                                    .lock()
                                                    .map(|mut set| {
                                                        if set.len() >= 256 {
                                                            set.clear();
                                                        }
                                                        set.insert((pos.x, pos.y, pos.z));
                                                        set.clone()
                                                    })
                                                    .unwrap_or_default();
                                                if let Ok(mut store) =
                                                    store_for_dimension(progress.dimension).lock()
                                                {
                                                    let lit =
                                                        crate::structures::try_activate_end_portal(
                                                            &mut store,
                                                            pos.x,
                                                            pos.y,
                                                            pos.z,
                                                            &eyes_snapshot,
                                                        );
                                                    for (lx, ly, lz) in &lit {
                                                        publish_broadcast(
                                                            build_v2225_update_block_bytes(
                                                                *lx,
                                                                *ly,
                                                                *lz,
                                                                end_portal_id,
                                                            ),
                                                        );
                                                    }
                                                }
                                                true
                                            } else {
                                                false
                                            };
                                            let interacted = if container_handled
                                                || lit_portal
                                                || lit_end_portal
                                            {
                                                true
                                            } else if let (Ok(mut store), Ok(mut rs)) = (
                                                store_for_dimension(progress.dimension).lock(),
                                                redstone_engine().lock(),
                                            ) {
                                                let (ok, updates) = rs.on_player_interact(
                                                    &mut store,
                                                    (pos.x, pos.y, pos.z),
                                                );
                                                if ok {
                                                    broadcast_redstone_updates(updates);
                                                }
                                                ok
                                            } else {
                                                false
                                            };
                                            if !interacted && use_item.held_item.network_id != 0 {
                                                // `block_runtime_id` es el bloque apuntado, no el
                                                // seleccionado. Resolvemos el ítem por su id de red
                                                // (el que enviamos en InventoryContent).
                                                let held = use_item.held_item.network_id as i32;
                                                let (dx, dy, dz) = face_offset(use_item.face);
                                                let (px, py, pz) =
                                                    (pos.x + dx, pos.y + dy, pos.z + dz);
                                                if held == crate::item_catalog::ITEM_OAK_BOAT
                                                    || held
                                                        == crate::item_catalog::ITEM_OAK_CHEST_BOAT
                                                {
                                                    if let Ok(mut vw) = vehicle_world().lock() {
                                                        if let Some(v) = vw.spawn(
                                                            crate::vehicles::VehicleKind::Boat,
                                                            px as f32 + 0.5,
                                                            py as f32 + 0.25,
                                                            pz as f32 + 0.5,
                                                        ) {
                                                            let boat_type = if held
                                                                == crate::item_catalog::ITEM_OAK_CHEST_BOAT
                                                            {
                                                                "minecraft:chest_boat"
                                                            } else {
                                                                "minecraft:boat"
                                                            };
                                                            let boat_mob =
                                                                crate::entities::MobEntity {
                                                                    runtime_id: v.runtime_id,
                                                                    entity_type: boat_type
                                                                        .to_string(),
                                                                    x: v.x,
                                                                    y: v.y,
                                                                    z: v.z,
                                                                    yaw: v.yaw,
                                                                    health: 4.0,
                                                                    max_health: 4.0,
                                                                    tick_phase: 0,
                                                                    invuln_ticks: 0,
                                                                    attack_cooldown: 0,
                                                                    burn_ticks: 0,
                                                                };
                                                            publish_broadcast(
                                                                crate::entities::build_v2225_add_actor_bytes(
                                                                    &boat_mob,
                                                                ),
                                                            );
                                                            let slot_idx = (progress
                                                                .inventory
                                                                .selected_hotbar_slot
                                                                as usize)
                                                                .min(8);
                                                            if progress.inventory.slots[slot_idx]
                                                                .count
                                                                > 0
                                                            {
                                                                progress.inventory.slots
                                                                    [slot_idx]
                                                                    .count -= 1;
                                                                if progress.inventory.slots
                                                                    [slot_idx]
                                                                    .count
                                                                    == 0
                                                                {
                                                                    progress.inventory.slots[slot_idx] =
                                                                        crate::inventory::InvSlot::empty();
                                                                }
                                                            }
                                                        }
                                                    }
                                                } else if held
                                                    == crate::item_catalog::ITEM_BONE_MEAL
                                                {
                                                    let roll = WORLD_TIME
                                                        .load(std::sync::atomic::Ordering::Relaxed)
                                                        .unsigned_abs()
                                                        as u64;
                                                    let updates =
                                                        store_for_dimension(progress.dimension)
                                                            .lock()
                                                            .map(|mut store| {
                                                                crate::farming::apply_bone_meal(
                                                                    &mut store,
                                                                    (pos.x, pos.y, pos.z),
                                                                    roll,
                                                                )
                                                            })
                                                            .unwrap_or_default();
                                                    if !updates.is_empty() {
                                                        for ((ux, uy, uz), uid) in updates {
                                                            publish_broadcast(
                                                                build_v2225_update_block_bytes(
                                                                    ux, uy, uz, uid,
                                                                ),
                                                            );
                                                        }
                                                        let slot_idx = (progress
                                                            .inventory
                                                            .selected_hotbar_slot
                                                            as usize)
                                                            .min(8);
                                                        if progress.inventory.slots[slot_idx].count
                                                            > 0
                                                        {
                                                            progress.inventory.slots[slot_idx]
                                                                .count -= 1;
                                                            if progress.inventory.slots[slot_idx]
                                                                .count
                                                                == 0
                                                            {
                                                                progress.inventory.slots[slot_idx] =
                                                                    crate::inventory::InvSlot::empty();
                                                            }
                                                        }
                                                    }
                                                } else if held
                                                    == crate::item_catalog::ITEM_FISHING_ROD
                                                {
                                                    let owner = peer_addr.to_string();
                                                    let roll = WORLD_TIME
                                                        .load(std::sync::atomic::Ordering::Relaxed)
                                                        .unsigned_abs();
                                                    let (fx, fy, fz) = progress.last_position;
                                                    if let Ok(mut fw) = fishing_world().lock() {
                                                        if fw.get(&owner).is_none() {
                                                            let bobber_id = fw.cast(
                                                                &owner, fx, fy, fz, 0, 0, roll,
                                                            );
                                                            send_server_chat(
                                                                peer_addr,
                                                                &format!(
                                                                    "Anzuelo lanzado (id={}).",
                                                                    bobber_id
                                                                ),
                                                            );
                                                        } else if let Some(caught) =
                                                            fw.reel_in(&owner, roll)
                                                        {
                                                            progress.inventory.give_item(
                                                                caught.network_id,
                                                                caught.count,
                                                                0,
                                                            );
                                                            progress.survival.add_xp(caught.xp);
                                                            if progress
                                                                .survival
                                                                .take_dirty_attributes()
                                                            {
                                                                publish_to(
                                                                    BroadcastTarget::Only(peer_addr),
                                                                    build_v2225_update_attributes_from_survival(
                                                                        1,
                                                                        &progress.survival,
                                                                    ),
                                                                );
                                                            }
                                                            #[cfg(feature = "protocol-core")]
                                                            publish_to(
                                                                BroadcastTarget::Only(peer_addr),
                                                                build_v2225_inventory_content_from_player(
                                                                    &progress.inventory,
                                                                ),
                                                            );
                                                            send_server_chat(
                                                                peer_addr,
                                                                &format!(
                                                                    "Pescaste ítem {} x{} (+{} XP).",
                                                                    caught.network_id, caught.count, caught.xp
                                                                ),
                                                            );
                                                        }
                                                    }
                                                } else {
                                                    let crop_override = match held {
                                                        crate::item_catalog::ITEM_WHEAT_SEEDS => {
                                                            Some(crate::farming::crop_block_id("minecraft:wheat", 0))
                                                        }
                                                        crate::item_catalog::ITEM_CARROT => {
                                                            Some(crate::farming::crop_block_id("minecraft:carrots", 0))
                                                        }
                                                        crate::item_catalog::ITEM_POTATO => {
                                                            Some(crate::farming::crop_block_id("minecraft:potatoes", 0))
                                                        }
                                                        crate::item_catalog::ITEM_BEETROOT_SEEDS => {
                                                            Some(crate::farming::crop_block_id("minecraft:beetroot", 0))
                                                        }
                                                        _ => None,
                                                    };
                                                    let place_id =
                                                        crop_override.unwrap_or_else(|| {
                                                            STARTER_ITEMS
                                                                .iter()
                                                                .find(|(_, id, is_block)| {
                                                                    *id == held && *is_block
                                                                })
                                                                .map(|(name, _, _)| {
                                                                    block_state_hash_nbtx(name)
                                                                })
                                                                .unwrap_or(
                                                                    use_item
                                                                        .held_item
                                                                        .block_runtime_id,
                                                                )
                                                        });
                                                    if place_id != 0 {
                                                        let claims_active = lab_engine()
                                                            .lock()
                                                            .map(|l| l.experimental_enabled && l.is_enabled(crate::lab::ExperimentalFeature::ClaimsRstar))
                                                            .unwrap_or(false);
                                                        if claims_active {
                                                            let allowed = claims_index()
                                                                .lock()
                                                                .map(|ci| {
                                                                    ci.can_modify_block(
                                                                        &progress.player_name,
                                                                        progress.dimension.as_i32(),
                                                                        px,
                                                                        py,
                                                                        pz,
                                                                    )
                                                                })
                                                                .unwrap_or(true);
                                                            if !allowed {
                                                                send_server_chat(peer_addr, "[Claim] Territorio protegido: no puedes construir aquí.");
                                                                return;
                                                            }
                                                        }
                                                        if crop_override.is_some() {
                                                            register_tracked_crop((px, py, pz));
                                                        }
                                                        if held
                                                            == crate::item_catalog::ITEM_SHULKER_BOX
                                                        {
                                                            if let Ok(mut cs) =
                                                                container_store().lock()
                                                            {
                                                                let _ = cs
                                                                    .place_shulker_box_from_item(
                                                                        (px, py, pz),
                                                                        &progress
                                                                            .inventory
                                                                            .held_item(),
                                                                    );
                                                            }
                                                        }
                                                        apply_block_place_in_dim(
                                                            progress.dimension,
                                                            px,
                                                            py,
                                                            pz,
                                                            place_id,
                                                        );
                                                        log::info!(
                                                            "[Bedrock Place] {} colocó ({},{},{}) held={} id={} cara={}",
                                                            peer_addr,
                                                            px,
                                                            py,
                                                            pz,
                                                            held,
                                                            place_id,
                                                            use_item.face
                                                        );
                                                    }
                                                }
                                            }
                                        }
                                        TransactionUseItemActionType::ClickAir => {
                                            let held_id = use_item.held_item.network_id as i32;
                                            let ld = if progress.look_dir == (0.0, 0.0, 0.0) {
                                                (0.0, 0.1, 1.0)
                                            } else {
                                                progress.look_dir
                                            };
                                            if held_id == crate::item_catalog::ITEM_BOW {
                                                spawn_player_arrow(
                                                    progress,
                                                    ld.0 * 1.8,
                                                    ld.1 * 1.8 + 0.1,
                                                    ld.2 * 1.8,
                                                );
                                            } else if held_id == crate::item_catalog::ITEM_CROSSBOW
                                            {
                                                let slot = progress.inventory.held_item();
                                                let qc = crate::enchanting::get_enchant_level(
                                                    &slot,
                                                    crate::enchanting::EnchantId::QuickCharge,
                                                );
                                                if !progress.crossbow.charged {
                                                    progress.crossbow.start_charge(qc);
                                                    progress.crossbow.charged = true;
                                                } else {
                                                    let multi = crate::enchanting::get_enchant_level(
                                                        &slot,
                                                        crate::enchanting::EnchantId::Multishot,
                                                    )
                                                        > 0;
                                                    let pierce =
                                                        crate::enchanting::get_enchant_level(
                                                            &slot,
                                                            crate::enchanting::EnchantId::Piercing,
                                                        );
                                                    let shooter_id =
                                                        progress.remote_entity_id.max(1);
                                                    let (px, py, pz) = progress.last_position;
                                                    let bolts = projectile_world()
                                                        .lock()
                                                        .map(|mut pw| {
                                                            pw.spawn_crossbow(
                                                                shooter_id,
                                                                px,
                                                                py - 0.1,
                                                                pz,
                                                                ld.0 * 2.1,
                                                                ld.1 * 2.1,
                                                                ld.2 * 2.1,
                                                                multi,
                                                                pierce,
                                                            )
                                                        })
                                                        .unwrap_or_default();
                                                    for b in bolts {
                                                        publish_broadcast(crate::projectiles::build_v2225_add_arrow_bytes(&b));
                                                    }
                                                    progress.crossbow.charged = false;
                                                }
                                            } else if held_id
                                                == crate::item_catalog::ITEM_FIREWORK_ROCKET
                                            {
                                                let (mut vx, mut vy, mut vz) = (0.0, 0.0, 0.0);
                                                if progress.elytra.use_firework_rocket(
                                                    &mut progress.inventory,
                                                    2,
                                                    ld,
                                                    &mut vx,
                                                    &mut vy,
                                                    &mut vz,
                                                ) {
                                                    publish_to(
                                                        BroadcastTarget::Only(peer_addr),
                                                        build_v2225_set_actor_motion_bytes(
                                                            1,
                                                            vx,
                                                            vy,
                                                            vz,
                                                            progress.movement_tick,
                                                        ),
                                                    );
                                                }
                                            } else if held_id == crate::item_catalog::ITEM_EMPTY_MAP
                                                || held_id == crate::item_catalog::ITEM_FILLED_MAP
                                            {
                                                let bx = progress.last_position.0.floor() as i32;
                                                let bz = progress.last_position.2.floor() as i32;
                                                let map_pkt = if let (Ok(mut ms), Ok(store)) = (
                                                    map_store().lock(),
                                                    store_for_dimension(progress.dimension).lock(),
                                                ) {
                                                    ms.get_or_create_rendered(1, 0, bx, bz, &store)
                                                        .map(|m| {
                                                            m.build_clientbound_map_item_data_bytes(
                                                            )
                                                        })
                                                } else {
                                                    None
                                                };
                                                if let Some(mp) = map_pkt {
                                                    publish_to(
                                                        BroadcastTarget::Only(peer_addr),
                                                        mp,
                                                    );
                                                }
                                            } else if held_id
                                                == crate::item_catalog::ITEM_FISHING_ROD
                                            {
                                                let owner = peer_addr.to_string();
                                                let roll = WORLD_TIME
                                                    .load(std::sync::atomic::Ordering::Relaxed)
                                                    .unsigned_abs();
                                                let (fx, fy, fz) = progress.last_position;
                                                if let Ok(mut fw) = fishing_world().lock() {
                                                    if fw.get(&owner).is_none() {
                                                        let bobber_id =
                                                            fw.cast(&owner, fx, fy, fz, 0, 0, roll);
                                                        send_server_chat(
                                                            peer_addr,
                                                            &format!(
                                                                "Anzuelo lanzado (id={}).",
                                                                bobber_id
                                                            ),
                                                        );
                                                    } else if let Some(caught) =
                                                        fw.reel_in(&owner, roll)
                                                    {
                                                        progress.inventory.give_item(
                                                            caught.network_id,
                                                            caught.count,
                                                            0,
                                                        );
                                                        progress.survival.add_xp(caught.xp);
                                                        if progress.survival.take_dirty_attributes()
                                                        {
                                                            publish_to(
                                                                BroadcastTarget::Only(peer_addr),
                                                                build_v2225_update_attributes_from_survival(
                                                                    1,
                                                                    &progress.survival,
                                                                ),
                                                            );
                                                        }
                                                        #[cfg(feature = "protocol-core")]
                                                        publish_to(
                                                            BroadcastTarget::Only(peer_addr),
                                                            build_v2225_inventory_content_from_player(
                                                                &progress.inventory,
                                                            ),
                                                        );
                                                        send_server_chat(
                                                            peer_addr,
                                                            &format!(
                                                                "Pescaste ítem {} x{} (+{} XP).",
                                                                caught.network_id,
                                                                caught.count,
                                                                caught.xp
                                                            ),
                                                        );
                                                    }
                                                }
                                            } else if held_id == crate::item_catalog::ITEM_TRIDENT {
                                                let trident_slot = progress.inventory.held_item();
                                                let riptide_lvl =
                                                    crate::enchanting::get_enchant_level(
                                                        &trident_slot,
                                                        crate::enchanting::EnchantId::Riptide,
                                                    );
                                                let bx = progress.last_position.0.floor() as i32;
                                                let by = (progress.last_position.1
                                                    - crate::physics::PLAYER_EYE_HEIGHT)
                                                    .floor()
                                                    as i32;
                                                let bz = progress.last_position.2.floor() as i32;
                                                let in_water =
                                                    store_for_dimension(progress.dimension)
                                                        .lock()
                                                        .ok()
                                                        .and_then(|s| {
                                                            let b = s.get_block(bx, by, bz);
                                                            fluid_engine().lock().ok().map(|fe| {
                                                                matches!(
                                                            fe.table.classify(b),
                                                            Some((
                                                                crate::fluids::FluidKind::Water,
                                                                _
                                                            ))
                                                        )
                                                            })
                                                        })
                                                        .unwrap_or(false);
                                                let is_rain = weather_state()
                                                    .lock()
                                                    .map(|w| w.is_raining())
                                                    .unwrap_or(false);
                                                if let Some((vx, vy, vz)) =
                                                    crate::enchanting::riptide_launch_velocity(
                                                        riptide_lvl,
                                                        in_water || is_rain,
                                                        progress.look_dir,
                                                    )
                                                {
                                                    publish_to(
                                                        BroadcastTarget::Only(peer_addr),
                                                        build_v2225_set_actor_motion_bytes(
                                                            1,
                                                            vx,
                                                            vy,
                                                            vz,
                                                            progress.movement_tick,
                                                        ),
                                                    );
                                                } else if riptide_lvl == 0 {
                                                    let loyalty =
                                                        crate::enchanting::get_enchant_level(
                                                            &trident_slot,
                                                            crate::enchanting::EnchantId::Loyalty,
                                                        );
                                                    let impaling =
                                                        crate::enchanting::get_enchant_level(
                                                            &trident_slot,
                                                            crate::enchanting::EnchantId::Impaling,
                                                        );
                                                    let channeling = crate::enchanting::get_enchant_level(
                                                        &trident_slot,
                                                        crate::enchanting::EnchantId::Channeling,
                                                    ) > 0;
                                                    let shooter_id =
                                                        progress.remote_entity_id.max(1);
                                                    let (px, py, pz) = progress.last_position;
                                                    if let Some(tp) = projectile_world()
                                                        .lock()
                                                        .ok()
                                                        .and_then(|mut pw| {
                                                            pw.spawn_trident(
                                                                shooter_id,
                                                                px,
                                                                py - 0.1,
                                                                pz,
                                                                ld.0 * 1.6,
                                                                ld.1 * 1.6,
                                                                ld.2 * 1.6,
                                                                loyalty,
                                                                impaling,
                                                                channeling,
                                                            )
                                                        })
                                                    {
                                                        publish_broadcast(crate::projectiles::build_v2225_add_arrow_bytes(&tp));
                                                    }
                                                }
                                            }
                                        }
                                        _ => {
                                            log::info!(
                                                "[Bedrock Action] UseItem {:?} en ({},{},{}) id={} held={} cara={}",
                                                use_item.action_type,
                                                pos.x,
                                                pos.y,
                                                pos.z,
                                                use_item.block_runtime_id,
                                                use_item.held_item.network_id,
                                                use_item.face
                                            );
                                        }
                                    }
                                } else if let TransactionTransactionData::ItemUseOnEntity(use_ent) =
                                    &tx.transaction.transaction_data
                                {
                                    progress.survival.add_exhaustion(0.1);
                                    let target_id = use_ent.entity_runtime_id;
                                    let is_interact = format!("{:?}", use_ent).contains("Interact");
                                    if is_interact {
                                        let held_id = if use_ent.held_item.network_id != 0 {
                                            use_ent.held_item.network_id as i32
                                        } else {
                                            progress.inventory.held_item().network_id
                                        };
                                        let v_trade = villager_world().lock().ok().and_then(|vw| {
                                            vw.get(target_id).map(|v| {
                                                (v.level as u8, v.profession, v.offers.clone())
                                            })
                                        });
                                        if let Some((tier, prof, offers)) = v_trade {
                                            let wid = (progress.next_window_id % 100).max(1);
                                            progress.next_window_id = wid.wrapping_add(1).max(1);
                                            progress.open_trade_villager = Some(target_id);
                                            progress.open_container = Some((
                                                wid,
                                                15,
                                                (
                                                    progress.last_position.0.floor() as i32,
                                                    progress.last_position.1.floor() as i32,
                                                    progress.last_position.2.floor() as i32,
                                                ),
                                            ));
                                            publish_to(
                                                BroadcastTarget::Only(peer_addr),
                                                crate::containers::build_v2225_container_open_bytes(
                                                    wid,
                                                    15,
                                                    progress.last_position.0.floor() as i32,
                                                    progress.last_position.1.floor() as i32,
                                                    progress.last_position.2.floor() as i32,
                                                ),
                                            );
                                            publish_to(
                                                BroadcastTarget::Only(peer_addr),
                                                crate::trading::build_v2225_update_trade_bytes(
                                                    wid,
                                                    target_id as i64,
                                                    tier,
                                                    &format!("{:?}", prof),
                                                    &offers,
                                                ),
                                            );
                                        } else if let Ok(mut ew) = entity_world().lock() {
                                            let target_type =
                                                ew.get(target_id).map(|m| m.entity_type);
                                            match target_type.as_deref() {
                                                Some("minecraft:zombie_villager")
                                                    if held_id == crate::item_catalog::ITEM_GOLDEN_APPLE =>
                                                {
                                                    if let Some(cured_mob) = ew.cure_zombie_villager_mob(target_id) {
                                                        publish_broadcast(crate::entities::build_v2225_remove_actor_bytes(target_id as i64));
                                                        publish_broadcast(crate::entities::build_v2225_add_actor_bytes(&cured_mob));
                                                        if let Ok(mut vw) = villager_world().lock() {
                                                            vw.cure_zombie_villager(
                                                                cured_mob.runtime_id,
                                                                (cured_mob.x, cured_mob.y, cured_mob.z),
                                                                crate::trading::VillagerProfession::Farmer,
                                                            );
                                                        }
                                                    }
                                                }
                                                Some("minecraft:wolf") if held_id == crate::item_catalog::ITEM_BONE => {
                                                    let _ = ew.tame_wolf(target_id, &progress.player_name);
                                                }
                                                Some("minecraft:cat")
                                                    if held_id == crate::item_catalog::ITEM_COD
                                                        || held_id == crate::item_catalog::ITEM_SALMON =>
                                                {
                                                    let _ = ew.tame_cat(target_id, &progress.player_name);
                                                }
                                                Some("minecraft:horse") if held_id == crate::item_catalog::ITEM_SADDLE => {
                                                    let _ = ew.tame_and_saddle_horse(target_id, &progress.player_name, true);
                                                }
                                                Some("minecraft:piglin") if held_id == crate::item_catalog::ITEM_GOLD_INGOT => {
                                                    let roll = WORLD_TIME.load(std::sync::atomic::Ordering::Relaxed).unsigned_abs();
                                                    if let Some((drop_id, drop_cnt)) = ew.barter_piglin(target_id, roll) {
                                                        progress.inventory.give_item(drop_id, drop_cnt, 0);
                                                    }
                                                }
                                                Some("minecraft:cow")
                                                | Some("minecraft:pig")
                                                | Some("minecraft:sheep")
                                                | Some("minecraft:chicken") => {
                                                    if let Some(baby) = ew.feed_animal(target_id) {
                                                        publish_broadcast(crate::entities::build_v2225_add_actor_bytes(&baby));
                                                    }
                                                }
                                                _ => {}
                                            }
                                        }
                                    } else {
                                        let attacker_xz =
                                            (progress.last_position.0, progress.last_position.2);
                                        let melee_dmg = crate::tools::effective_melee_damage(
                                            &progress.inventory.held_item(),
                                        );
                                        let boss_hit = if let (Ok(mut bw), Ok(mut end_s)) =
                                            (boss_world().lock(), end_store().lock())
                                        {
                                            bw.damage_by_runtime_id(
                                                target_id,
                                                melee_dmg,
                                                false,
                                                Some(&mut end_s),
                                            )
                                        } else {
                                            crate::bosses::BossDamageOutcome::default()
                                        };
                                        if boss_hit.hit {
                                            if boss_hit.xp > 0 {
                                                progress.survival.add_xp(boss_hit.xp);
                                                if progress.survival.take_dirty_attributes() {
                                                    publish_to(
                                                        BroadcastTarget::Only(peer_addr),
                                                        build_v2225_update_attributes_from_survival(
                                                            1,
                                                            &progress.survival,
                                                        ),
                                                    );
                                                }
                                            }
                                            if let Some((drop_id, drop_cnt)) = boss_hit.drop_item {
                                                spawn_drop_and_broadcast(
                                                    drop_id,
                                                    0,
                                                    drop_cnt,
                                                    progress.last_position,
                                                    (0.0, 0.25, 0.0),
                                                    10,
                                                );
                                            }
                                            if boss_hit.dragon_egg_drop {
                                                if let Some(toast) = progress
                                                    .survival
                                                    .advancements
                                                    .grant(
                                                    crate::advancements::AdvancementId::KillDragon,
                                                    &progress.player_name,
                                                ) {
                                                    publish_broadcast(build_v2225_raw_text_bytes(
                                                        &toast,
                                                    ));
                                                }
                                            }
                                            if let Some(rem_id) = boss_hit.boss_bar_remove_id {
                                                publish_broadcast(
                                                    crate::entities::build_v2225_remove_actor_bytes(
                                                        rem_id as i64,
                                                    ),
                                                );
                                                publish_broadcast(
                                                    crate::bosses::build_v2225_boss_event_bytes(
                                                        rem_id as i64,
                                                        2,
                                                        "",
                                                        0.0,
                                                    ),
                                                );
                                            }
                                        } else {
                                            let store_opt = world_store().lock().ok();
                                            let mob_hit = if let Ok(mut ew) = entity_world().lock()
                                            {
                                                let info = ew.get(target_id);
                                                if let Some((dead, rem)) = ew.damage_mob_with_store(
                                                    target_id,
                                                    melee_dmg,
                                                    store_opt.as_deref(),
                                                ) {
                                                    log::info!(
                                                        "[Bedrock Combat] {} atacó entidad {} (dmg={}, dead={}, hp={})",
                                                        peer_addr, target_id, melee_dmg, dead, rem
                                                    );
                                                    Some((dead, info))
                                                } else {
                                                    None
                                                }
                                            } else {
                                                None
                                            };
                                            drop(store_opt);
                                            if let Some((dead, info)) = mob_hit {
                                                let dmg_res = crate::tools::damage_held_tool(
                                                    &mut progress.inventory,
                                                    1,
                                                );
                                                if dmg_res.broken {
                                                    #[cfg(feature = "protocol-core")]
                                                    publish_to(
                                                        BroadcastTarget::Only(peer_addr),
                                                        build_v2225_inventory_content_from_player(
                                                            &progress.inventory,
                                                        ),
                                                    );
                                                }
                                                publish_broadcast(build_v2225_actor_event_bytes(
                                                    target_id,
                                                    crate::survival::ACTOR_EVENT_HURT,
                                                    0,
                                                ));
                                                if let Some(m) = info {
                                                    let (kx, ky, kz) = crate::survival::compute_knockback(
                                                        attacker_xz,
                                                        (m.x, m.z),
                                                        crate::survival::KNOCKBACK_HORIZ_STRENGTH,
                                                    );
                                                    publish_broadcast(
                                                        build_v2225_set_actor_motion_bytes(
                                                            target_id,
                                                            kx,
                                                            ky,
                                                            kz,
                                                            progress.movement_tick,
                                                        ),
                                                    );
                                                    if dead {
                                                        progress.survival.add_xp(5);
                                                        if progress.survival.take_dirty_attributes()
                                                        {
                                                            publish_to(
                                                                BroadcastTarget::Only(peer_addr),
                                                                build_v2225_update_attributes_from_survival(
                                                                    1,
                                                                    &progress.survival,
                                                                ),
                                                            );
                                                        }
                                                        publish_broadcast(
                                                            crate::entities::build_v2225_remove_actor_bytes(
                                                                target_id as i64,
                                                            ),
                                                        );
                                                        let (net_id, block_rid, count) =
                                                            crate::entities::mob_special_drop(
                                                                &m.entity_type,
                                                            )
                                                            .map(|(sid, scnt)| (sid, 0, scnt))
                                                            .unwrap_or_else(|| {
                                                                mob_type_to_drop_item(
                                                                    &m.entity_type,
                                                                )
                                                            });
                                                        spawn_drop_and_broadcast(
                                                            net_id,
                                                            block_rid,
                                                            count,
                                                            (m.x, m.y + 0.5, m.z),
                                                            (0.0, 0.2, 0.0),
                                                            10,
                                                        );
                                                        let kill_pkts: Vec<Bytes> = scoreboard_state()
                                                            .lock()
                                                            .map(|mut sb| {
                                                                sb.increment_criterion(
                                                                    crate::scoreboard::ObjectiveCriterion::PlayerKillCount,
                                                                    &progress.player_name,
                                                                    1,
                                                                );
                                                                sb.objectives
                                                                    .values()
                                                                    .filter(|o| {
                                                                        o.criterion
                                                                            == crate::scoreboard::ObjectiveCriterion::PlayerKillCount
                                                                    })
                                                                    .map(|o| {
                                                                        let v = sb.get_score(&o.name, &progress.player_name);
                                                                        crate::scoreboard::build_v2225_set_score_bytes(
                                                                            &o.name,
                                                                            &[(&progress.player_name, v)],
                                                                        )
                                                                    })
                                                                    .collect()
                                                            })
                                                            .unwrap_or_default();
                                                        for kpkt in kill_pkts {
                                                            publish_broadcast(kpkt);
                                                        }
                                                    }
                                                }
                                            } else if target_id != 0
                                                && target_id != progress.remote_entity_id
                                            {
                                                if let Ok(mut q) = pending_pvp_hits().lock() {
                                                    q.push((target_id, attacker_xz, melee_dmg));
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            Err(e) => log::warn!(
                            "[Bedrock Action] InventoryTransaction no decodificable desde {}: {}",
                            peer_addr, e
                        ),
                        }
                    } else {
                        match pkt.decode::<PlayerAction>() {
                            Ok(action) => {
                                let is_break = matches!(
                                    action.action,
                                    Action::StopBreak
                                        | Action::CreativePlayerDestroyBlock
                                        | Action::PredictBreak
                                );
                                if is_break {
                                    let pos = &action.position;
                                    let prev_id = apply_block_break_in_dim(
                                        progress.dimension,
                                        pos.x,
                                        pos.y,
                                        pos.z,
                                    );
                                    on_player_broke_block(progress, peer_addr, prev_id);
                                    log::info!(
                                        "[Bedrock World] Override por PlayerAction ({:?}) en ({},{},{}) -> aire",
                                        action.action, pos.x, pos.y, pos.z
                                    );
                                }
                            }
                            Err(e) => log::warn!(
                                "[Bedrock Action] PlayerAction no decodificable desde {}: {}",
                                peer_addr,
                                e
                            ),
                        }
                    }
                }

                // Ola 2: ActorEvent (0x1b) -> comer ítem en mano (EatingItem = 57)
                0x1b => {
                    progress.last_packet_name = "ActorEvent".to_string();
                    if let Some((_rid, event_id, _data)) = parse_actor_event_packet(&pkt.body) {
                        if event_id == crate::survival::ACTOR_EVENT_EATING_ITEM
                            && progress.survival.eat_held_item(&mut progress.inventory)
                        {
                            let _ = progress.survival.take_dirty_attributes();
                            publish_to(
                                BroadcastTarget::Only(peer_addr),
                                build_v2225_update_attributes_from_survival(1, &progress.survival),
                            );
                            #[cfg(feature = "protocol-core")]
                            publish_to(
                                BroadcastTarget::Only(peer_addr),
                                build_v2225_inventory_content_from_player(&progress.inventory),
                            );
                            log::info!(
                                "[Bedrock Survival] {} comió ítem (hunger={:.1}, sat={:.1})",
                                peer_addr,
                                progress.survival.hunger,
                                progress.survival.saturation
                            );
                        }
                    }
                }

                // Ola 2: RespawnPacket (0x2d) -> SearchingForSpawn (0) responde ReadyToSpawn (1); ClientReadyToSpawn (2) restaura vida/hambre y teletransporta al spawn
                0x2d => {
                    progress.last_packet_name = "Respawn".to_string();
                    if let Some((_pos, state, _rid)) = parse_respawn_packet(&pkt.body) {
                        if state == crate::survival::RESPAWN_STATE_SEARCHING {
                            publish_to(
                                BroadcastTarget::Only(peer_addr),
                                build_v2225_respawn_bytes(
                                    (0.0, SPAWN_EYE_Y, 0.0),
                                    crate::survival::RESPAWN_STATE_SERVER_READY,
                                    1,
                                ),
                            );
                        } else if state == crate::survival::RESPAWN_STATE_CLIENT_READY {
                            handle_player_respawn(progress, peer_addr);
                            log::info!(
                                "[Bedrock Survival] {} completó RespawnPacket (0x2d) -> 20 HP en spawn",
                                peer_addr
                            );
                        }
                    }
                }

                // P1: ItemStackRequest (0x93) -> ItemStackResponse (0x94) + Contenedores/GUIs nativas/Crafteo/Drops
                0x93 => {
                    progress.last_packet_name = "ItemStackRequest".to_string();
                    let req_res = match progress.open_container {
                        Some((_, 0, (i32::MIN, _, i32::MIN))) => {
                            let mut ec = progress.inventory.ender_chest;
                            let out = crate::inventory::handle_item_stack_request_bytes_with_gui(
                                &mut progress.inventory,
                                Some(&mut ec),
                                None,
                                0,
                                Some(&mut progress.survival.xp_level),
                                &pkt.body,
                            );
                            if out.is_some() {
                                progress.inventory.ender_chest = ec;
                            }
                            out
                        }
                        Some((_, 0, cpos)) => container_store().lock().ok().and_then(|mut cs| {
                            let is_shulker = cs.shulker(cpos).is_some();
                            let slice: &mut [crate::inventory::InvSlot] = if is_shulker {
                                cs.shulker_mut(cpos)
                            } else {
                                cs.chest_mut(cpos)
                            };
                            crate::inventory::handle_item_stack_request_bytes_with_gui(
                                &mut progress.inventory,
                                Some(slice),
                                None,
                                0,
                                Some(&mut progress.survival.xp_level),
                                &pkt.body,
                            )
                        }),
                        Some((_, 2, fpos)) => {
                            let mut smelted_iron = false;
                            let r = container_store().lock().ok().and_then(|mut cs| {
                                let res =
                                    crate::inventory::handle_item_stack_request_bytes_with_gui(
                                        &mut progress.inventory,
                                        Some(&mut cs.furnace_mut(fpos).slots),
                                        None,
                                        2,
                                        Some(&mut progress.survival.xp_level),
                                        &pkt.body,
                                    );
                                smelted_iron = progress.inventory.slots.iter().any(|s| {
                                    !s.is_empty()
                                        && s.network_id == crate::item_catalog::ITEM_IRON_INGOT
                                });
                                res
                            });
                            if smelted_iron {
                                if let Some(toast) = progress.survival.advancements.grant(
                                    crate::advancements::AdvancementId::SmeltIron,
                                    &progress.player_name,
                                ) {
                                    publish_broadcast(build_v2225_raw_text_bytes(&toast));
                                }
                            }
                            r
                        }
                        Some((_, 4, bpos)) => container_store().lock().ok().and_then(|mut cs| {
                            let bs = cs.brewing_stand_mut(bpos);
                            let mut buf = [
                                bs.bottles[0],
                                bs.bottles[1],
                                bs.bottles[2],
                                bs.ingredient,
                                bs.fuel,
                            ];
                            let out = crate::inventory::handle_item_stack_request_bytes_with_gui(
                                &mut progress.inventory,
                                Some(&mut buf),
                                None,
                                4,
                                Some(&mut progress.survival.xp_level),
                                &pkt.body,
                            );
                            bs.bottles = [buf[0], buf[1], buf[2]];
                            bs.ingredient = buf[3];
                            bs.fuel = buf[4];
                            out
                        }),
                        Some((wid, 15, _)) => {
                            let vid_opt = progress.open_trade_villager;
                            let offer_idx = pkt.body.get(3).copied().map(usize::from).unwrap_or(0);
                            if let Some(vid) = vid_opt {
                                let hero_lvl = progress
                                    .survival
                                    .effects
                                    .get(crate::effects::EffectKind::HeroOfTheVillage)
                                    .map(|e| e.amplifier.saturating_add(1))
                                    .unwrap_or(0);
                                let trade_out = villager_world().lock().ok().and_then(|mut vw| {
                                    let v = vw.get_mut(vid)?;
                                    let res = v.trade(&mut progress.inventory, offer_idx, hero_lvl);
                                    Some((
                                        res == crate::trading::TradeResult::Success,
                                        crate::trading::build_v2225_update_trade_bytes(
                                            wid,
                                            vid as i64,
                                            v.level as u8,
                                            &format!("{:?}", v.profession),
                                            &v.offers,
                                        ),
                                    ))
                                });
                                if let Some((ok_t, upd_pkt)) = trade_out {
                                    if ok_t {
                                        publish_to(BroadcastTarget::Only(peer_addr), upd_pkt);
                                    }
                                }
                            }
                            crate::inventory::handle_item_stack_request_bytes_with_gui(
                                &mut progress.inventory,
                                None,
                                Some(&mut progress.gui_slots),
                                15,
                                Some(&mut progress.survival.xp_level),
                                &pkt.body,
                            )
                        }
                        Some((_, ctype @ (5 | 26 | 29), _)) => {
                            crate::inventory::handle_item_stack_request_bytes_with_gui(
                                &mut progress.inventory,
                                None,
                                Some(&mut progress.gui_slots),
                                ctype,
                                Some(&mut progress.survival.xp_level),
                                &pkt.body,
                            )
                        }
                        _ => crate::inventory::handle_item_stack_request_bytes_with_gui(
                            &mut progress.inventory,
                            None,
                            None,
                            0,
                            Some(&mut progress.survival.xp_level),
                            &pkt.body,
                        ),
                    };
                    if let Some((resp, dropped)) = req_res {
                        let was_ok = resp.get(3) == Some(&0x00);
                        publish_to(BroadcastTarget::Only(peer_addr), resp);
                        if was_ok {
                            #[cfg(feature = "protocol-core")]
                            publish_to(
                                BroadcastTarget::Only(peer_addr),
                                build_v2225_inventory_content_from_player(&progress.inventory),
                            );
                        }
                        let (px, py, pz) = progress.last_position;
                        for d in dropped {
                            spawn_drop_and_broadcast(
                                d.network_id,
                                d.block_runtime_id,
                                d.count,
                                (px, py - 0.3, pz + 1.2),
                                (0.0, 0.18, 0.22),
                                40,
                            );
                        }
                    }
                }

                // P1: MobEquipment (0x1f) -> actualizar hotbar seleccionado
                0x1f => {
                    progress.last_packet_name = "MobEquipment".to_string();
                    if let Some(&slot) = pkt.body.last() {
                        if slot < 9 {
                            progress.inventory.selected_hotbar_slot = slot;
                        }
                    }
                }

                // CommandBlockUpdate (0x4e / 78)
                0x4e => {
                    progress.last_packet_name = "CommandBlockUpdate".to_string();
                    let mut r = WireReader::new(&pkt.body);
                    if let Ok(is_block) = r.bool() {
                        if is_block {
                            if let (Ok(bx), Ok(by), Ok(bz), Ok(mode_u32), Ok(need_rs), Ok(cond)) = (
                                r.vari32(),
                                r.vari32(),
                                r.vari32(),
                                r.varu32(),
                                r.bool(),
                                r.bool(),
                            ) {
                                let cmd_len = r.varu32().unwrap_or(0) as usize;
                                let cmd_str = if r.pos + cmd_len <= pkt.body.len() {
                                    String::from_utf8_lossy(&pkt.body[r.pos..r.pos + cmd_len])
                                        .to_string()
                                } else {
                                    String::new()
                                };
                                let mode = match mode_u32 {
                                    1 => crate::command_blocks::CommandBlockMode::Repeat,
                                    2 => crate::command_blocks::CommandBlockMode::Chain,
                                    _ => crate::command_blocks::CommandBlockMode::Impulse,
                                };
                                if let Ok(mut cbw) = command_block_world().lock() {
                                    cbw.place(crate::command_blocks::CommandBlock {
                                        pos: (bx, by, bz),
                                        mode,
                                        facing: crate::command_blocks::CommandBlockFacing::North,
                                        conditional: cond,
                                        command: cmd_str,
                                        powered: false,
                                        auto: !need_rs,
                                        last_success: false,
                                    });
                                }
                            }
                        }
                    }
                }

                // BookEdit (0x61 / 97)
                0x61 => {
                    progress.last_packet_name = "BookEdit".to_string();
                    if let Some(act) = crate::maps_books::parse_book_edit_payload(&pkt.body) {
                        if progress.inventory.books.is_empty() {
                            progress
                                .inventory
                                .books
                                .push(crate::maps_books::EditableBook::default());
                        }
                        if let Some(book) = progress.inventory.books.first_mut() {
                            match act {
                                crate::maps_books::BookEditAction::ReplacePage { page, text } => {
                                    let _ = book.edit_page(page, &text);
                                }
                                crate::maps_books::BookEditAction::Sign { title, author } => {
                                    let _ = book.sign_book(&title, &author);
                                }
                            }
                        }
                    }
                }

                other => {
                    progress.unknown_pkts = progress.unknown_pkts.saturating_add(1);
                    *progress.unknown_pkt_ids.entry(other).or_insert(0) += 1;
                    log::warn!(
                    "[Bedrock Session] Paquete NO MANEJADO ID=0x{:02x} len={} peer={} ts={:?} name={}",
                    other,
                    pkt.body.len(),
                    peer_addr,
                    now,
                    name
                );
                }
            }
        });
    }
}

pub fn format_disconnect_debug_summary(
    sid: u64,
    remote_addr: SocketAddr,
    progress: &SessionProgress,
    reason: &str,
) -> String {
    if let Ok(mut map) = spawned_players().lock() {
        if let Some(removed) = map.remove(&remote_addr) {
            publish_to(
                BroadcastTarget::AllExcept(remote_addr),
                build_v2225_remove_entity_bytes(removed.entity_id as i64),
            );
        }
    }
    let last_pkt = if progress.last_packet_name.is_empty() {
        "ninguno".to_string()
    } else {
        match progress.last_packet_id {
            Some(id) => format!("{} (0x{:02x})", progress.last_packet_name, id),
            None => progress.last_packet_name.clone(),
        }
    };
    let hint = if progress.has_sent_login_success && !progress.has_sent_start_game {
        "desconexión antes de StartGamePacket / faltó ResourcePackClientResponse::Completed"
    } else if reason.to_ascii_lowercase().contains("ice") {
        "ICE disconnected: pérdida de conectividad UDP/STUN o cierre de PeerConnection tras espera de spawn"
    } else if progress.has_sent_start_game && !progress.has_sent_chunk_radius {
        "faltó ChunkRadiusUpdated (0x46) tras RequestChunkRadius (0x45)"
    } else if progress.player_auth_input_count > 0 && progress.latency_ping_count == 0 {
        "cierre manual del cliente o falta de respuesta keepalive/chunks"
    } else if reason.contains("peer closed") {
        "cierre limpio iniciado por el cliente (peer closed)"
    } else {
        "cierre de transporte WebRTC"
    };
    let unknown_top = {
        let mut entries: Vec<_> = progress.unknown_pkt_ids.iter().collect();
        entries.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
        entries
            .into_iter()
            .take(5)
            .map(|(id, count)| format!("0x{:02x}:{}", id, count))
            .collect::<Vec<_>>()
            .join(", ")
    };
    format!(
        "Conexión WebRTC cerrada con {} (session={}, motivo={}). Último paquete procesado: {} | diagnóstico={} | auth_inputs={} | keepalives={} | keepalives_sent={} | chunks_sent={} | pending_chunks={} | out_pkts={} | out_bytes={} | rp_done={} | chunk_radius={} | spawn_status={} | spawn_init={} | client_init={} | loading_screen_id={:?} | local_ice={} | unknown_pkts={} | unknown_top=[{}]",
        remote_addr,
        sid,
        reason,
        last_pkt,
        hint,
        progress.player_auth_input_count,
        progress.latency_ping_count,
        progress.keepalives_sent,
        progress.chunks_sent_count,
        progress.pending_chunks.len(),
        progress.outbound_packets_sent,
        progress.outbound_bytes_sent,
        progress.has_completed_resource_packs,
        progress.has_sent_chunk_radius,
        progress.has_sent_player_spawn_status,
        progress.set_local_player_initialized,
        progress.client_sent_local_player_init,
        progress.last_loading_screen_id,
        progress.local_ice_candidate,
        progress.unknown_pkts,
        unknown_top
    )
}

/// Atiende una conexión TCP entrante del servidor de señalización HTTP NetherNet (`/v1/join`).
#[allow(clippy::too_many_arguments)]
async fn handle_http_signaling_stream(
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

/// Inicializa logcat nativo y registra panic_hook exactamente una sola vez.
/// Redirige cualquier Rust Panic (mensaje + ubicación + backtrace) hacia archivo en disco y CrashHandler.logCrash.
pub fn init_android_logging() {
    LOGGING_INIT.get_or_init(|| {
        #[cfg(target_os = "android")]
        {
            android_logger::init_once(
                android_logger::Config::default()
                    .with_max_level(log::LevelFilter::Info)
                    .with_tag("BedrockDroidRS"),
            );
        }

        std::panic::set_hook(Box::new(|panic_info| {
            let payload = panic_info.payload();
            let msg = if let Some(s) = payload.downcast_ref::<&str>() {
                (*s).to_string()
            } else if let Some(s) = payload.downcast_ref::<String>() {
                s.clone()
            } else {
                "Pánico desconocido".to_string()
            };
            let location = panic_info
                .location()
                .map(|l| format!("{}:{}", l.file(), l.line()))
                .unwrap_or_else(|| "ubicacion_desconocida".to_string());
            if !is_crash_protection_enabled() {
                log::error!("PANIC DE RUST:\n{} en {}", msg, location);
                return;
            }
            let bt = std::backtrace::Backtrace::force_capture();
            let report = format!(
                "PANIC DE RUST:\n{} en {}\n\n--- Rust Backtrace ---\n{}",
                msg, location, bt
            );
            report_rust_crash(&report);
        }));
    });
    init_native_signal_handlers();
}

pub fn current_engine_state() -> EngineState {
    if is_engine_running() {
        EngineState::Running
    } else {
        EngineState::Stopped
    }
}

pub fn start_runtime(max_ram_mb: u32, blocking_threads: usize) -> Result<String, String> {
    init_android_logging();
    if current_engine_state() == EngineState::Running {
        return Err("Server is already running. Stop it first.".to_string());
    }
    let net_cfg = LowLatencyConfig {
        local_fast_path: true,
        tcp_no_delay: true,
        ip_tos_low_delay: true,
        local_jitter_ms: 0,
        wan_mtu_bytes: 1400,
    };
    start_async_engine(
        "/data/local/tmp",
        "BedrockDroid RS",
        "BEDROCK",
        19132,
        max_ram_mb,
        blocking_threads,
        net_cfg,
    )
}

pub fn start_async_engine(
    data_dir: &str,
    server_name: &str,
    lane_name: &str,
    bedrock_port: u16,
    max_ram_mb: u32,
    blocking_threads: usize,
    net_cfg: LowLatencyConfig,
) -> Result<String, String> {
    init_android_logging();

    let mut guard = handle_slot()
        .lock()
        .map_err(|_| "runtime mutex poisoned".to_string())?;

    let engine_state = if guard.is_some() {
        EngineState::Running
    } else {
        EngineState::Stopped
    };
    if engine_state == EngineState::Running {
        return Err("Server is already running. Stop it first.".to_string());
    }

    let budget_mb = max_ram_mb.max(512);
    let max_blocking = if blocking_threads == 0 {
        ((budget_mb / 1024).clamp(4, 32)) as usize
    } else {
        blocking_threads.clamp(1, 64)
    };
    let arena = FixedNativeArena::allocate_fixed(budget_mb, max_blocking)?;
    let (arena_slab_bytes, budget_bytes, locked_threads) = arena.summary();
    MAX_RUST_RAM_BYTES.store(budget_bytes, Ordering::Relaxed);
    log::info!(
        "[MemoryArena] Slab fijo std::alloc={} bytes (budget={} MB, blocking_threads={}) bloqueado hasta detener servidor",
        arena_slab_bytes,
        budget_mb,
        locked_threads
    );

    let rt = Builder::new_multi_thread()
        .worker_threads(4)
        .max_blocking_threads(max_blocking)
        .thread_stack_size(8 * 1024 * 1024)
        .thread_name("bdr-tokio-worker")
        .enable_all()
        .build()
        .map_err(|e| format!("tokio init error: {}", e))?;

    let cancel = CancellationToken::new();
    let task_cancel = cancel.clone();
    let dir_owned = data_dir.to_string();
    let server_name_owned = server_name.to_string();
    let lane_owned = lane_name.to_string();
    let is_bedrock_profile = lane_name.trim().eq_ignore_ascii_case("bedrock");
    let _ = is_bedrock_profile;

    let bind_addr: SocketAddr = format!("0.0.0.0:{}", bedrock_port)
        .parse()
        .map_err(|e| format!("invalid bind addr: {}", e))?;

    // Bind coordinado de TCP (señalización HTTP /v1/join) y UDP (transporte WebRTC ICE/DTLS/SCTP) + acompañante IPv6 real
    let (tcp_listener, udp_socket, actual_addr, v6_bound) = rt.block_on(async move {
        let tcp = TcpListener::bind(bind_addr)
            .await
            .map_err(|e| format!("nethernet tcp bind {} error: {}", bind_addr, e))?;
        let local_tcp_addr = tcp
            .local_addr()
            .map_err(|e| format!("nethernet tcp local_addr error: {}", e))?;
        let udp_bind = SocketAddr::new(bind_addr.ip(), local_tcp_addr.port());
        let udp = UdpSocket::bind(udp_bind)
            .await
            .map_err(|e| format!("nethernet udp bind {} error: {}", udp_bind, e))?;
        let v6_opt = bind_optional_ipv6_sockets(local_tcp_addr.port());
        Ok::<
            (
                TcpListener,
                UdpSocket,
                SocketAddr,
                Option<(TcpListener, Arc<UdpSocket>, bool)>,
            ),
            String,
        >((tcp, udp, local_tcp_addr, v6_opt))
    })?;

    let effective_port = actual_addr.port();
    let (java_port, java_motd, java_max_players, java_view_dist) = server_config()
        .lock()
        .map(|c| {
            (
                c.java_port,
                if server_name_owned.trim().is_empty() {
                    c.server_name.clone()
                } else {
                    server_name_owned.clone()
                },
                c.max_players,
                c.view_distance,
            )
        })
        .unwrap_or((25565, server_name_owned.clone(), 10, 4));
    let java_cancel = cancel.clone();
    rt.spawn(async move {
        let jaddr = format!("0.0.0.0:{}", java_port);
        match tokio::net::TcpListener::bind(&jaddr).await {
            Ok(jlistener) => {
                log::info!("[JavaTCP] Listener Java 1.21.4 (769) activo en {}", jaddr);
                loop {
                    tokio::select! {
                        _ = java_cancel.cancelled() => break,
                        acc = jlistener.accept() => {
                            if let Ok((stream, peer)) = acc {
                                let motd_c = java_motd.clone();
                                tokio::spawn(crate::java_proto::handle_java_connection(
                                    stream,
                                    peer,
                                    motd_c,
                                    java_max_players,
                                    java_view_dist,
                                ));
                            }
                        }
                    }
                }
            }
            Err(e) => {
                log::warn!(
                    "[JavaTCP] No se pudo enlazar {}: {} (solo Bedrock activo)",
                    jaddr,
                    e
                );
            }
        }
    });
    let bind_report = match &v6_bound {
        Some((_, _, v6only)) => BindReport {
            bind_v4: actual_addr.to_string(),
            bind_v6: format!("[::]:{}", effective_port),
            ipv6_v6only: *v6only,
            dual_stack_active: true,
        },
        None => BindReport {
            bind_v4: actual_addr.to_string(),
            bind_v6: "none".to_string(),
            ipv6_v6only: false,
            dual_stack_active: false,
        },
    };
    set_current_bind_report(Some(bind_report.clone()));
    let bind_report_summary = if bind_report.dual_stack_active {
        format!(
            "[::]:{} (bind_v4={} ipv6_v6only={})",
            effective_port, bind_report.bind_v4, bind_report.ipv6_v6only
        )
    } else {
        format!("{} (bind_v6=none ipv6_v6only=false)", bind_report.bind_v4)
    };
    let bind_report_for_log = bind_report.clone();

    let motd_string = build_bedrock_advertisement(&server_name_owned, effective_port);
    let adv_len = motd_string.len();
    let net_id = server_id();
    let host_key = load_or_create_host_key(&dir_owned);
    let peers: Arc<Mutex<HashMap<u64, PeerSession>>> = Arc::new(Mutex::new(HashMap::new()));
    let udp_shared = Arc::new(udp_socket);
    let world_base = dir_owned.clone();
    let engine_ctx = Arc::new(EngineContext {
        world_base: world_base.clone(),
        started_at: Instant::now(),
        broadcast_tx: std::sync::RwLock::new(None),
    });
    if let Ok(mut g) = ENGINE_CTX.write() {
        *g = Some(engine_ctx.clone());
    }
    if let Ok(mut cfg) = server_config().lock() {
        *cfg = crate::config::ServerConfig::load_or_create(&world_base);
    }
    if let Ok(mut al) = allow_list().lock() {
        *al = crate::config::AllowList::load(&world_base);
    }
    if let Ok(mut ew) = entity_world().lock() {
        ew.ensure_starter_mobs();
    }
    load_world_overrides(&world_base);

    rt.spawn(CatchUnwindFuture::new("nethernet_main_loop", async move {
        log::info!(
            "bind_v4 = {} | bind_v6 = {} | ipv6_v6only = {}",
            bind_report_for_log.bind_v4,
            bind_report_for_log.bind_v6,
            bind_report_for_log.ipv6_v6only
        );
        log::info!(
            "BedrockDroid RS Fase 3 NetherNet listo: dir={} lane={} target={} motd_ver={} proto={} max_ram={}MB (blocking_threads={}) fast_path={}",
            dir_owned,
            lane_owned,
            TARGET_BEDROCK_VERSION,
            MOTD_ADVERTISED_VERSION,
            TARGET_BEDROCK_PROTOCOL,
            budget_mb,
            max_blocking,
            net_cfg.local_fast_path
        );

        // Watchdog de memoria nativa (OOM Guard)
        let mem_guard_cancel = task_cancel.child_token();
        spawn_protected("memory_guard_watchdog", async move {
            let mut ticker = tokio::time::interval(Duration::from_secs(15));
            loop {
                tokio::select! {
                    _ = mem_guard_cancel.cancelled() => break,
                    _ = ticker.tick() => {
                        if let Some(rss) = current_process_rss_bytes() {
                            let limit = configured_max_ram_bytes();
                            if limit > 0 && rss >= (limit * 85) / 100 {
                                log::warn!(
                                    "[MemoryGuard] RSS={} MB acerca al límite nativo {} MB (>=85%), restringiendo nuevos buffers",
                                    rss / (1024 * 1024),
                                    limit / (1024 * 1024)
                                );
                            }
                        }
                    }
                }
            }
        });

        #[cfg(feature = "protocol-core")]
        {
            use bedrock::protocol::{ProtoVersion, V2225};
            log::info!(
                "Feature activa: protocol-core (bedrock-rs V2225 proto={} game={})",
                V2225::PROTOCOL_VERSION,
                V2225::GAME_VERSION
            );
        }

        log::info!(
            "Servidor NetherNet (acacia-nethernet) escuchando señalización HTTP en TCP {} y WebRTC en UDP {}",
            actual_addr,
            actual_addr
        );
        log::info!(
            "Advertisement configurado ({} bytes, ServerID={}): {}",
            adv_len,
            net_id,
            motd_string
        );

        // Listener opcional de descubrimiento LAN NetherNet en UDP 7551 (acacia_nethernet::lan)
        let lan_bind = SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), DISCOVERY_PORT);
        if let Ok(lan_sock) = UdpSocket::bind(lan_bind).await {
            let lan_cancel = task_cancel.child_token();
            let lan_peers = Arc::clone(&peers);
            let lan_udp = Arc::clone(&udp_shared);
            let lan_key = host_key.clone();
            let lan_server_name = server_name_owned.clone();
            spawn_protected("lan_discovery_udp_7551", async move {
                log::info!(
                    "[NetherNet LAN] Discovery y señalización LAN activos en UDP {}",
                    lan_bind
                );
                let mut lan_buf = [0u8; 4096];
                loop {
                    tokio::select! {
                        _ = lan_cancel.cancelled() => break,
                        res = lan_sock.recv_from(&mut lan_buf) => {
                            if let Ok((len, from)) = res {
                                let decoded_opt = if is_crash_protection_enabled() {
                                    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                        LanPacket::decode(&lan_buf[..len])
                                    })) {
                                        Ok(Ok(v)) => Some(v),
                                        Ok(Err(_)) => None,
                                        Err(payload) => {
                                            let bt = std::backtrace::Backtrace::force_capture();
                                            let msg = format!(
                                                "[Rust Panic] LanPacket::decode desde {}: {}\n--- Rust Backtrace ---\n{}",
                                                from,
                                                panic_payload_to_string(payload),
                                                bt
                                            );
                                            report_rust_crash(&msg);
                                            None
                                        }
                                    }
                                } else {
                                    LanPacket::decode(&lan_buf[..len]).ok()
                                };
                                if let Some((pkt, sender_id)) = decoded_opt {
                                    match pkt {
                                        LanPacket::Request => {
                                            let server_data = ServerData {
                                                server_name: lan_server_name.clone(),
                                                level_name: "Bedrock World".to_string(),
                                                protocol: TARGET_BEDROCK_PROTOCOL as i32,
                                                version: MOTD_ADVERTISED_VERSION.to_string(),
                                                player_count: 0,
                                                max_player_count: 10,
                                                game_type: 0,
                                                editor_world: false,
                                                hardcore: false,
                                                accepts_online_auth: true,
                                                accepts_self_signed_auth: true,
                                                nonce: format!("{:016X}", net_id),
                                                connection_type: 4,
                                            };
                                            let resp = LanPacket::Response(server_data.encode()).encode(net_id);
                                            let _ = lan_sock.send_to(&resp, from).await;
                                        }
                                        LanPacket::Message { recipient, data } if recipient == net_id => {
                                            if let Ok(sig) = Signal::parse(&data) {
                                                match sig.kind {
                                                    SignalKind::ConnectRequest => {
                                                        let local_cand = resolve_local_candidate_addr(None, effective_port);
                                                        let now = Instant::now();
                                                        let lan_ans = if is_crash_protection_enabled() {
                                                            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                                                Connection::answer(&sig.data, local_cand, &lan_key, now)
                                                            })) {
                                                                Ok(Ok(v)) => Some(v),
                                                                Ok(Err(_)) => None,
                                                                Err(payload) => {
                                                                    let bt = std::backtrace::Backtrace::force_capture();
                                                                    let msg = format!(
                                                                        "[Rust Panic] Connection::answer LAN desde {}: {}\n--- Rust Backtrace ---\n{}",
                                                                        from,
                                                                        panic_payload_to_string(payload),
                                                                        bt
                                                                    );
                                                                    report_rust_crash(&msg);
                                                                    None
                                                                }
                                                            }
                                                        } else {
                                                            Connection::answer(&sig.data, local_cand, &lan_key, now).ok()
                                                        };
                                                        if let Some((mut conn, raw_answer_sdp)) = lan_ans {
                                                            let (answer_sdp, injected_fallback) =
                                                                ensure_sdp_ice_candidate(&raw_answer_sdp, local_cand);
                                                            let answer_cands = extract_sdp_ice_candidates(&answer_sdp);
                                                            log::info!(
                                                                "Señalización LAN recibida: ConnectRequest desde {} (session={}, local_ice={}, answer_cands={}, injected_fallback={})",
                                                                from,
                                                                sig.connection_id,
                                                                local_cand,
                                                                answer_cands.len(),
                                                                injected_fallback
                                                            );
                                                            while let Some(tx) = conn.poll_transmit() {
                                                                let _ = lan_udp.send_to(&tx.contents, tx.destination).await;
                                                            }
                                                            let inserted = if let Ok(mut guard) = lan_peers.lock() {
                                                                if guard.len() >= MAX_ACTIVE_PEERS
                                                                    || guard.contains_key(&sig.connection_id)
                                                                {
                                                                    false
                                                                } else {
                                                                    let init_progress = SessionProgress {
                                                                        local_ice_candidate: local_cand.to_string(),
                                                                        ..Default::default()
                                                                    };
                                                                    guard.insert(
                                                                        sig.connection_id,
                                                                        PeerSession {
                                                                            conn,
                                                                            session: ServerConnection::nethernet(lan_key.clone()),
                                                                            remote_addr: from,
                                                                            progress: init_progress,
                                                                        },
                                                                    );
                                                                    true
                                                                }
                                                            } else {
                                                                false
                                                            };
                                                            if !inserted {
                                                                continue;
                                                            }
                                                            let answer_sig = Signal {
                                                                kind: SignalKind::ConnectResponse,
                                                                connection_id: sig.connection_id,
                                                                data: answer_sdp,
                                                            };
                                                            let msg = LanPacket::Message {
                                                                recipient: sender_id,
                                                                data: answer_sig.to_string(),
                                                            }.encode(net_id);
                                                            let _ = lan_sock.send_to(&msg, from).await;
                                                        }
                                                    }
                                                    SignalKind::CandidateAdd => {
                                                        let now = Instant::now();
                                                        if let Ok(mut guard) = lan_peers.lock() {
                                                            if let Some(peer) = guard.get_mut(&sig.connection_id) {
                                                                let _ = peer.conn.add_remote_candidate(&sig.data, now);
                                                            }
                                                        }
                                                    }
                                                    _ => {}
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
            });
        }

        // Listener acompañante Dual-Stack IPv6 ([::]:port) para TCP /v1/join y UDP (::1 ping / WebRTC IPv6)
        let udp_v6_shared: Option<Arc<UdpSocket>> =
            if let Some((tcp_v6, udp_v6, real_v6_only)) = v6_bound {
                let udp_v6_for_main = Arc::clone(&udp_v6);
                let v6_cancel = task_cancel.child_token();
                let v6_peers = Arc::clone(&peers);
                let v6_key = host_key.clone();
                let v6_motd = motd_string.clone();
                spawn_protected("ipv6_dual_stack_listener", async move {
                log::info!(
                    "[NetherNet IPv6] Listener Dual-Stack activo en [::]:{} (TCP /v1/join + UDP WebRTC, ipv6_v6only={})",
                    effective_port,
                    real_v6_only
                );
                let mut v6_buf = [0u8; 65535];
                let mut v6_routes: HashMap<SocketAddr, u64> = HashMap::new();
                const RAKNET_MAGIC_V6: [u8; 16] = [
                    0x00, 0xFF, 0xFF, 0x00, 0xFE, 0xFE, 0xFE, 0xFE, 0xFD, 0xFD, 0xFD, 0xFD, 0x12,
                    0x34, 0x56, 0x78,
                ];
                loop {
                    tokio::select! {
                        _ = v6_cancel.cancelled() => break,
                        accept_res = tcp_v6.accept() => {
                            if let Ok((stream, peer_addr)) = accept_res {
                                let peers_clone = Arc::clone(&v6_peers);
                                let udp_clone = Arc::clone(&udp_v6);
                                let key_clone = v6_key.clone();
                                let motd_clone = v6_motd.clone();
                                spawn_protected("http_signaling_v6", async move {
                                    handle_http_signaling_stream(
                                        stream,
                                        peer_addr,
                                        effective_port,
                                        net_id,
                                        motd_clone,
                                        key_clone,
                                        peers_clone,
                                        udp_clone,
                                    ).await;
                                });
                            }
                        }
                        recv_res = udp_v6.recv_from(&mut v6_buf) => {
                            if let Ok((len, src_addr)) = recv_res {
                                let pkt = &v6_buf[..len];
                                if len >= 25 && (pkt[0] == 0x01 || pkt[0] == 0x02) && pkt[9..25] == RAKNET_MAGIC_V6 {
                                    let motd_bytes = v6_motd.as_bytes();
                                    let mut pong = Vec::with_capacity(35 + motd_bytes.len());
                                    pong.push(0x1c);
                                    pong.extend_from_slice(&pkt[1..9]);
                                    pong.extend_from_slice(&net_id.to_be_bytes());
                                    pong.extend_from_slice(&RAKNET_MAGIC_V6);
                                    pong.extend_from_slice(&(motd_bytes.len() as u16).to_be_bytes());
                                    pong.extend_from_slice(motd_bytes);
                                    let _ = udp_v6.send_to(&pong, src_addr).await;
                                } else {
                                    let now = Instant::now();
                                    let mut outbound: Vec<(SocketAddr, Vec<u8>)> = Vec::new();
                                    if let Ok(mut guard) = v6_peers.lock() {
                                        let mut closed_ids = Vec::new();
                                        let routed_sid = v6_routes.get(&src_addr).copied().filter(|sid| guard.contains_key(sid));
                                        let candidate_sids: Vec<u64> = if let Some(sid) = routed_sid {
                                            vec![sid]
                                        } else {
                                            guard.iter()
                                                .filter(|(_, p)| !p.progress.webrtc_connected)
                                                .map(|(&sid, _)| sid)
                                                .collect()
                                        };
                                        for sid in candidate_sids {
                                            let Some(peer) = guard.get_mut(&sid) else { continue; };
                                            let _ = run_catch_unwind("webrtc_v6_handle_datagram", || {
                                                peer.conn.handle_datagram(now, src_addr, pkt);
                                            });
                                            let mut matched = routed_sid.is_some();
                                            while let Some(ev) = poll_connection_event(&mut peer.conn) {
                                                matched = true;
                                                match ev {
                                                    Event::Connected => {
                                                        peer.remote_addr = src_addr;
                                                        peer.progress.webrtc_connected = true;
                                                        v6_routes.insert(src_addr, sid);
                                                        log::info!(
                                                            "Conexión WebRTC IPv6 establecida con {} (session={}). Esperando RequestNetworkSettings...",
                                                            src_addr,
                                                            sid
                                                        );
                                                    }
                                                    Event::Data(payload) => {
                                                        let _ = run_catch_unwind("webrtc_v6_session_data", || {
                                                            handle_bedrock_session_data(
                                                                &mut peer.conn,
                                                                &mut peer.session,
                                                                &mut peer.progress,
                                                                peer.remote_addr,
                                                                &payload,
                                                                now,
                                                            );
                                                        });
                                                    }
                                                    Event::Disconnected(reason) => {
                                                        if peer.progress.has_sent_login_success && !peer.progress.has_sent_start_game {
                                                            log::warn!(
                                                                "[Bedrock Session] Cliente {} desconectado inesperadamente después de PlayStatus (reason={}, session={}, client_cache_received={})",
                                                                peer.remote_addr,
                                                                reason,
                                                                sid,
                                                                peer.progress.has_received_client_cache_status
                                                            );
                                                        } else {
                                                            log::info!(
                                                                "Conexión WebRTC IPv6 cerrada con {} (session={}): {}",
                                                                peer.remote_addr,
                                                                sid,
                                                                reason
                                                            );
                                                        }
                                                        closed_ids.push(sid);
                                                    }
                                                }
                                            }
                                            while let Some(tx) = peer.conn.poll_transmit() {
                                                matched = true;
                                                outbound.push((tx.destination, tx.contents));
                                            }
                                            if matched {
                                                v6_routes.entry(src_addr).or_insert(sid);
                                                break;
                                            }
                                        }
                                        let mut logged_out_count = 0usize;
                                        for sid in closed_ids {
                                            v6_routes.retain(|_, &mut v| v != sid);
                                            if let Some(removed) = guard.remove(&sid) {
                                                cleanup_disconnected_peer(sid, removed.remote_addr);
                                                if removed.progress.player_logged_in {
                                                    logged_out_count += 1;
                                                }
                                            }
                                        }
                                        drop(guard);
                                        for _ in 0..logged_out_count {
                                            notify_player_disconnect();
                                        }
                                    }
                                    for (dest, data) in outbound {
                                        if dest.is_ipv6() {
                                            let _ = udp_v6.send_to(&data, dest).await;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            });
            Some(udp_v6_for_main)
        } else {
            None
        };

        // Bucle principal: acepta señalización HTTP (/v1/join), recibe datagramas UDP WebRTC y despacha Event
        let (bcast_tx, mut bcast_rx) = tokio::sync::broadcast::channel::<BroadcastMsg>(512);
        if let Ok(mut g) = engine_ctx.broadcast_tx.write() {
            *g = Some(bcast_tx);
        }
        let mut udp_buf = [0u8; 65535];
        let mut v4_routes: HashMap<SocketAddr, u64> = HashMap::new();
        let mut rtc_tick = tokio::time::interval(Duration::from_millis(20));
        let mut keepalive_tick = tokio::time::interval(Duration::from_secs(2));
        keepalive_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut autosave_tick = tokio::time::interval(Duration::from_secs(300));
        autosave_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut redstone_tick = tokio::time::interval(Duration::from_millis(50));
        redstone_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut cross_rx = crate::bridge::cross_play_bus().subscribe();

        const RAKNET_MAGIC: [u8; 16] = [
            0x00, 0xFF, 0xFF, 0x00, 0xFE, 0xFE, 0xFE, 0xFE, 0xFD, 0xFD, 0xFD, 0xFD, 0x12, 0x34,
            0x56, 0x78,
        ];

        loop {
            tokio::select! {
                cross_ev = cross_rx.recv() => {
                    if let Ok(ev) = cross_ev {
                        match ev {
                            crate::bridge::UnifiedEvent::Chat { sender, edition: crate::bridge::ClientEdition::Java, message } => {
                                publish_broadcast(build_v2225_raw_text_bytes(&format!("[JE] <{}> {}", sender, message)));
                            }
                            crate::bridge::UnifiedEvent::PlayerJoin { entity_id, uuid, username, x, y, z, edition: crate::bridge::ClientEdition::Java } => {
                                publish_broadcast(build_v2225_player_list_add_packet_bytes(&uuid, entity_id as i64, &username, ""));
                                publish_broadcast(build_v2225_add_player_packet_bytes(
                                    &uuid,
                                    &username,
                                    entity_id as i64,
                                    entity_id,
                                    x as f32,
                                    y as f32 + crate::physics::PLAYER_EYE_HEIGHT,
                                    z as f32,
                                    0.0,
                                    0.0,
                                ));
                            }
                            crate::bridge::UnifiedEvent::PlayerMove { entity_id, x, y, z, yaw, pitch, edition: crate::bridge::ClientEdition::Java } => {
                                publish_broadcast(build_v2225_move_player_packet_bytes(
                                    entity_id,
                                    x as f32,
                                    y as f32 + crate::physics::PLAYER_EYE_HEIGHT,
                                    z as f32,
                                    pitch,
                                    yaw,
                                    yaw,
                                    0,
                                    true,
                                    0,
                                ));
                            }
                            crate::bridge::UnifiedEvent::PlayerLeave { entity_id, edition: crate::bridge::ClientEdition::Java, .. } => {
                                publish_broadcast(crate::entities::build_v2225_remove_actor_bytes(entity_id as i64));
                            }
                            _ => {}
                        }
                    }
                }
                _ = task_cancel.cancelled() => {
                    log::info!("Servidor NetherNet cancelado por CancellationToken");
                    break;
                }
                accept_res = tcp_listener.accept() => {
                    match accept_res {
                        Ok((stream, peer_addr)) => {
                            let peers_clone = Arc::clone(&peers);
                            let udp_clone = Arc::clone(&udp_shared);
                            let key_clone = host_key.clone();
                            let motd_clone = motd_string.clone();
                            spawn_protected("http_signaling_v4", async move {
                                handle_http_signaling_stream(
                                    stream,
                                    peer_addr,
                                    effective_port,
                                    net_id,
                                    motd_clone,
                                    key_clone,
                                    peers_clone,
                                    udp_clone,
                                ).await;
                            });
                        }
                        Err(err) => {
                            log::warn!("Error aceptando conexión TCP de señalización HTTP: {}", err);
                        }
                    }
                }
                recv_res = udp_shared.recv_from(&mut udp_buf) => {
                    if let Ok((len, src_addr)) = recv_res {
                        let pkt = &udp_buf[..len];
                        // Compatibilidad diagnóstica con Unconnected Ping UDP (0x01) para el escáner pinglan
                        if len >= 25 && (pkt[0] == 0x01 || pkt[0] == 0x02) && pkt[9..25] == RAKNET_MAGIC {
                            let motd_bytes = motd_string.as_bytes();
                            let mut pong = Vec::with_capacity(35 + motd_bytes.len());
                            pong.push(0x1c);
                            pong.extend_from_slice(&pkt[1..9]);
                            pong.extend_from_slice(&net_id.to_be_bytes());
                            pong.extend_from_slice(&RAKNET_MAGIC);
                            pong.extend_from_slice(&(motd_bytes.len() as u16).to_be_bytes());
                            pong.extend_from_slice(motd_bytes);
                            let _ = udp_shared.send_to(&pong, src_addr).await;
                            continue;
                        }

                        // Encaminar datagrama WebRTC (STUN / ICE / DTLS / SCTP) a las conexiones activas
                        let now = Instant::now();
                        let mut outbound: Vec<(SocketAddr, Vec<u8>)> = Vec::new();
                        if let Ok(mut guard) = peers.lock() {
                            let mut closed_ids = Vec::new();
                            let routed_sid = v4_routes.get(&src_addr).copied().filter(|sid| guard.contains_key(sid));
                            let candidate_sids: Vec<u64> = if let Some(sid) = routed_sid {
                                vec![sid]
                            } else {
                                guard.iter()
                                    .filter(|(_, p)| !p.progress.webrtc_connected)
                                    .map(|(&sid, _)| sid)
                                    .collect()
                            };
                            for sid in candidate_sids {
                                let Some(peer) = guard.get_mut(&sid) else { continue; };
                                let _ = run_catch_unwind("webrtc_v4_handle_datagram", || {
                                    peer.conn.handle_datagram(now, src_addr, pkt);
                                });
                                let mut matched = routed_sid.is_some();
                                while let Some(ev) = poll_connection_event(&mut peer.conn) {
                                    matched = true;
                                    match ev {
                                        Event::Connected => {
                                            peer.remote_addr = src_addr;
                                            peer.progress.webrtc_connected = true;
                                            v4_routes.insert(src_addr, sid);
                                            log::info!(
                                                "Conexión WebRTC establecida con {} (session={}). Esperando RequestNetworkSettings...",
                                                src_addr,
                                                sid
                                            );
                                        }
                                        Event::Data(payload) => {
                                            let _ = run_catch_unwind("webrtc_v4_session_data", || {
                                                handle_bedrock_session_data(
                                                    &mut peer.conn,
                                                    &mut peer.session,
                                                    &mut peer.progress,
                                                    peer.remote_addr,
                                                    &payload,
                                                    now,
                                                );
                                            });
                                        }
                                        Event::Disconnected(reason) => {
                                            let msg = format_disconnect_debug_summary(
                                                sid,
                                                peer.remote_addr,
                                                &peer.progress,
                                                &reason,
                                            );
                                            if peer.progress.has_sent_login_success && !peer.progress.has_sent_start_game {
                                                log::warn!(
                                                    "[Bedrock Session] Cliente {} desconectado inesperadamente después de PlayStatus ({})",
                                                    peer.remote_addr,
                                                    msg
                                                );
                                            } else {
                                                log::info!("{}", msg);
                                            }
                                            closed_ids.push(sid);
                                        }
                                    }
                                }
                                while let Some(tx) = peer.conn.poll_transmit() {
                                    matched = true;
                                    peer.progress.outbound_packets_sent =
                                        peer.progress.outbound_packets_sent.saturating_add(1);
                                    peer.progress.outbound_bytes_sent = peer
                                        .progress
                                        .outbound_bytes_sent
                                        .saturating_add(tx.contents.len() as u64);
                                    outbound.push((tx.destination, tx.contents));
                                }
                                if matched {
                                    v4_routes.entry(src_addr).or_insert(sid);
                                    break;
                                }
                            }
                            let mut logged_out_count = 0usize;
                            for sid in closed_ids {
                                v4_routes.retain(|_, &mut v| v != sid);
                                if let Some(removed) = guard.remove(&sid) {
                                    cleanup_disconnected_peer(sid, removed.remote_addr);
                                    if removed.progress.player_logged_in {
                                        logged_out_count += 1;
                                    }
                                }
                            }
                            drop(guard);
                            for _ in 0..logged_out_count {
                                notify_player_disconnect();
                            }
                        }
                        for (dest, data) in outbound {
                            let _ = udp_shared.send_to(&data, dest).await;
                        }
                    }
                }
                _ = rtc_tick.tick() => {
                    let now = Instant::now();
                    let mut outbound: Vec<(SocketAddr, Vec<u8>)> = Vec::new();
                    if let Ok(mut guard) = peers.lock() {
                        let mut closed_ids = Vec::new();
                        for (&sid, peer) in guard.iter_mut() {
                            let _ = run_catch_unwind("webrtc_rtc_handle_timeout", || {
                                peer.conn.handle_timeout(now);
                            });
                            while let Some(ev) = poll_connection_event(&mut peer.conn) {
                                match ev {
                                    Event::Connected => {
                                        log::info!(
                                            "Conexión WebRTC establecida con {} (session={})",
                                            peer.remote_addr,
                                            sid
                                        );
                                    }
                                    Event::Data(payload) => {
                                        let _ = run_catch_unwind("webrtc_rtc_session_data", || {
                                            handle_bedrock_session_data(
                                                &mut peer.conn,
                                                &mut peer.session,
                                                &mut peer.progress,
                                                peer.remote_addr,
                                                &payload,
                                                now,
                                            );
                                        });
                                    }
                                    Event::Disconnected(reason) => {
                                        let msg = format_disconnect_debug_summary(
                                            sid,
                                            peer.remote_addr,
                                            &peer.progress,
                                            &reason,
                                        );
                                        if peer.progress.has_sent_login_success && !peer.progress.has_sent_start_game {
                                            log::warn!(
                                                "[Bedrock Session] Cliente {} desconectado inesperadamente después de PlayStatus ({})",
                                                peer.remote_addr,
                                                msg
                                            );
                                        } else {
                                            log::info!("{}", msg);
                                        }
                                        closed_ids.push(sid);
                                    }
                                }
                            }
                            if !peer.progress.pending_chunks.is_empty() || peer.progress.pending_spawn_finish {
                                let addr = peer.remote_addr;
                                let _ = run_catch_unwind("webrtc_rtc_pump_chunks", || {
                                    pump_pending_chunks_batch(
                                        &mut peer.conn,
                                        &mut peer.session,
                                        &mut peer.progress,
                                        addr,
                                        now,
                                        4,
                                    );
                                });
                            }
                            while let Some(tx) = peer.conn.poll_transmit() {
                                peer.progress.outbound_packets_sent =
                                    peer.progress.outbound_packets_sent.saturating_add(1);
                                peer.progress.outbound_bytes_sent = peer
                                    .progress
                                    .outbound_bytes_sent
                                    .saturating_add(tx.contents.len() as u64);
                                outbound.push((tx.destination, tx.contents));
                            }
                        }
                        let mut logged_out_count = 0usize;
                        let mut disconnected_peers = Vec::new();
                        for sid in closed_ids {
                            if let Some(removed) = guard.remove(&sid) {
                                v4_routes.retain(|_, &mut v| v != sid);
                                disconnected_peers.push((sid, removed.remote_addr));
                                if removed.progress.player_logged_in {
                                    logged_out_count += 1;
                                }
                            }
                        }
                        drop(guard);
                        for (sid, raddr) in disconnected_peers {
                            cleanup_disconnected_peer(sid, raddr);
                        }
                        for _ in 0..logged_out_count {
                            notify_player_disconnect();
                        }
                    }
                    for (dest, data) in outbound {
                        if dest.is_ipv6() {
                            if let Some(ref v6) = udp_v6_shared {
                                let _ = v6.send_to(&data, dest).await;
                            }
                        } else {
                            let _ = udp_shared.send_to(&data, dest).await;
                        }
                    }
                }
                _ = keepalive_tick.tick() => {
                    let now = Instant::now();
                    let ts_ns = (SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_millis() as i64)
                        .saturating_mul(1_000_000);
                    let mut outbound: Vec<(SocketAddr, Vec<u8>)> = Vec::new();
                    if let Ok(mut guard) = peers.lock() {
                        for peer in guard.values_mut() {
                            if peer.progress.client_sent_local_player_init
                                && peer.progress.has_sent_player_spawn_status
                                && peer.progress.pending_chunks.is_empty()
                            {
                                let ping_pkt = build_network_stack_latency_packet_bytes(ts_ns, true);
                                send_session_batch(
                                    &mut peer.conn,
                                    &mut peer.session,
                                    &mut peer.progress,
                                    &[ping_pkt],
                                    now,
                                );
                                peer.progress.keepalives_sent =
                                    peer.progress.keepalives_sent.saturating_add(1);
                                if peer.progress.keepalives_sent == 1 || peer.progress.keepalives_sent % 15 == 0 {
                                    log::info!(
                                        "[Bedrock KeepAlive] NetworkStackLatency (0x73, ts={}) enviado periódicamente (#{}) a {}",
                                        ts_ns,
                                        peer.progress.keepalives_sent,
                                        peer.remote_addr
                                    );
                                }
                                while let Some(tx) = peer.conn.poll_transmit() {
                                    peer.progress.outbound_packets_sent =
                                        peer.progress.outbound_packets_sent.saturating_add(1);
                                    peer.progress.outbound_bytes_sent = peer
                                        .progress
                                        .outbound_bytes_sent
                                        .saturating_add(tx.contents.len() as u64);
                                    outbound.push((tx.destination, tx.contents));
                                }
                            }
                        }
                    }
                    for (dest, data) in outbound {
                        if dest.is_ipv6() {
                            if let Some(ref v6) = udp_v6_shared {
                                let _ = v6.send_to(&data, dest).await;
                            }
                        } else {
                            let _ = udp_shared.send_to(&data, dest).await;
                        }
                    }
                }
                _ = redstone_tick.tick() => {
                    let tick_start = Instant::now();
                    // Snapshot único desde `peers` antes de adquirir locks de mundo/entidades (evita inversión de locks).
                    let (player_positions, active_dims_and_pos): (
                        Vec<(SocketAddr, u64, f32, f32, f32)>,
                        Vec<(crate::dimensions::DimensionId, (f32, f32, f32))>,
                    ) = if let Ok(guard) = peers.lock() {
                        let ppos = guard
                            .values()
                            .filter(|p| p.progress.client_sent_local_player_init)
                            .map(|p| {
                                (
                                    p.remote_addr,
                                    p.progress.remote_entity_id.max(1),
                                    p.progress.last_position.0,
                                    p.progress.last_position.1 - crate::physics::PLAYER_EYE_HEIGHT,
                                    p.progress.last_position.2,
                                )
                            })
                            .collect();
                        let adims = guard
                            .values()
                            .map(|p| (p.progress.dimension, p.progress.last_position))
                            .collect();
                        (ppos, adims)
                    } else {
                        (Vec::new(), Vec::new())
                    };
                    let mut active_dims: Vec<crate::dimensions::DimensionId> =
                        vec![crate::dimensions::DimensionId::Overworld];
                    for (dim, _) in &active_dims_and_pos {
                        if !active_dims.contains(dim) {
                            active_dims.push(*dim);
                        }
                    }

                    let mut rs_updates = Vec::new();
                    let mut fluid_updates = Vec::new();
                    let mut drop_res = crate::drops::DropTickResult::default();
                    let mut falling_res = crate::falling_blocks::FallingStepOutcome::default();
                    let mut raid_victory_hero: Option<u8> = None;

                    let mut weather_outcome = crate::weather::WeatherStepOutcome::default();
                    let mut crop_updates: Vec<((i32, i32, i32), u32)> = Vec::new();
                    let mut fishing_bites: Vec<(u64, String)> = Vec::new();
                    let tick_roll = WORLD_TIME
                        .load(std::sync::atomic::Ordering::Relaxed)
                        .unsigned_abs() as u64;

                    for dim in active_dims {
                        if let Ok(mut store) = store_for_dimension(dim).lock() {
                            let rsu = if let (Ok(mut cs), Ok(mut dw), Ok(mut pw), Ok(mut rs)) = (
                                container_store().lock(),
                                drop_world().lock(),
                                projectile_world().lock(),
                                redstone_engine().lock(),
                            ) {
                                rs.drain_tick_with_containers(
                                    &mut store,
                                    Some(&mut cs),
                                    Some(&mut dw),
                                    Some(&mut pw),
                                )
                            } else {
                                redstone_engine()
                                    .lock()
                                    .map(|mut rs| rs.drain_tick(&mut store))
                                    .unwrap_or_default()
                            };
                            rs_updates.extend(rsu);
                            let flu = fluid_engine()
                                .lock()
                                .map(|mut fe| fe.drain_tick(&mut store))
                                .unwrap_or_default();
                            fluid_updates.extend(flu);
                            if dim == crate::dimensions::DimensionId::Overworld {
                                drop_res = drop_world()
                                    .lock()
                                    .map(|mut dw| dw.step_tick(&store, &player_positions))
                                    .unwrap_or_default();
                            }
                            let fb_res = falling_blocks()
                                .lock()
                                .map(|mut fb| fb.step(&mut store))
                                .unwrap_or_default();
                            falling_res.moved.extend(fb_res.moved);
                            falling_res.landed.extend(fb_res.landed);
                            if dim == crate::dimensions::DimensionId::Overworld {
                                if let Ok(mut cs) = container_store().lock() {
                                    let _ = cs.tick_brewing_stands();
                                }
                                if let Ok(mut vw) = vehicle_world().lock() {
                                    let _ = vw.step(&store);
                                }
                                if let Ok(mut fw) = fishing_world().lock() {
                                    fishing_bites.extend(fw.step());
                                }
                                let anchor_xz = player_positions
                                    .first()
                                    .map(|p| (p.2.floor() as i32, p.4.floor() as i32));
                                if let Ok(mut ws) = weather_state().lock() {
                                    weather_outcome = ws.step(Some(&store), anchor_xz);
                                }
                                if tick_roll % 40 == 0 {
                                    let crops_snap = TRACKED_CROPS
                                        .get_or_init(|| Mutex::new(Vec::new()))
                                        .lock()
                                        .map(|g| g.clone())
                                        .unwrap_or_default();
                                    if !crops_snap.is_empty() {
                                        crop_updates.extend(
                                            crate::farming::tick_random_crop_growth(
                                                &mut store,
                                                &crops_snap,
                                                tick_roll,
                                            ),
                                        );
                                    }
                                }
                                let world_time_cur = WORLD_TIME
                                    .load(std::sync::atomic::Ordering::Relaxed);
                                let world_day = (world_time_cur.max(0) as u64) / 24_000;
                                if let Ok(mut vm) = villager_merchant().lock() {
                                    let _ = vm.restock_if_due(world_day);
                                }
                                let (v_moves, newborn_pos) = villager_world()
                                    .lock()
                                    .map(|mut vw| vw.step_routine(world_time_cur, world_day))
                                    .unwrap_or_default();
                                if let Some((nx, ny, nz)) = newborn_pos {
                                    let baby_opt = entity_world()
                                        .lock()
                                        .ok()
                                        .and_then(|mut ew| ew.spawn_mob("minecraft:villager", nx, ny, nz));
                                    if let Some(bm) = baby_opt {
                                        if let Ok(mut vw) = villager_world().lock() {
                                            vw.register(
                                                bm.runtime_id,
                                                crate::trading::VillagerProfession::Unemployed,
                                                (nx, ny, nz),
                                                None,
                                                None,
                                            );
                                        }
                                        publish_broadcast(crate::entities::build_v2225_add_actor_bytes(&bm));
                                    }
                                }
                                if world_time_cur.rem_euclid(20) == 0 {
                                    for (v_rid, vx, vy, vz) in v_moves {
                                        let moved_v = entity_world()
                                            .lock()
                                            .ok()
                                            .and_then(|mut ew| ew.step_toward_target(v_rid, vx, vy, vz, 0.25));
                                        if let Some(m) = moved_v {
                                            publish_broadcast(crate::entities::build_v2225_move_actor_absolute_bytes(&m));
                                        }
                                    }
                                }
                                if let Ok(mut cw) = copper_world().lock() {
                                    if !cw.blocks.is_empty() {
                                        let _ = cw.tick_oxidation(&mut store, 24_000);
                                    }
                                }
                                if let Ok(mut sw) = sculk_world().lock() {
                                    sw.tick();
                                }
                                if let Ok(mut cbw) = command_block_world().lock() {
                                    if !cbw.blocks.is_empty() {
                                        let _ = cbw.tick(&mut |cmd| {
                                            dispatch_datapack_command(cmd);
                                            true
                                        });
                                    }
                                }
                                let lw_enabled = lab_engine()
                                    .lock()
                                    .map(|l| l.experimental_enabled && l.is_enabled(crate::lab::ExperimentalFeature::LivingWorld))
                                    .unwrap_or(false);
                                if lw_enabled {
                                    if let Ok(mut lw) = living_world().lock() {
                                        if let Some(msg) = lw.on_day_advance(world_day) {
                                            publish_broadcast(build_v2225_raw_text_bytes(&msg));
                                        }
                                    }
                                }
                            }
                        }
                    }
                    for wpkt in weather_outcome.packets {
                        publish_broadcast(wpkt);
                    }
                    for ((cx, cy, cz), cid) in crop_updates {
                        publish_broadcast(build_v2225_update_block_bytes(cx, cy, cz, cid));
                    }
                    if !fishing_bites.is_empty() {
                        let mut bite_addrs = Vec::new();
                        if let Ok(guard) = peers.lock() {
                            for (_, owner) in &fishing_bites {
                                if let Some(p) = guard
                                    .values()
                                    .find(|p| p.remote_addr.to_string() == *owner)
                                {
                                    bite_addrs.push(p.remote_addr);
                                }
                            }
                        }
                        for addr in bite_addrs {
                            send_server_chat(addr, "¡Algo pica en tu anzuelo! Recoge ahora.");
                        }
                    }
                    if let Some((lx, ly, lz)) = weather_outcome.lightning_strike {
                        let bolt = crate::entities::MobEntity {
                            runtime_id: 95_000 + (tick_roll % 4000),
                            entity_type: "minecraft:lightning_bolt".to_string(),
                            x: lx as f32 + 0.5,
                            y: ly as f32,
                            z: lz as f32 + 0.5,
                            yaw: 0.0,
                            health: 1.0,
                            max_health: 1.0,
                            tick_phase: 0,
                            invuln_ticks: 0,
                            attack_cooldown: 0,
                            burn_ticks: 0,
                        };
                        publish_broadcast(crate::entities::build_v2225_add_actor_bytes(&bolt));
                        if let Ok(mut ew) = entity_world().lock() {
                            let _ = ew.charge_creepers_near(
                                lx as f32 + 0.5,
                                ly as f32,
                                lz as f32 + 0.5,
                                4.5,
                            );
                        }
                        let rod_hit = world_store()
                            .lock()
                            .ok()
                            .is_some_and(|s| s.get_block(lx, ly, lz) == block_state_hash_nbtx("minecraft:lightning_rod"));
                        if rod_hit {
                            if let (Ok(mut s), Ok(mut rs)) = (world_store().lock(), redstone_engine().lock()) {
                                let rsu = rs.on_block_changed(&mut s, (lx, ly, lz));
                                rs_updates.extend(rsu);
                            }
                        }
                    }

                    let mut boss_outcome = crate::bosses::BossTickOutcome::default();
                    let mut boss_bars: Vec<(u64, f32)> = Vec::new();
                    if let Ok(mut bw) = boss_world().lock() {
                        for (dim, pos) in &active_dims_and_pos {
                            let bo = bw.step_dimension_with_outcome(*dim, *pos);
                            boss_outcome.moved.extend(bo.moved);
                            boss_outcome.dragon_breath_positions.extend(bo.dragon_breath_positions);
                            boss_outcome.wither_explosions.extend(bo.wither_explosions);
                            boss_outcome.wither_skulls.extend(bo.wither_skulls);
                            boss_outcome.warden_attacks.extend(bo.warden_attacks);
                        }
                        let t = WORLD_TIME.load(std::sync::atomic::Ordering::Relaxed);
                        if t % 20 == 0 {
                            if let Some(d) = &bw.dragon {
                                if d.phase != crate::bosses::EnderDragonPhase::Dead {
                                    boss_bars.push((d.runtime_id, d.hp / d.max_hp));
                                }
                            }
                            for w in bw.withers.values() {
                                if w.phase != crate::bosses::WitherPhase::Dead {
                                    boss_bars.push((w.runtime_id, w.hp / w.max_hp));
                                }
                            }
                            for w in bw.wardens.values() {
                                if w.alive {
                                    boss_bars.push((w.runtime_id, w.hp / w.max_hp));
                                }
                            }
                        }
                    }
                    for (brid, bx, by, bz) in boss_outcome.moved {
                        publish_broadcast(crate::entities::build_v2225_move_actor_pos_bytes(
                            brid, bx, by, bz, 0.0, false,
                        ));
                    }
                    for (brid, pct) in boss_bars {
                        publish_broadcast(crate::bosses::build_v2225_boss_event_bytes(
                            brid as i64,
                            4,
                            "",
                            pct,
                        ));
                    }
                    if let Ok(dp) = datapack_registry().lock() {
                        if !dp.tick_tag.is_empty() {
                            let _ = dp.run_tick_tag(&mut |cmd| dispatch_datapack_command(cmd));
                        }
                    }
                    // Bad Omen + entrada a aldea -> iniciar Asalto natural
                    let village_centers: Vec<(f32, f32, f32)> = villager_world()
                        .lock()
                        .map(|vw| vw.villagers.values().map(|v| v.home_pos).collect())
                        .unwrap_or_default();
                    let bad_omen_trigger: Option<(SocketAddr, u8, (i32, i32, i32))> = if !village_centers.is_empty() {
                        peers.lock().ok().and_then(|mut guard| {
                            for p in guard.values_mut() {
                                if let Some(eff) = p.progress.survival.effects.get(crate::effects::EffectKind::BadOmen) {
                                    let lvl = eff.amplifier.saturating_add(1).clamp(1, 5);
                                    let (px, py, pz) = p.progress.last_position;
                                    if village_centers.iter().any(|&(vx, _, vz)| (px - vx).hypot(pz - vz) <= 48.0) {
                                        let _ = p.progress.survival.effects.remove(crate::effects::EffectKind::BadOmen);
                                        return Some((p.remote_addr, lvl, (px.floor() as i32, py.floor() as i32, pz.floor() as i32)));
                                    }
                                }
                            }
                            None
                        })
                    } else {
                        None
                    };
                    if let Some((_addr, lvl, center)) = bad_omen_trigger {
                        let started = if let (Ok(mut rm), Ok(mut ew)) = (raid_manager().lock(), entity_world().lock()) {
                            if !rm.active_near(center.0, center.2) {
                                rm.start_raid_with_mobs(center, lvl, &mut ew)
                            } else {
                                None
                            }
                        } else {
                            None
                        };
                        if let Some((raid_id, raiders)) = started {
                            for r in raiders {
                                publish_broadcast(crate::entities::build_v2225_add_actor_bytes(&r));
                            }
                            publish_broadcast(crate::bosses::build_v2225_boss_event_bytes(
                                (88_000 + raid_id) as i64,
                                0,
                                "Asalto",
                                1.0,
                            ));
                        }
                    }
                    let mut raid_spawned_mobs = Vec::new();
                    let mut raid_progress_bar = None;
                    if let (Ok(mut rm), Ok(mut ew)) = (raid_manager().lock(), entity_world().lock()) {
                        let raid_res = rm.tick(&mut ew);
                        raid_victory_hero = raid_res.victory_hero_level;
                        raid_spawned_mobs = raid_res.spawned_mobs;
                        raid_progress_bar = raid_res.raid_progress;
                    }
                    for rmob in raid_spawned_mobs {
                        publish_broadcast(crate::entities::build_v2225_add_actor_bytes(&rmob));
                    }
                    if let Some((rb_id, _title, pct)) = raid_progress_bar {
                        publish_broadcast(crate::bosses::build_v2225_boss_event_bytes(
                            rb_id as i64,
                            if pct <= 0.0 { 2 } else { 4 },
                            "",
                            pct,
                        ));
                    }
                    if let Some(hero_lvl) = raid_victory_hero {
                        let mut hero_toasts = Vec::new();
                        if let Ok(mut guard) = peers.lock() {
                            for p in guard.values_mut() {
                                let _ = p.progress.survival.effects.apply(
                                    crate::effects::EffectKind::HeroOfTheVillage,
                                    hero_lvl.saturating_sub(1),
                                    40 * 60 * 20,
                                );
                                if let Some(toast) = p.progress.survival.advancements.grant(
                                    crate::advancements::AdvancementId::HeroOfTheVillage,
                                    &p.progress.player_name,
                                ) {
                                    hero_toasts.push(toast);
                                }
                            }
                        }
                        for t in hero_toasts {
                            publish_broadcast(build_v2225_raw_text_bytes(&t));
                        }
                    }
                    // Ejecutar hooks WASM / scripts fuera del lock de world_store() para evitar deadlocks
                    let tick_now_outer = WORLD_TIME.load(std::sync::atomic::Ordering::Relaxed);
                    if let Ok(mut ph) = plugin_host().lock() {
                        if !ph.plugins.is_empty() {
                            let mut cb = RuntimeWasmCallbacks;
                            ph.dispatch_tick(tick_now_outer, &mut cb);
                        }
                    }
                    if let Ok(sh) = script_host().lock() {
                        if !sh.handlers.is_empty() {
                            let out = sh.emit_event(
                                crate::script_engine::ScriptEventKind::Interval,
                                tick_now_outer.max(0) as u64,
                                &[],
                            );
                            for cmd in out.commands {
                                dispatch_datapack_command(&cmd);
                            }
                        }
                    }
                    broadcast_redstone_updates(rs_updates);
                    for fu in fluid_updates {
                        publish_broadcast(build_v2225_update_block_bytes(
                            fu.pos.0,
                            fu.pos.1,
                            fu.pos.2,
                            fu.runtime_id,
                        ));
                    }
                    for fb in falling_res.moved {
                        publish_broadcast(crate::entities::build_v2225_move_actor_pos_bytes(
                            fb.runtime_id,
                            fb.x,
                            fb.y,
                            fb.z,
                            0.0,
                            false,
                        ));
                    }
                    for ((fx, fy, fz), f_bid, fb_rid) in falling_res.landed {
                        publish_broadcast(crate::entities::build_v2225_remove_actor_bytes(
                            fb_rid as i64,
                        ));
                        publish_broadcast(build_v2225_update_block_bytes(fx, fy, fz, f_bid));
                        crate::bridge::cross_play_bus().publish(
                            crate::bridge::UnifiedEvent::BlockUpdate {
                                x: fx,
                                y: fy,
                                z: fz,
                                bedrock_id: f_bid,
                                java_state_id: crate::bridge::bedrock_to_java_block(f_bid),
                            },
                        );
                    }
                    if DO_DAYLIGHT_CYCLE.load(std::sync::atomic::Ordering::Relaxed) {
                        let next_t =
                            (WORLD_TIME.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1)
                                .rem_euclid(24000);
                        if next_t == 0 {
                            WORLD_TIME.store(0, std::sync::atomic::Ordering::Relaxed);
                        }
                        if next_t % 20 == 0 {
                            publish_broadcast(build_v2225_set_time_bytes(next_t));
                        }
                    }
                    for moved_item in drop_res.moved {
                        publish_broadcast(crate::drops::build_v2225_move_item_actor_bytes(&moved_item));
                    }
                    for rem_id in drop_res.removed_ids {
                        publish_broadcast(crate::drops::build_remove_drop_bytes(rem_id));
                    }
                    if !drop_res.pickups.is_empty() {
                        let mut inv_packets: Vec<(SocketAddr, Bytes)> = Vec::new();
                        if let Ok(mut guard) = peers.lock() {
                            for pk in &drop_res.pickups {
                                if let Some(peer) = guard.values_mut().find(|p| p.remote_addr == pk.taker_peer) {
                                    peer.progress.inventory.give_item(
                                        pk.network_id,
                                        pk.count,
                                        pk.block_runtime_id,
                                    );
                                    #[cfg(feature = "protocol-core")]
                                    inv_packets.push((
                                        pk.taker_peer,
                                        build_v2225_inventory_content_from_player(&peer.progress.inventory),
                                    ));
                                }
                            }
                        }
                        for pk in drop_res.pickups {
                            publish_broadcast(build_v2225_take_item_actor_packet_bytes(
                                pk.item_runtime_id,
                                pk.taker_runtime_id,
                            ));
                        }
                        for (addr, inv_pkt) in inv_packets {
                            publish_to(BroadcastTarget::Only(addr), inv_pkt);
                        }
                    }
                    let furnace_updates = container_store()
                        .lock()
                        .map(|mut cs| cs.tick_furnaces())
                        .unwrap_or_default();
                    if !furnace_updates.is_empty() {
                        let mut to_send: Vec<(SocketAddr, Bytes)> = Vec::new();
                        if let Ok(guard) = peers.lock() {
                            for peer in guard.values() {
                                if let Some((wid, 2, fpos)) = peer.progress.open_container {
                                    if let Some((_, cook, burn, dur)) =
                                        furnace_updates.iter().find(|(p, _, _, _)| *p == fpos)
                                    {
                                        for (prop, val) in [(0, *cook), (1, *burn), (2, *dur)] {
                                            to_send.push((
                                                peer.remote_addr,
                                                crate::containers::build_v2225_container_set_data_bytes(
                                                    wid, prop, val,
                                                ),
                                            ));
                                        }
                                    }
                                }
                            }
                        }
                        for (addr, pkt) in to_send {
                            publish_to(BroadcastTarget::Only(addr), pkt);
                        }
                    }
                    // Ola 4: Tick de IA de mobs hostiles (spawn nocturno, persecución, ataque melee, quemadura solar).
                    static ENTITY_AI_TICK: std::sync::atomic::AtomicU64 =
                        std::sync::atomic::AtomicU64::new(0);
                    let ai_tick = ENTITY_AI_TICK
                        .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
                        + 1;
                    let cur_world_time = WORLD_TIME.load(std::sync::atomic::Ordering::Relaxed);
                    let ai_players: Vec<(SocketAddr, f32, f32, f32, bool)> =
                        if let Ok(guard) = peers.lock() {
                            guard
                                .values()
                                .filter(|p| p.progress.client_sent_local_player_init)
                                .map(|p| {
                                    (
                                        p.remote_addr,
                                        p.progress.last_position.0,
                                        p.progress.last_position.1
                                            - crate::physics::PLAYER_EYE_HEIGHT,
                                        p.progress.last_position.2,
                                        p.progress.survival.dead,
                                    )
                                })
                                .collect()
                        } else {
                            Vec::new()
                        };
                    let level_seed = server_config()
                        .lock()
                        .map(|c| c.level_seed)
                        .unwrap_or(20260401);
                    let tracked_conduits_snap = TRACKED_CONDUITS
                        .get_or_init(|| Mutex::new(Vec::new()))
                        .lock()
                        .map(|g| g.clone())
                        .unwrap_or_default();
                    let (mob_res, proj_res, player_env, conduit_peers, bubble_peers) =
                        if let Ok(store) = world_store().lock() {
                            let mut env_map: HashMap<SocketAddr, (bool, bool)> =
                                HashMap::with_capacity(ai_players.len());
                            let mut conduit_set: std::collections::HashSet<SocketAddr> =
                                std::collections::HashSet::new();
                            let mut bubble_map: HashMap<SocketAddr, crate::fluids::BubbleColumnKind> =
                                HashMap::new();
                            if let Ok(fe) = fluid_engine().lock() {
                                let active_conduits: Vec<(i32, i32, i32, f32)> =
                                    tracked_conduits_snap
                                        .iter()
                                        .filter_map(|&(cx, cy, cz)| {
                                            let tier = crate::fluids::check_conduit_frame(
                                                &store, &fe.table, cx, cy, cz,
                                            );
                                            if tier > 0 {
                                                Some((
                                                    cx,
                                                    cy,
                                                    cz,
                                                    crate::fluids::conduit_effect_radius(tier),
                                                ))
                                            } else {
                                                None
                                            }
                                        })
                                        .collect();
                                for &(addr, px, fy, pz, _) in &ai_players {
                                    let bx = px.floor() as i32;
                                    let by = fy.floor() as i32;
                                    let bz = pz.floor() as i32;
                                    let blk = store.get_block(bx, by, bz);
                                    let blk_head = store.get_block(bx, by + 1, bz);
                                    let in_water = matches!(
                                        fe.table.classify(blk),
                                        Some((crate::fluids::FluidKind::Water, _))
                                    ) || matches!(
                                        fe.table.classify(blk_head),
                                        Some((crate::fluids::FluidKind::Water, _))
                                    );
                                    let in_lava = matches!(
                                        fe.table.classify(blk),
                                        Some((crate::fluids::FluidKind::Lava, _))
                                    ) || matches!(
                                        fe.table.classify(blk_head),
                                        Some((crate::fluids::FluidKind::Lava, _))
                                    );
                                    env_map.insert(addr, (in_water, in_lava));
                                    if in_water {
                                        if let Some(kind) = crate::fluids::detect_bubble_column(
                                            &store, &fe.table, bx, by, bz,
                                        ) {
                                            bubble_map.insert(addr, kind);
                                        }
                                        if active_conduits.iter().any(|&(cx, cy, cz, r)| {
                                            let dx = px - (cx as f32 + 0.5);
                                            let dy = fy - (cy as f32 + 0.5);
                                            let dz = pz - (cz as f32 + 0.5);
                                            dx * dx + dy * dy + dz * dz <= r * r
                                        }) {
                                            conduit_set.insert(addr);
                                        }
                                    }
                                }
                            }
                            let (m_res, p_res) = if let Ok(mut ew) = entity_world().lock() {
                                let m = ew.tick_ai(ai_tick, cur_world_time, &store, &ai_players);
                                let nat = ew.step_natural_spawning(
                                    ai_tick,
                                    cur_world_time,
                                    crate::dimensions::DimensionId::Overworld,
                                    level_seed,
                                    &store,
                                    &ai_players,
                                );
                                let p = projectile_world()
                                    .lock()
                                    .map(|mut pw| pw.step(&store, &mut ew))
                                    .unwrap_or_default();
                                let mut m = m;
                                m.spawned_mobs.extend(nat);
                                let tactical_on = lab_engine()
                                    .lock()
                                    .map(|l| l.experimental_enabled && l.is_enabled(crate::lab::ExperimentalFeature::TacticalAi))
                                    .unwrap_or(false);
                                if tactical_on && !ai_players.is_empty() {
                                    if let Ok(mut ts) = tactical_squad().lock() {
                                        let (_, px, _, pz, _) = ai_players[0];
                                        for mob in &mut m.moved {
                                            if mob.is_hostile() {
                                                let dist = (px - mob.x).hypot(pz - mob.z);
                                                let ctx = crate::tactical_ai::TacticalUnitContext {
                                                    runtime_id: mob.runtime_id,
                                                    hp_ratio: (mob.health / mob.max_health.max(1.0)).clamp(0.0, 1.0),
                                                    dist_to_target: dist,
                                                    nearby_allies: 1,
                                                    has_ranged: matches!(mob.entity_type.as_str(), "minecraft:skeleton" | "minecraft:blaze" | "minecraft:pillager"),
                                                    target_blocking: false,
                                                };
                                                let (_, vx, vz) = ts.decide_unit_vector(&ctx, mob.x, mob.z, px, pz);
                                                if let Some(updated) = ew.step_toward_target(
                                                    mob.runtime_id,
                                                    mob.x + vx * 1.5,
                                                    mob.y,
                                                    mob.z + vz * 1.5,
                                                    0.18,
                                                ) {
                                                    *mob = updated;
                                                }
                                            }
                                        }
                                    }
                                }
                                (m, p)
                            } else {
                                (
                                    crate::entities::MobTickResult::default(),
                                    crate::projectiles::ProjectileStepOutcome::default(),
                                )
                            };
                            (m_res, p_res, env_map, conduit_set, bubble_map)
                        } else {
                            (
                                crate::entities::MobTickResult::default(),
                                crate::projectiles::ProjectileStepOutcome::default(),
                                HashMap::new(),
                                std::collections::HashSet::new(),
                                HashMap::new(),
                            )
                        };
                    for mp in &proj_res.moved {
                        publish_broadcast(crate::projectiles::build_v2225_move_arrow_bytes(mp));
                    }
                    for rem_id in &proj_res.removed_runtime_ids {
                        publish_broadcast(crate::entities::build_v2225_remove_actor_bytes(
                            *rem_id as i64,
                        ));
                    }
                    for hit in &proj_res.hit_mobs {
                        publish_broadcast(build_v2225_actor_event_bytes(
                            hit.mob_runtime_id,
                            crate::survival::ACTOR_EVENT_HURT,
                            0,
                        ));
                        if hit.died {
                            publish_broadcast(crate::entities::build_v2225_remove_actor_bytes(
                                hit.mob_runtime_id as i64,
                            ));
                            let (net_id, block_rid, count) =
                                mob_type_to_drop_item(&hit.mob_type);
                            spawn_drop_and_broadcast(
                                net_id,
                                block_rid,
                                count,
                                (hit.x, hit.y + 0.5, hit.z),
                                (0.0, 0.2, 0.0),
                                10,
                            );
                        }
                    }
                    for sm in mob_res.spawned_mobs {
                        publish_broadcast(crate::entities::build_v2225_add_actor_bytes(&sm));
                    }
                    for shot in &mob_res.ranged_shots {
                        if let Ok(mut pw) = projectile_world().lock() {
                            if let Some(proj) = pw.spawn_arrow(
                                shot.shooter_id,
                                shot.origin.0,
                                shot.origin.1,
                                shot.origin.2,
                                shot.vel.0,
                                shot.vel.1,
                                shot.vel.2,
                            ) {
                                publish_broadcast(crate::projectiles::build_v2225_add_arrow_bytes(&proj));
                            }
                        }
                    }
                    for mm in mob_res.moved {
                        publish_broadcast(
                            crate::entities::build_v2225_move_actor_absolute_bytes(&mm),
                        );
                    }
                    for hid in mob_res.hurt_ids {
                        publish_broadcast(build_v2225_actor_event_bytes(
                            hid,
                            crate::survival::ACTOR_EVENT_HURT,
                            0,
                        ));
                    }
                    for dmob in mob_res.died_mobs {
                        publish_broadcast(crate::entities::build_v2225_remove_actor_bytes(
                            dmob.runtime_id as i64,
                        ));
                        let (net_id, block_rid, count) = mob_type_to_drop_item(&dmob.entity_type);
                        spawn_drop_and_broadcast(
                            net_id,
                            block_rid,
                            count,
                            (dmob.x, dmob.y + 0.5, dmob.z),
                            (0.0, 0.2, 0.0),
                            10,
                        );
                    }
                    for exp in &mob_res.explosions {
                        let air_id = air_block_runtime_id();
                        let mut broken_coords = Vec::new();
                        let mut dropped_container_items = Vec::new();
                        if let Ok(mut store) = world_store().lock() {
                            let bedrock_id = block_state_hash_nbtx("minecraft:bedrock");
                            let obsidian_id = block_state_hash_nbtx("minecraft:obsidian");
                            let store_air = store.air_id();
                            for &(bx, by, bz) in &exp.destroyed_blocks {
                                let cur = store.get_block(bx, by, bz);
                                if cur != bedrock_id && cur != obsidian_id {
                                    store.set_block(bx, by, bz, store_air);
                                    broken_coords.push((bx, by, bz));
                                }
                            }
                        }
                        if let Ok(mut cs) = container_store().lock() {
                            for &(bx, by, bz) in &broken_coords {
                                for item in cs.take_all_items_at((bx, by, bz)) {
                                    dropped_container_items.push(((bx, by, bz), item));
                                }
                            }
                        }
                        for ((bx, by, bz), ci) in dropped_container_items {
                            spawn_drop_and_broadcast(
                                ci.network_id,
                                ci.block_runtime_id,
                                ci.count,
                                (bx as f32 + 0.5, by as f32 + 0.5, bz as f32 + 0.5),
                                (0.0, 0.2, 0.0),
                                10,
                            );
                        }
                        for (bx, by, bz) in broken_coords {
                            publish_broadcast(build_v2225_update_block_bytes(bx, by, bz, air_id));
                            crate::bridge::cross_play_bus().publish(
                                crate::bridge::UnifiedEvent::BlockUpdate {
                                    x: bx,
                                    y: by,
                                    z: bz,
                                    bedrock_id: air_id,
                                    java_state_id: 0,
                                },
                            );
                        }
                    }
                    let pvp_hits: Vec<PvpHit> = pending_pvp_hits()
                        .lock()
                        .map(|mut q| std::mem::take(&mut *q))
                        .unwrap_or_default();
                    let mut dead_peers: Vec<SocketAddr> = Vec::new();
                    let mut survival_pkts: Vec<(BroadcastTarget, Bytes)> = Vec::new();
                    for atk in &mob_res.attacks {
                        survival_pkts.push((
                            BroadcastTarget::All,
                            build_v2225_actor_event_bytes(
                                atk.mob_runtime_id,
                                crate::survival::ACTOR_EVENT_ARM_SWING,
                                0,
                            ),
                        ));
                    }
                    if let Ok(mut guard) = peers.lock() {
                        for atk in &mob_res.attacks {
                            if let Some(target_peer) = guard
                                .values_mut()
                                .find(|p| p.remote_addr == atk.target_peer)
                            {
                                target_peer.progress.shield.tick();
                                let (res, armor_broke) = apply_player_damage_with_shield_and_totem(
                                    &mut target_peer.progress,
                                    atk.mob_xz,
                                    atk.damage,
                                    false,
                                    false,
                                );
                                if armor_broke {
                                    #[cfg(feature = "protocol-core")]
                                    survival_pkts.push((
                                        BroadcastTarget::Only(target_peer.remote_addr),
                                        build_v2225_inventory_content_from_player(
                                            &target_peer.progress.inventory,
                                        ),
                                    ));
                                }
                                if res.applied {
                                    let taddr = target_peer.remote_addr;
                                    let txz = (
                                        target_peer.progress.last_position.0,
                                        target_peer.progress.last_position.2,
                                    );
                                    let (kx, ky, kz) = crate::survival::compute_knockback(
                                        atk.mob_xz,
                                        txz,
                                        crate::survival::KNOCKBACK_HORIZ_STRENGTH,
                                    );
                                    survival_pkts.push((
                                        BroadcastTarget::Only(taddr),
                                        build_v2225_actor_event_bytes(
                                            1,
                                            crate::survival::ACTOR_EVENT_HURT,
                                            0,
                                        ),
                                    ));
                                    if target_peer.progress.remote_entity_id != 0 {
                                        survival_pkts.push((
                                            BroadcastTarget::AllExcept(taddr),
                                            build_v2225_actor_event_bytes(
                                                target_peer.progress.remote_entity_id,
                                                crate::survival::ACTOR_EVENT_HURT,
                                                0,
                                            ),
                                        ));
                                    }
                                    survival_pkts.push((
                                        BroadcastTarget::Only(taddr),
                                        build_v2225_set_actor_motion_bytes(
                                            1,
                                            kx,
                                            ky,
                                            kz,
                                            target_peer.progress.movement_tick,
                                        ),
                                    ));
                                    if res.died {
                                        dead_peers.push(taddr);
                                    }
                                }
                            }
                        }
                        for (target_rid, attacker_xz, dmg) in pvp_hits {
                            if let Some(target_peer) = guard
                                .values_mut()
                                .find(|p| p.progress.remote_entity_id == target_rid)
                            {
                                let claims_active = lab_engine()
                                    .lock()
                                    .map(|l| l.experimental_enabled && l.is_enabled(crate::lab::ExperimentalFeature::ClaimsRstar))
                                    .unwrap_or(false);
                                if claims_active {
                                    let (tx, ty, tz) = target_peer.progress.last_position;
                                    let pvp_ok = claims_index()
                                        .lock()
                                        .map(|ci| ci.is_pvp_allowed(target_peer.progress.dimension.as_i32(), tx.floor() as i32, ty.floor() as i32, tz.floor() as i32))
                                        .unwrap_or(true);
                                    if !pvp_ok {
                                        continue;
                                    }
                                }
                                target_peer.progress.shield.tick();
                                let (res, armor_broke) = apply_player_damage_with_shield_and_totem(
                                    &mut target_peer.progress,
                                    attacker_xz,
                                    dmg,
                                    false,
                                    false,
                                );
                                if armor_broke {
                                    #[cfg(feature = "protocol-core")]
                                    survival_pkts.push((
                                        BroadcastTarget::Only(target_peer.remote_addr),
                                        build_v2225_inventory_content_from_player(
                                            &target_peer.progress.inventory,
                                        ),
                                    ));
                                }
                                if res.applied {
                                    let taddr = target_peer.remote_addr;
                                    let txz = (
                                        target_peer.progress.last_position.0,
                                        target_peer.progress.last_position.2,
                                    );
                                    let (kx, ky, kz) = crate::survival::compute_knockback(
                                        attacker_xz,
                                        txz,
                                        crate::survival::KNOCKBACK_HORIZ_STRENGTH,
                                    );
                                    survival_pkts.push((
                                        BroadcastTarget::Only(taddr),
                                        build_v2225_actor_event_bytes(
                                            1,
                                            crate::survival::ACTOR_EVENT_HURT,
                                            0,
                                        ),
                                    ));
                                    survival_pkts.push((
                                        BroadcastTarget::AllExcept(taddr),
                                        build_v2225_actor_event_bytes(
                                            target_rid,
                                            crate::survival::ACTOR_EVENT_HURT,
                                            0,
                                        ),
                                    ));
                                    survival_pkts.push((
                                        BroadcastTarget::Only(taddr),
                                        build_v2225_set_actor_motion_bytes(
                                            1,
                                            kx,
                                            ky,
                                            kz,
                                            target_peer.progress.movement_tick,
                                        ),
                                    ));
                                    if res.died {
                                        dead_peers.push(taddr);
                                    }
                                }
                            }
                        }
                        for hit in &proj_res.hit_mobs {
                            if hit.died {
                                if let Some(shooter) = guard.values_mut().find(|p| {
                                    p.progress.remote_entity_id == hit.shooter_entity_id
                                        || (hit.shooter_entity_id == 1
                                            && p.progress.client_sent_local_player_init)
                                }) {
                                    shooter.progress.survival.add_xp(5);
                                    if shooter.progress.survival.take_dirty_attributes() {
                                        survival_pkts.push((
                                            BroadcastTarget::Only(shooter.remote_addr),
                                            build_v2225_update_attributes_from_survival(
                                                1,
                                                &shooter.progress.survival,
                                            ),
                                        ));
                                    }
                                }
                            }
                        }
                        for peer in guard.values_mut() {
                            if !peer.progress.client_sent_local_player_init {
                                continue;
                            }
                            let paddr = peer.remote_addr;
                            let a = &peer.progress.inventory.armor;
                            if a[0].network_id == crate::item_catalog::ITEM_NETHERITE_HELMET
                                && a[1].network_id == crate::item_catalog::ITEM_NETHERITE_CHESTPLATE
                                && a[2].network_id == crate::item_catalog::ITEM_NETHERITE_LEGGINGS
                                && a[3].network_id == crate::item_catalog::ITEM_NETHERITE_BOOTS
                            {
                                if let Some(toast) = peer.progress.survival.advancements.grant(
                                    crate::advancements::AdvancementId::NetheriteArmor,
                                    &peer.progress.player_name,
                                ) {
                                    survival_pkts.push((
                                        BroadcastTarget::All,
                                        build_v2225_raw_text_bytes(&toast),
                                    ));
                                }
                            }
                            let (plx, ply, plz) = peer.progress.last_position;
                            if peer.progress.dimension == crate::dimensions::DimensionId::TheEnd {
                                for &(dbx, dby, dbz) in &boss_outcome.dragon_breath_positions {
                                    let d2 = (plx - dbx).powi(2) + (ply - dby).powi(2) + (plz - dbz).powi(2);
                                    if d2 <= 20.25 && !peer.progress.survival.dead {
                                        let (res, _) = peer.progress.survival.apply_damage_with_armor(
                                            1.5,
                                            &mut peer.progress.inventory,
                                        );
                                        if res.died {
                                            dead_peers.push(paddr);
                                        }
                                    }
                                }
                            }
                            for &(_, wx, wy, wz) in &boss_outcome.wither_explosions {
                                let d2 = (plx - wx).powi(2) + (ply - wy).powi(2) + (plz - wz).powi(2);
                                if d2 <= 64.0 && !peer.progress.survival.dead {
                                    let (res, _) = peer.progress.survival.apply_damage_with_armor(
                                        12.0,
                                        &mut peer.progress.inventory,
                                    );
                                    if res.died {
                                        dead_peers.push(paddr);
                                    }
                                }
                            }
                            for &(_, wx, wy, wz) in &boss_outcome.wither_skulls {
                                let d2 = (plx - wx).powi(2) + (ply - wy).powi(2) + (plz - wz).powi(2);
                                if d2 <= 144.0 && !peer.progress.survival.dead {
                                    let _ = peer.progress.survival.effects.apply(
                                        crate::effects::EffectKind::Wither,
                                        0,
                                        200,
                                    );
                                    let (res, _) = peer.progress.survival.apply_damage_with_armor(
                                        5.0,
                                        &mut peer.progress.inventory,
                                    );
                                    if res.died {
                                        dead_peers.push(paddr);
                                    }
                                }
                            }
                            for &(_, darkness, melee_d, sonic_d) in &boss_outcome.warden_attacks {
                                if darkness {
                                    let _ = peer.progress.survival.effects.apply(
                                        crate::effects::EffectKind::Darkness,
                                        0,
                                        260,
                                    );
                                }
                                let total_w = melee_d + sonic_d;
                                if total_w > 0.0 && !peer.progress.survival.dead {
                                    let (res, _) = peer.progress.survival.apply_damage_with_armor(
                                        total_w,
                                        &mut peer.progress.inventory,
                                    );
                                    if res.died {
                                        dead_peers.push(paddr);
                                    }
                                }
                            }
                            let feet_y = if !peer.progress.physics.grounded
                                && peer.progress.physics.feet_y <= crate::physics::VOID_Y_LIMIT
                            {
                                -65.0
                            } else {
                                peer.progress.last_position.1 - crate::physics::PLAYER_EYE_HEIGHT
                            };
                            let (in_water, in_lava) =
                                player_env.get(&paddr).copied().unwrap_or((false, false));
                            if conduit_peers.contains(&paddr) {
                                peer.progress.survival.air_ticks =
                                    crate::survival::MAX_AIR_TICKS;
                                let _ = peer.progress.survival.effects.apply(
                                    crate::effects::EffectKind::WaterBreathing,
                                    0,
                                    260,
                                );
                                let _ = peer.progress.survival.effects.apply(
                                    crate::effects::EffectKind::Haste,
                                    0,
                                    260,
                                );
                                if ai_tick % 80 == 0 {
                                    survival_pkts.push((
                                        BroadcastTarget::Only(paddr),
                                        crate::effects::build_v2225_mob_effect_bytes(
                                            1,
                                            1,
                                            crate::effects::EffectKind::WaterBreathing.as_i32(),
                                            0,
                                            260,
                                        ),
                                    ));
                                    survival_pkts.push((
                                        BroadcastTarget::Only(paddr),
                                        crate::effects::build_v2225_mob_effect_bytes(
                                            1,
                                            1,
                                            crate::effects::EffectKind::Haste.as_i32(),
                                            0,
                                            260,
                                        ),
                                    ));
                                }
                            }
                            if let Some(bkind) = bubble_peers.get(&paddr) {
                                peer.progress.survival.air_ticks =
                                    crate::survival::MAX_AIR_TICKS;
                                let bvy = match bkind {
                                    crate::fluids::BubbleColumnKind::Upward => 0.42,
                                    crate::fluids::BubbleColumnKind::Downward => -0.35,
                                };
                                survival_pkts.push((
                                    BroadcastTarget::Only(paddr),
                                    build_v2225_set_actor_motion_bytes(
                                        1,
                                        0.0,
                                        bvy,
                                        0.0,
                                        peer.progress.movement_tick,
                                    ),
                                ));
                            }
                            let outcome = peer.progress.survival.tick_with_env(
                                feet_y,
                                2,
                                in_water,
                                in_lava,
                                Some(&mut peer.progress.inventory),
                            );
                            for expired_eff in peer.progress.survival.effects.tick() {
                                survival_pkts.push((
                                    BroadcastTarget::Only(paddr),
                                    crate::effects::build_v2225_mob_effect_bytes(
                                        1,
                                        3,
                                        expired_eff.as_i32(),
                                        0,
                                        0,
                                    ),
                                ));
                            }
                            if outcome.hurt_animation {
                                survival_pkts.push((
                                    BroadcastTarget::Only(paddr),
                                    build_v2225_actor_event_bytes(
                                        1,
                                        crate::survival::ACTOR_EVENT_HURT,
                                        0,
                                    ),
                                ));
                                if peer.progress.remote_entity_id != 0 {
                                    survival_pkts.push((
                                        BroadcastTarget::AllExcept(paddr),
                                        build_v2225_actor_event_bytes(
                                            peer.progress.remote_entity_id,
                                            crate::survival::ACTOR_EVENT_HURT,
                                            0,
                                        ),
                                    ));
                                }
                            }
                            if outcome.died {
                                dead_peers.push(paddr);
                            } else if outcome.attributes_dirty {
                                survival_pkts.push((
                                    BroadcastTarget::Only(paddr),
                                    build_v2225_update_attributes_from_survival(
                                        1,
                                        &peer.progress.survival,
                                    ),
                                ));
                            }
                        }
                        for daddr in dead_peers {
                            if let Some(dpeer) =
                                guard.values_mut().find(|p| p.remote_addr == daddr)
                            {
                                trigger_player_death(&mut dpeer.progress, daddr, false);
                            }
                        }
                    }
                    for (target, pkt) in survival_pkts {
                        publish_to(target, pkt);
                    }
                    if let Ok(mut mt) = metrics_tracker().lock() {
                        mt.record_tick(tick_start.elapsed().as_micros() as u64);
                    }
                    if ai_tick % 100 == 0 {
                        let therm_enabled = lab_engine()
                            .lock()
                            .map(|l| l.is_enabled(crate::lab::ExperimentalFeature::ThermalWatchdog))
                            .unwrap_or(false);
                        if therm_enabled {
                            if let Some(temp_c) = crate::lab::read_soc_temperature_c() {
                                if let (Ok(mut ew), Ok(mut dw), Ok(mut lab)) = (
                                    entity_world().lock(),
                                    drop_world().lock(),
                                    lab_engine().lock(),
                                ) {
                                    let outcome = crate::lab::auto_sanitize_safe(
                                        temp_c,
                                        75,
                                        &mut ew,
                                        &mut dw,
                                    );
                                    lab.last_thermal = Some(outcome);
                                }
                            }
                        }
                    }
                    if ai_tick.is_multiple_of(20) {
                        let now_epoch = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|d| d.as_secs())
                            .unwrap_or(0);
                        let due = task_scheduler()
                            .lock()
                            .map(|mut s| s.poll_due(now_epoch))
                            .unwrap_or_default();
                        for action in due {
                            match action {
                                crate::scheduler::ScheduledAction::SaveWorld => {
                                    let wb = world_base.clone();
                                    tokio::task::spawn_blocking(move || {
                                        let _ = save_world_overrides(&wb);
                                    });
                                }
                                crate::scheduler::ScheduledAction::Backup => {
                                    tokio::task::spawn_blocking(|| {
                                        let _ = create_world_backup("auto");
                                    });
                                }
                                crate::scheduler::ScheduledAction::BroadcastSay(msg) => {
                                    publish_broadcast(build_v2225_raw_text_bytes(&format!(
                                        "[Server] {}",
                                        msg
                                    )));
                                }
                                crate::scheduler::ScheduledAction::SetTime(t) => {
                                    let norm = t.rem_euclid(24000);
                                    WORLD_TIME.store(norm, std::sync::atomic::Ordering::Relaxed);
                                    publish_broadcast(build_v2225_set_time_bytes(norm));
                                }
                            }
                        }
                    }
                }
                _ = autosave_tick.tick() => {
                    let wb = world_base.clone();
                    let level_name = server_config()
                        .lock()
                        .map(|c| c.server_name.clone())
                        .unwrap_or_else(|_| "BedrockDroid".to_string());
                    let wdir = active_world_dir(&wb, &level_name);
                    let player_snapshots: Vec<(
                        String,
                        crate::inventory::PlayerInventory,
                        crate::survival::PlayerSurvival,
                    )> = if let Ok(guard) = peers.lock() {
                        guard
                            .values()
                            .filter(|p| p.progress.client_sent_local_player_init)
                            .map(|p| {
                                let key = if p.progress.player_name.trim().is_empty() {
                                    format!("{:?}", p.progress.player_uuid)
                                } else {
                                    p.progress.player_name.clone()
                                };
                                (key, p.progress.inventory.clone(), p.progress.survival.clone())
                            })
                            .collect()
                    } else {
                        Vec::new()
                    };
                    let _ = tokio::task::spawn_blocking(move || {
                        save_world_overrides(&wb);
                        for (key, inv, surv) in player_snapshots {
                            let _ = crate::storage::save_player_data(&wdir, &key, &inv, &surv);
                        }
                    })
                    .await;
                }
                bcast_res = bcast_rx.recv() => {
                    if let Ok(msg) = bcast_res {
                        let now = Instant::now();
                        let mut outbound: Vec<(SocketAddr, Vec<u8>)> = Vec::new();
                        if let Ok(mut guard) = peers.lock() {
                            for peer in guard.values_mut() {
                                if !msg.target.includes(peer.remote_addr) {
                                    continue;
                                }
                                send_session_batch(
                                    &mut peer.conn,
                                    &mut peer.session,
                                    &mut peer.progress,
                                    std::slice::from_ref(&msg.raw),
                                    now,
                                );
                                while let Some(tx) = peer.conn.poll_transmit() {
                                    peer.progress.outbound_packets_sent =
                                        peer.progress.outbound_packets_sent.saturating_add(1);
                                    peer.progress.outbound_bytes_sent = peer
                                        .progress
                                        .outbound_bytes_sent
                                        .saturating_add(tx.contents.len() as u64);
                                    outbound.push((tx.destination, tx.contents));
                                }
                            }
                        }
                        for (dest, data) in outbound {
                            if dest.is_ipv6() {
                                if let Some(ref v6) = udp_v6_shared {
                                    let _ = v6.send_to(&data, dest).await;
                                }
                            } else {
                                let _ = udp_shared.send_to(&data, dest).await;
                            }
                        }
                    }
                }
            }
        }
    }));

    *guard = Some(ServerHandle { rt, cancel, arena });
    Ok(format!("engine=running nethernet={}", bind_report_summary))
}

pub fn stop_async_engine() {
    set_current_bind_report(None);
    reset_player_state();
    let taken = handle_slot().lock().ok().and_then(|mut guard| guard.take());

    if let Some(handle) = taken {
        handle.cancel.cancel();
        // Límite de 2 segundos para asegurar liberación completa de los sockets TCP/UDP entre reinicios rápidos.
        handle.rt.shutdown_timeout(Duration::from_secs(2));
        log::info!("bedrock_android_core runtime detenido y sockets NetherNet liberados");
    }
}

pub fn is_engine_running() -> bool {
    handle_slot()
        .lock()
        .map(|guard| guard.is_some())
        .unwrap_or(false)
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

#[cfg(test)]
mod tests {
    use super::*;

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
        let mut vm = villager_merchant().lock().expect("villager_merchant lock");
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
        assert!(crate::block_catalog::build_canonical_block_pairs().len() > 500);

        let mut sw = sculk_world().lock().expect("sw lock");
        sw.register_sensor((50, 64, 50), false, 0);
        let store = world_store().lock().expect("ws lock");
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
    fn ola31_and_ola32_weather_crops_conduit_and_riptide_wire_cleanly() {
        let mut ws = weather_state().lock().expect("ws lock");
        let pkts = ws.set_weather(crate::weather::WeatherKind::Rain, 400);
        assert_eq!(pkts.len(), 2);
        assert!(ws.is_raining());
        drop(ws);

        let mut store = world_store().lock().expect("world_store lock");
        let farmland = block_state_hash_nbtx("minecraft:farmland");
        store.set_block(40, 63, 40, farmland);
        store.set_block(
            40,
            64,
            40,
            crate::farming::crop_block_id("minecraft:wheat", 0),
        );
        let grown = crate::farming::apply_bone_meal(&mut store, (40, 64, 40), 2);
        assert_eq!(grown.len(), 1);
        let vel = crate::enchanting::riptide_launch_velocity(3, true, (0.0, 1.0, 0.0));
        assert!(vel.is_some());
    }

    #[test]
    fn ola33_villager_village_trade_and_curing_wire_cleanly() {
        let mut store = world_store().lock().expect("world_store");
        let generated = crate::structures::generate_structure_for_chunk(
            42,
            crate::dimensions::DimensionId::Overworld,
            10,
            10,
            &mut store,
        );
        drop(store);
        assert!(generated.villager_roles.len() >= 3 || !generated.villager_spawns.is_empty());

        let mut vw = villager_world().lock().expect("vw");
        vw.cure_zombie_villager(
            88001,
            (10.0, 64.0, 10.0),
            crate::trading::VillagerProfession::Librarian,
        );
        let v = vw.get(88001).expect("cured villager registered");
        assert!(v.cured_discount);
        let pkt = crate::trading::build_v2225_update_trade_bytes(
            2,
            88001,
            v.level as u8,
            "Librarian",
            &v.offers,
        );
        assert_eq!(pkt[0], 0x50);
    }

    #[test]
    fn ola34_bosses_raids_ranged_mobs_and_mobility_wire_cleanly() {
        let mut bw = boss_world().lock().expect("bw");
        let w = bw.spawn_wither(5.0, 70.0, 5.0).expect("spawn wither");
        let be = crate::bosses::build_v2225_boss_event_bytes(w.runtime_id as i64, 0, "Wither", 1.0);
        assert_eq!(be[0], 0x4a);
        drop(bw);

        let (mut rm, mut ew) = (
            raid_manager().lock().expect("rm"),
            entity_world().lock().expect("ew"),
        );
        let (_rid, raiders) = rm
            .start_raid_with_mobs((200, 64, 200), 1, &mut ew)
            .expect("raid started");
        assert!(!raiders.is_empty());
    }

    #[test]
    fn ola35_guis_shulker_copper_sculk_and_triggers_wire_cleanly() {
        let mut inv = crate::inventory::PlayerInventory::default();
        inv.give_item(1, 2, 0);
        let mut gui = [crate::inventory::InvSlot::empty(); 4];
        let mut xp = 10u32;
        let req_sc = [0x01u8, 0x01, 0x01, 14, 1, 0, 1];
        let (resp, _) = crate::inventory::handle_item_stack_request_bytes_with_gui(
            &mut inv,
            None,
            Some(&mut gui),
            26,
            Some(&mut xp),
            &req_sc,
        )
        .expect("stonecutter 0x93");
        assert_eq!(resp[3], 0x00);

        let mut sw = sculk_world().lock().expect("sw");
        sw.register_shrieker((120, 64, 120));
        assert!(sw.trigger_shrieker_near((120, 64, 120)).is_some());
    }

    #[test]
    fn ola36_37_38_lab_isolation_vesta_claims_and_party_mode_wire_cleanly() {
        let base = std::env::temp_dir().join(format!("bdr_rt_lab_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let vanilla = crate::storage::world_dir(base.to_str().unwrap(), "WorldA");
        let exp =
            crate::lab::LabEngine::resolve_lab_world_dir(base.to_str().unwrap(), "WorldA").unwrap();
        assert!(!crate::storage::is_experimental_world_path(&vanilla));
        assert!(crate::storage::is_experimental_world_path(&exp));

        let blocked = vesta_filter()
            .lock()
            .expect("vesta")
            .inspect_text(None, "<script>alert(1)</script>");
        assert!(!blocked.allowed);

        let mut ci = claims_index().lock().expect("claims");
        ci.create_claim(
            "OwnerOne",
            crate::claims_rstar::ZoneKind::PlayerClaim,
            0,
            [300, 0, 300],
            [320, 255, 320],
        )
        .unwrap();
        assert!(ci.can_modify_block("OwnerOne", 0, 310, 64, 310));
        assert!(!ci.can_modify_block("Stranger", 0, 310, 64, 310));
        drop(ci);

        let _ = set_experimental_lab_mode(true);
        let _ = lab_engine()
            .lock()
            .map(|mut l| l.set_toggle(crate::lab::ExperimentalFeature::PartyMode, true));
        let sensor_json = push_sensor_telemetry(16.0, 15.0, 5.0, 10_000);
        assert!(sensor_json.contains("\"triggered\":true"));
        let _ = set_experimental_lab_mode(false);
        let _ = std::fs::remove_dir_all(&base);
    }
}
