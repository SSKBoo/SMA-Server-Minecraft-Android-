#![allow(unused_imports)]
use super::*;

pub(crate) static BACKUP_IN_FLIGHT: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

pub(crate) struct BackupInFlightGuard;

impl BackupInFlightGuard {
    pub(crate) fn acquire() -> Option<Self> {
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

pub(crate) fn build_overworld_store() -> crate::world::ChunkStore {
    build_overworld_store_with_blueprint(None, None)
}

pub(crate) fn build_overworld_store_with_blueprint(
    blueprint: Option<&crate::packs::WorldBlueprint>,
    world_seed: Option<i64>,
) -> crate::world::ChunkStore {
    let air = air_block_runtime_id();
    let stone = block_state_hash_nbtx("minecraft:stone");
    let surface = block_state_hash_nbtx("minecraft:dirt");
    let bedrock = block_state_hash_nbtx("minecraft:bedrock");
    let (is_overworld, config_seed) = server_config()
        .lock()
        .map(|c| (c.generator == "overworld", c.level_seed))
        .unwrap_or((false, 12345));
    let seed = if let Some(bp) = blueprint {
        world_seed.or(bp.seed).unwrap_or(config_seed)
    } else {
        config_seed
    };
    let make_overworld_gen = || {
        let lava = crate::redstone::block_state_hash_nbtx_props(
            "minecraft:lava",
            &[crate::redstone::NbtProp::Int("liquid_depth", 0)],
        );
        crate::world::OverworldGenerator::new(seed, air, bedrock, stone, surface)
            .with_lava_aquifer(lava)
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
            .with_marine_blocks(
                block_state_hash_nbtx("minecraft:kelp"),
                block_state_hash_nbtx("minecraft:seagrass"),
                block_state_hash_nbtx("minecraft:sea_pickle"),
                [
                    block_state_hash_nbtx("minecraft:tube_coral_block"),
                    block_state_hash_nbtx("minecraft:brain_coral_block"),
                    block_state_hash_nbtx("minecraft:bubble_coral_block"),
                    block_state_hash_nbtx("minecraft:fire_coral_block"),
                    block_state_hash_nbtx("minecraft:horn_coral_block"),
                ],
                block_state_hash_nbtx("minecraft:sponge"),
                block_state_hash_nbtx("minecraft:packed_ice"),
                block_state_hash_nbtx("minecraft:blue_ice"),
            )
            .with_ola32_blocks(
                block_state_hash_nbtx("minecraft:deepslate"),
                block_state_hash_nbtx("minecraft:copper_ore"),
                block_state_hash_nbtx("minecraft:gold_ore"),
                block_state_hash_nbtx("minecraft:lapis_ore"),
                block_state_hash_nbtx("minecraft:emerald_ore"),
                block_state_hash_nbtx("minecraft:diamond_ore"),
                [
                    block_state_hash_nbtx("minecraft:deepslate_coal_ore"),
                    block_state_hash_nbtx("minecraft:deepslate_iron_ore"),
                    block_state_hash_nbtx("minecraft:deepslate_copper_ore"),
                    block_state_hash_nbtx("minecraft:deepslate_gold_ore"),
                    block_state_hash_nbtx("minecraft:deepslate_redstone_ore"),
                    block_state_hash_nbtx("minecraft:deepslate_lapis_ore"),
                    block_state_hash_nbtx("minecraft:deepslate_emerald_ore"),
                    block_state_hash_nbtx("minecraft:deepslate_diamond_ore"),
                ],
                block_state_hash_nbtx("minecraft:mycelium"),
                block_state_hash_nbtx("minecraft:red_mushroom_block"),
                block_state_hash_nbtx("minecraft:mud"),
                block_state_hash_nbtx("minecraft:moss_block"),
                block_state_hash_nbtx("minecraft:dripstone_block"),
                block_state_hash_nbtx("minecraft:sculk"),
                block_state_hash_nbtx("minecraft:pale_oak_log"),
                block_state_hash_nbtx("minecraft:pale_oak_leaves"),
                block_state_hash_nbtx("minecraft:creaking_heart"),
                block_state_hash_nbtx("minecraft:cherry_log"),
                block_state_hash_nbtx("minecraft:cherry_leaves"),
            )
    };
    let generator: Box<dyn crate::world::WorldGenerator> = if let Some(bp) = blueprint {
        Box::new(make_overworld_gen().with_blueprint(bp))
    } else if is_overworld {
        Box::new(make_overworld_gen())
    } else {
        Box::new(crate::world::FlatSpawnGenerator::new(air, stone, surface))
    };
    crate::world::ChunkStore::new(air, generator)
}

pub(crate) fn build_nether_store() -> crate::world::ChunkStore {
    build_nether_store_with_blueprint(None, None)
}

pub(crate) fn build_nether_store_with_blueprint(
    blueprint: Option<&crate::packs::NetherBlueprint>,
    world_seed: Option<i64>,
) -> crate::world::ChunkStore {
    let air = air_block_runtime_id();
    let bedrock = block_state_hash_nbtx("minecraft:bedrock");
    let netherrack = block_state_hash_nbtx("minecraft:netherrack");
    let lava = crate::redstone::block_state_hash_nbtx_props(
        "minecraft:lava",
        &[crate::redstone::NbtProp::Int("liquid_depth", 0)],
    );
    let quartz = block_state_hash_nbtx("minecraft:nether_quartz_ore");
    let config_seed = server_config()
        .lock()
        .map(|c| c.level_seed)
        .unwrap_or(12345);
    let seed = world_seed.unwrap_or(config_seed);
    let mut gen =
        crate::dimensions::NetherGenerator::new(seed, air, bedrock, netherrack, lava, quartz);
    if let Some(bp) = blueprint {
        gen = gen.with_blueprint(bp);
    }
    crate::world::ChunkStore::new(air, Box::new(gen))
}

pub(crate) fn build_end_store() -> crate::world::ChunkStore {
    build_end_store_with_blueprint(None)
}

pub(crate) fn build_end_store_with_blueprint(
    blueprint: Option<&crate::packs::TheEndBlueprint>,
) -> crate::world::ChunkStore {
    let air = air_block_runtime_id();
    let end_stone = block_state_hash_nbtx("minecraft:end_stone");
    let obsidian = block_state_hash_nbtx("minecraft:obsidian");
    let mut gen = crate::dimensions::TheEndGenerator::new(air, end_stone, obsidian);
    if let Some(bp) = blueprint {
        gen = gen.with_blueprint(bp);
    }
    crate::world::ChunkStore::new(air, Box::new(gen))
}

pub fn world_store() -> &'static Mutex<crate::world::ChunkStore> {
    WORLD_STORE.get_or_init(|| Mutex::new(build_overworld_store()))
}

pub fn nether_store() -> &'static Mutex<crate::world::ChunkStore> {
    NETHER_STORE.get_or_init(|| Mutex::new(build_nether_store()))
}

pub fn end_store() -> &'static Mutex<crate::world::ChunkStore> {
    END_STORE.get_or_init(|| Mutex::new(build_end_store()))
}

/// D-01: superficie real de `(0,0)` para un blueprint dado (sin generar chunks).
pub(crate) fn surface_y_for_blueprint(
    bp: Option<&crate::packs::WorldBlueprint>,
    seed: Option<i64>,
) -> i32 {
    build_overworld_store_with_blueprint(bp, seed).spawn_surface_y(0, 0)
}

/// D-01: altura de pies del spawn del mundo activo (`LevelDat.spawn_y`).
pub(crate) fn current_world_spawn_y() -> i32 {
    let world_base = current_world_base();
    if world_base.trim().is_empty() {
        return 64;
    }
    let wid = active_world_id_for_runtime();
    let wdir = crate::storage::world_dir(&world_base, &wid);
    if let Some(dat) = crate::storage::load_level_dat(&wdir) {
        return dat.spawn_y;
    }
    let bp = frozen_blueprint_for_world(&wdir);
    build_overworld_store_with_blueprint(bp.as_ref(), None).spawn_surface_y(0, 0) + 1
}

/// D-03: blueprint equivalente al generador plano historico (stone -64..62, dirt en 63).
fn legacy_flat_blueprint() -> crate::packs::WorldBlueprint {
    let mut layers = vec!["minecraft:stone".to_string(); 127];
    layers.push("minecraft:dirt".to_string());
    crate::packs::WorldBlueprint {
        id: "legacy_flat".to_string(),
        name: "Legacy Flat (auto)".to_string(),
        terrain: crate::packs::TerrainBlueprint {
            preset: crate::packs::WorldPreset::Superflat,
            sea_level: 0,
            base_height: 4,
            height_scale: 0.0,
            caves_enabled: false,
            aquifers_enabled: false,
            tree_chance: 0.0,
            bedrock_floor_y: -64,
            flat_layers: Some(layers),
            ..Default::default()
        },
        ..Default::default()
    }
}

/// D-03: congela el blueprint por defecto de un mundo creado antes del freeze.
/// Si el archivo existe (aunque sea inválido) no se sobrescribe: solo se reporta.
pub(crate) fn frozen_blueprint_for_world(
    world_dir: &std::path::Path,
) -> Option<crate::packs::WorldBlueprint> {
    let path = world_dir.join(crate::storage::WORLD_BLUEPRINT_FILENAME);
    if path.exists() {
        return crate::storage::load_world_blueprint(world_dir);
    }
    if !world_dir.is_dir() {
        return None;
    }
    // Los mundos legacy no guardaban su generador; se usa el global como aproximacion.
    let generator = server_config()
        .lock()
        .map(|c| c.generator.clone())
        .unwrap_or_default();
    let mut bp = if generator == "flat" {
        legacy_flat_blueprint()
    } else {
        crate::packs::WorldBlueprint::default()
    };
    if let Some(dat) = crate::storage::load_level_dat(world_dir) {
        bp.seed = Some(dat.random_seed);
    }
    match crate::storage::save_world_blueprint(world_dir, &bp) {
        Ok(()) => {
            log::info!(
                "[WorldBlueprint] Mundo previo sin freeze: congelado blueprint por defecto '{}' (preset={:?}) en {}",
                bp.id,
                bp.terrain.preset,
                path.display()
            );
            Some(bp)
        }
        Err(err) => {
            log::warn!(
                "[WorldBlueprint] No se pudo congelar blueprint por defecto en {}: {}",
                path.display(),
                err
            );
            None
        }
    }
}

/// Reconstruye los stores de Overworld/Nether/End en RAM sin reiniciar el proceso (GAP-04).
pub fn reload_world_stores(world_base: &str) {
    let (frozen_bp, world_seed, active_id) = if !world_base.trim().is_empty() {
        let fallback = server_config()
            .lock()
            .map(|c| c.server_name.clone())
            .unwrap_or_else(|_| "BedrockDroid".to_string());
        let wid = crate::storage::active_world_id(world_base, &fallback);
        let wdir = crate::storage::world_dir(world_base, &wid);
        let bp = frozen_blueprint_for_world(&wdir);
        let seed = crate::storage::load_level_dat(&wdir).map(|d| d.random_seed);
        (bp, seed, Some(wid))
    } else {
        (None, None, None)
    };
    if let (Some(ref wid), Some(ref bp)) = (&active_id, &frozen_bp) {
        log::info!(
            "[WorldBlueprint] Mundo '{}' usando blueprint congelado '{}' (preset={:?})",
            wid,
            bp.id,
            bp.terrain.preset
        );
    }
    let new_ow = build_overworld_store_with_blueprint(frozen_bp.as_ref(), world_seed);
    let new_ne = build_nether_store_with_blueprint(
        frozen_bp.as_ref().and_then(|b| b.nether.as_ref()),
        if frozen_bp.is_some() {
            world_seed
        } else {
            None
        },
    );
    let new_ed =
        build_end_store_with_blueprint(frozen_bp.as_ref().and_then(|b| b.the_end.as_ref()));
    if let Ok(mut ow) = world_store().lock() {
        *ow = new_ow;
    }
    if let Ok(mut ne) = nether_store().lock() {
        *ne = new_ne;
    }
    if let Ok(mut ed) = end_store().lock() {
        *ed = new_ed;
    }
    dimension_shards().for_each_ordered(|shard| {
        if let Ok(mut cache) = shard.chunk_cache.lock() {
            cache.clear();
        }
        if let Ok(mut le) = shard.lighting.lock() {
            le.clear();
        }
    });
    if let Ok(mut cache) = chunk_payload_cache().lock() {
        cache.clear();
    }
    if !world_base.trim().is_empty() {
        let _ = load_world_overrides(world_base);
    }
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

/// Shard de estado mutable aislado por dimensión (Overworld / Nether / End) sin contención cruzada.
pub struct DimensionShard {
    pub dimension: crate::dimensions::DimensionId,
    pub chunk_cache: Mutex<crate::world::ChunkPayloadCache>,
    pub redstone: Mutex<crate::redstone::RedstoneEngine>,
    pub fluids: Mutex<crate::fluids::FluidEngine>,
    pub lighting: Mutex<crate::lighting::LightEngine>,
    pub sculk: Mutex<crate::copper_sculk::SculkWorld>,
    pub containers: Mutex<crate::containers::ContainerStore>,
    pub entities: Mutex<crate::entities::EntityWorld>,
    pub drops: Mutex<crate::drops::DropWorld>,
    pub vehicles: Mutex<crate::vehicles::VehicleWorld>,
    pub command_blocks: Mutex<crate::command_blocks::CommandBlockWorld>,
}

impl DimensionShard {
    pub fn new(
        dimension: crate::dimensions::DimensionId,
        tier: crate::config::HardwareTier,
    ) -> Self {
        Self {
            dimension,
            chunk_cache: Mutex::new(crate::world::ChunkPayloadCache::for_tier(tier)),
            redstone: Mutex::new(crate::redstone::RedstoneEngine::new()),
            fluids: Mutex::new(crate::fluids::FluidEngine::new()),
            lighting: Mutex::new(crate::lighting::LightEngine::new()),
            sculk: Mutex::new(crate::copper_sculk::SculkWorld::new()),
            containers: Mutex::new(crate::containers::ContainerStore::new()),
            entities: Mutex::new(crate::entities::EntityWorld::new()),
            drops: Mutex::new(crate::drops::DropWorld::new()),
            vehicles: Mutex::new(crate::vehicles::VehicleWorld::new()),
            command_blocks: Mutex::new(crate::command_blocks::CommandBlockWorld::default()),
        }
    }
}

/// Contenedor canónico de shards por dimensión con orden de bloqueo estricto `Overworld(0) -> Nether(1) -> TheEnd(2)`.
pub struct DimensionShards {
    pub overworld: DimensionShard,
    pub nether: DimensionShard,
    pub the_end: DimensionShard,
}

impl DimensionShards {
    pub fn new(tier: crate::config::HardwareTier) -> Self {
        Self {
            overworld: DimensionShard::new(crate::dimensions::DimensionId::Overworld, tier),
            nether: DimensionShard::new(crate::dimensions::DimensionId::Nether, tier),
            the_end: DimensionShard::new(crate::dimensions::DimensionId::TheEnd, tier),
        }
    }

    pub fn shard(&self, dim: crate::dimensions::DimensionId) -> &DimensionShard {
        match dim {
            crate::dimensions::DimensionId::Overworld => &self.overworld,
            crate::dimensions::DimensionId::Nether => &self.nether,
            crate::dimensions::DimensionId::TheEnd => &self.the_end,
        }
    }

    pub fn for_each_ordered<F: FnMut(&DimensionShard)>(&self, mut f: F) {
        f(&self.overworld);
        f(&self.nether);
        f(&self.the_end);
    }

    /// Orden determinista Overworld -> Nether -> End para operaciones de portal que toquen 2 dimensiones (0 deadlocks AB-BA).
    pub fn with_two_ordered<R, F>(
        &self,
        a: crate::dimensions::DimensionId,
        b: crate::dimensions::DimensionId,
        f: F,
    ) -> R
    where
        F: FnOnce(&DimensionShard, &DimensionShard) -> R,
    {
        if a.as_i32() <= b.as_i32() {
            f(self.shard(a), self.shard(b))
        } else {
            f(self.shard(b), self.shard(a))
        }
    }
}

pub(crate) static DIMENSION_SHARDS: OnceLock<DimensionShards> = OnceLock::new();

pub fn dimension_shards() -> &'static DimensionShards {
    DIMENSION_SHARDS.get_or_init(|| DimensionShards::new(current_hardware_profile().effective_tier))
}

pub fn chunk_payload_cache() -> &'static Mutex<crate::world::ChunkPayloadCache> {
    CHUNK_PAYLOAD_CACHE.get_or_init(|| {
        let tier = current_hardware_profile().effective_tier;
        Mutex::new(crate::world::ChunkPayloadCache::for_tier(tier))
    })
}

pub fn ticking_areas() -> &'static Mutex<crate::world::TickingAreaManager> {
    TICKING_AREAS.get_or_init(|| {
        let tier = current_hardware_profile().effective_tier;
        Mutex::new(crate::world::TickingAreaManager::for_tier(tier))
    })
}

pub fn invalidate_chunk_cache_block(dim_id: i32, bx: i32, bz: i32) {
    if let Ok(mut cache) = chunk_payload_cache().lock() {
        cache.invalidate_block(dim_id, bx, bz);
    }
}

/// Precalienta el anillo 3×3 alrededor de `(center_x, center_z)` en `ChunkPayloadCache`.
pub fn prewarm_spawn_ring(
    dim: crate::dimensions::DimensionId,
    center_x: i32,
    center_z: i32,
) -> usize {
    let coords = crate::portals::prewarm_portal_ring_coords(center_x, center_z);
    for &(cx, cz) in &coords {
        ensure_chunk_structures_generated(dim, cx, cz);
    }
    let snaps: Vec<(i32, i32, crate::world::ChunkBuildSnapshot)> =
        if let Ok(store) = store_for_dimension(dim).lock() {
            coords
                .iter()
                .map(|&(cx, cz)| (cx, cz, store.snapshot_chunk_build(cx, cz)))
                .collect()
        } else {
            return 0;
        };
    let dim_id = dim.as_i32();
    let payloads: Vec<(i32, i32, Vec<u8>)> = snaps
        .into_iter()
        .map(|(cx, cz, snap)| {
            (
                cx,
                cz,
                snap.build_chunk_payload_for_dim(DEFAULT_SPAWN_BIOME_ID, dim_id),
            )
        })
        .collect();
    let count = payloads.len();
    if let Ok(mut cache) = chunk_payload_cache().lock() {
        for (cx, cz, bytes) in payloads {
            cache.insert(
                dim_id,
                cx,
                cz,
                crate::world::ChunkCacheFormat::Bedrock,
                bytes,
            );
        }
    }
    count
}

pub(crate) static GENERATED_STRUCTURE_CHUNKS: OnceLock<
    Mutex<std::collections::HashSet<(i32, i32, i32)>>,
> = OnceLock::new();
pub(crate) static END_PORTAL_EYES: OnceLock<Mutex<std::collections::HashSet<(i32, i32, i32)>>> =
    OnceLock::new();

pub(crate) fn ensure_chunk_structures_generated(
    dim: crate::dimensions::DimensionId,
    cx: i32,
    cz: i32,
) {
    let key = (dim.as_i32(), cx, cz);
    let should_gen = GENERATED_STRUCTURE_CHUNKS
        .get_or_init(|| Mutex::new(std::collections::HashSet::new()))
        .lock()
        .map(|mut set| set.insert(key))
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
                let slots = cs.chest_mut_in_dim(dim, cpos);
                for (i, item) in items.into_iter().take(slots.len()).enumerate() {
                    slots[i] = item;
                }
            }
        }
    }
    if !generated.villager_spawns.is_empty() || !generated.mob_spawns.is_empty() {
        if let Ok(mut ew) = entity_world().lock() {
            for (vx, vy, vz) in generated.villager_spawns {
                let _ = ew.spawn_mob("minecraft:villager", vx, vy, vz);
            }
            for (kind, mx, my, mz) in generated.mob_spawns {
                let _ = ew.spawn_mob(kind, mx, my, mz);
            }
        }
    }
}

/// Identidad del servidor persistida en PKCS#8 para que los clientes no vuelvan
/// a pedir confianza (NetherNet pinnea la clave entre reinicios).
pub(crate) fn host_key_path(base: &str) -> PathBuf {
    PathBuf::from(base).join("host_key.pk8")
}

pub(crate) fn save_peer_progress_to_disk(progress: &SessionProgress) {
    if !progress.client_sent_local_player_init {
        return;
    }
    let wb = current_world_base();
    if wb.trim().is_empty() {
        return;
    }
    let fallback_name = server_config()
        .lock()
        .map(|c| c.server_name.clone())
        .unwrap_or_else(|_| "BedrockDroid".to_string());
    let world_id = crate::storage::active_world_id(&wb, &fallback_name);
    let wdir = crate::storage::world_dir(&wb, &world_id);
    let key = if progress.player_name.trim().is_empty() {
        format!("{:?}", progress.player_uuid)
    } else {
        progress.player_name.clone()
    };
    let mut surv = progress.survival.clone();
    surv.dimension = progress.dimension.as_i32();
    let _ = crate::storage::save_player_data_full(
        &wdir,
        &key,
        &progress.inventory,
        &surv,
        Some(progress.last_position),
        progress.game_mode as u8,
    );
}

pub(crate) fn load_or_create_host_key(base: &str) -> SigningKey {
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

pub(crate) fn world_overrides_path(base: &str) -> PathBuf {
    PathBuf::from(base).join("world").join("overrides.txt")
}

pub(crate) static LAST_BOOT_LOADED_WORLD: OnceLock<Mutex<Option<(String, Instant)>>> =
    OnceLock::new();

pub(crate) fn last_boot_loaded_world() -> &'static Mutex<Option<(String, Instant)>> {
    LAST_BOOT_LOADED_WORLD.get_or_init(|| Mutex::new(None))
}

pub(crate) fn load_world_overrides_if_stale(base: &str) -> usize {
    let fallback_name = server_config()
        .lock()
        .map(|c| c.server_name.clone())
        .unwrap_or_else(|_| "BedrockDroid".to_string());
    let world_id = crate::storage::active_world_id(base, &fallback_name);
    let wdir_str = crate::storage::world_dir(base, &world_id)
        .to_string_lossy()
        .to_string();
    let skip = last_boot_loaded_world()
        .lock()
        .ok()
        .and_then(|g| g.clone())
        .is_some_and(|(prev_dir, at)| {
            prev_dir == wdir_str && at.elapsed() < Duration::from_secs(5)
        });
    if skip {
        log::info!(
            "[Bedrock World] Omitiendo recarga duplicada en arranque ({})",
            wdir_str
        );
        return 0;
    }
    load_world_overrides(base)
}

pub(crate) fn load_world_overrides(base: &str) -> usize {
    let fallback_name = server_config()
        .lock()
        .map(|c| c.server_name.clone())
        .unwrap_or_else(|_| "BedrockDroid".to_string());
    let world_id = crate::storage::active_world_id(base, &fallback_name);
    let wdir = crate::storage::ensure_hermetic_world_bundle(base, &world_id)
        .unwrap_or_else(|_| crate::storage::world_dir(base, &world_id));
    if let Ok(mut reg) = pack_registry().lock() {
        let world_packs = wdir.join("packs");
        *reg = if world_packs.exists() {
            crate::packs::PackRegistry::scan(&wdir)
        } else {
            crate::packs::PackRegistry::scan(std::path::Path::new(base))
        };
    }
    if let Ok(mut gen_set) = GENERATED_STRUCTURE_CHUNKS
        .get_or_init(|| Mutex::new(std::collections::HashSet::new()))
        .lock()
    {
        *gen_set = crate::storage::load_generated_structures(&wdir);
    }
    let ldb = crate::leveldb_store::LevelDbStore::open(&wdir.join("db")).ok();
    let mut ldb_blocks = 0usize;
    if let Some(ref db) = ldb {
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
            ldb_blocks = db.load_into_dimensions(&mut tmp_ds);
            *ow = tmp_ds.overworld;
            *ne = tmp_ds.nether;
            *ed = tmp_ds.the_end;
        }
    }
    let ldb_containers = if let Ok(mut cs) = container_store().lock() {
        crate::storage::load_containers_with_leveldb_fallback(&wdir, ldb.as_ref(), &mut cs)
    } else {
        0
    };
    if let Some(dat) = crate::storage::load_level_dat(&wdir) {
        WORLD_TIME.store(
            dat.time.rem_euclid(24000) as i32,
            std::sync::atomic::Ordering::Relaxed,
        );
    }
    let mut legacy_count = 0usize;
    if ldb_blocks == 0 {
        legacy_count = if let Ok(mut store) = world_store().lock() {
            crate::storage::load_overrides(&wdir, &mut store)
        } else {
            0
        };
        if legacy_count == 0 {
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
                                legacy_count += 1;
                            }
                        }
                    }
                }
            }
        }
    }
    if let Ok(mut last) = last_boot_loaded_world().lock() {
        *last = Some((wdir.to_string_lossy().to_string(), Instant::now()));
    }
    log::info!(
        "[Bedrock World] Cargados {} bloques LevelDB + {} contenedores LevelDB (overrides legacy={}) desde {}",
        ldb_blocks,
        ldb_containers,
        legacy_count,
        wdir.display()
    );
    ldb_blocks.max(legacy_count)
}

pub(crate) fn save_world_overrides(base: &str) -> usize {
    let (fallback_name, seed) = server_config()
        .lock()
        .map(|c| (c.server_name.clone(), c.level_seed))
        .unwrap_or_else(|_| ("BedrockDroid".to_string(), 12345));
    let world_id = crate::storage::active_world_id(base, &fallback_name);
    let wdir = crate::storage::ensure_hermetic_world_bundle(base, &world_id)
        .unwrap_or_else(|_| crate::storage::world_dir(base, &world_id));
    let level_name = crate::storage::load_level_dat(&wdir)
        .map(|d| d.level_name)
        .unwrap_or(fallback_name);
    if let Ok(gen_set) = GENERATED_STRUCTURE_CHUNKS
        .get_or_init(|| Mutex::new(std::collections::HashSet::new()))
        .lock()
    {
        let _ = crate::storage::save_generated_structures(&wdir, &gen_set);
    }
    let dat = crate::storage::LevelDat {
        level_name,
        random_seed: seed,
        time: i64::from(WORLD_TIME.load(std::sync::atomic::Ordering::Relaxed)),
        ..Default::default()
    };
    let _ = crate::storage::save_level_dat(&wdir, &dat);
    let primary_res = if let Ok(store) = world_store().lock() {
        Some(crate::storage::save_overrides_atomic(&wdir, &store))
    } else {
        None
    };
    if let Some(res) = primary_res {
        match res {
            Ok(saved_n) => log::info!(
                "[Bedrock World] Guardados {} overrides en {}",
                saved_n,
                wdir.display()
            ),
            Err(e) => log::warn!(
                "[Bedrock World] Error guardando overrides en {}: {}",
                wdir.display(),
                e
            ),
        }
    }
    if let Ok(mut db) = crate::leveldb_store::LevelDbStore::open(&wdir.join("db")) {
        if let Ok(ow) = world_store().lock() {
            db.save_dimension_overrides(crate::dimensions::DimensionId::Overworld, &ow);
        }
        if let Ok(ne) = nether_store().lock() {
            db.save_dimension_overrides(crate::dimensions::DimensionId::Nether, &ne);
        }
        if let Ok(ed) = end_store().lock() {
            db.save_dimension_overrides(crate::dimensions::DimensionId::TheEnd, &ed);
        }
        if let Ok(cs) = container_store().lock() {
            let _ = crate::storage::save_containers_to_leveldb(&mut db, &cs);
        }
        let _ = db.flush();
    }

    let path = world_overrides_path(base);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut text = String::new();
    let mut count = 0usize;
    if let Ok(store) = world_store().lock() {
        for ((x, y, z), id) in store.overrides_map().iter() {
            text.push_str(&format!("{},{},{},{}\n", x, y, z, id));
            count += 1;
        }
    }
    let tmp_path = path.with_extension("txt.tmp");
    let write_res = (|| -> std::io::Result<()> {
        use std::io::Write;
        let mut f = std::fs::File::create(&tmp_path)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
        std::fs::rename(&tmp_path, &path)?;
        Ok(())
    })();
    if let Err(e) = write_res {
        let _ = std::fs::remove_file(&tmp_path);
        log::warn!(
            "[Bedrock World] Error guardando espejo legado {}: {}",
            path.display(),
            e
        );
    }
    if let Ok(cs) = container_store().lock() {
        if let Err(e) = cs.save_to_world_dir(&wdir) {
            log::warn!("[Bedrock World] Error guardando containers.json: {}", e);
        }
    }
    count
}

pub fn list_worlds_json(world_base: &str) -> String {
    let fallback = server_config()
        .lock()
        .map(|c| c.server_name.clone())
        .unwrap_or_else(|_| "BedrockDroid".to_string());
    let base = if world_base.trim().is_empty() {
        current_world_base()
    } else {
        world_base.to_string()
    };
    let worlds = crate::storage::list_worlds(&base, &fallback);
    serde_json::to_string(&worlds).unwrap_or_else(|_| "[]".to_string())
}

pub fn create_world_json(world_base: &str, name: &str, seed: i64, game_type: i32) -> String {
    let base = if world_base.trim().is_empty() {
        current_world_base()
    } else {
        world_base.to_string()
    };
    match crate::storage::create_world_bundle(&base, name, seed, game_type) {
        Ok(meta) => serde_json::to_string(&meta).unwrap_or_else(|_| "{}".to_string()),
        Err(e) => serde_json::json!({ "error": e.to_string() }).to_string(),
    }
}

pub fn select_active_world(world_base: &str, world_id: &str) -> String {
    let base = if world_base.trim().is_empty() {
        current_world_base()
    } else {
        world_base.to_string()
    };
    match crate::storage::set_active_world_id(&base, world_id) {
        Ok(id) => {
            // Entrada de usuario: limpiar avisos previos antes de releer el mundo.
            crate::storage::clear_blueprint_parse_warning();
            reload_world_stores(&base);
            serde_json::json!({ "ok": true, "active_world_id": id }).to_string()
        }
        Err(e) => serde_json::json!({ "ok": false, "error": e.to_string() }).to_string(),
    }
}

pub fn get_server_config_json(world_base: &str) -> String {
    let base = if world_base.trim().is_empty() {
        current_world_base()
    } else {
        world_base.to_string()
    };
    crate::config::get_server_config_json(&base)
}

pub fn update_server_config_json(world_base: &str, config_json: &str) -> String {
    let base = if world_base.trim().is_empty() {
        current_world_base()
    } else {
        world_base.to_string()
    };
    match crate::config::update_server_config_json(&base, config_json) {
        Ok(new_cfg) => {
            let mut need_world_reload = true;
            if let Ok(mut g) = server_config().lock() {
                need_world_reload =
                    g.generator != new_cfg.generator || g.level_seed != new_cfg.level_seed;
                *g = new_cfg.clone();
            }
            if need_world_reload {
                reload_world_stores(&base);
            }
            serde_json::json!({ "ok": true, "config": new_cfg }).to_string()
        }
        Err(err) => serde_json::json!({ "ok": false, "error": err }).to_string(),
    }
}

pub fn inspect_bdpack_plan_json(src_path: &str) -> String {
    let ins = crate::bdpack::inspect_bdpack_plan(std::path::Path::new(src_path.trim()));
    serde_json::to_string(&ins).unwrap_or_else(|_| "{}".to_string())
}

pub fn import_and_activate_bdpack_json(
    src_path: &str,
    engine_dir: &str,
    auto_activate: bool,
) -> String {
    let base = if engine_dir.trim().is_empty() {
        current_world_base()
    } else {
        engine_dir.trim().to_string()
    };
    match crate::bdpack::import_and_activate_bdpack(
        std::path::Path::new(src_path.trim()),
        std::path::Path::new(&base),
        auto_activate,
    ) {
        Ok(info) => serde_json::json!({ "ok": true, "pack": info }).to_string(),
        Err(err) => serde_json::json!({ "ok": false, "error": err }).to_string(),
    }
}

pub fn list_installed_bdpacks_json(engine_dir: &str) -> String {
    let base = if engine_dir.trim().is_empty() {
        current_world_base()
    } else {
        engine_dir.trim().to_string()
    };
    let list = crate::bdpack::list_installed_bdpacks(std::path::Path::new(&base));
    serde_json::to_string(&list).unwrap_or_else(|_| "[]".to_string())
}

pub fn set_bdpack_active(engine_dir: &str, pack_id: &str, active: bool) -> bool {
    let base = if engine_dir.trim().is_empty() {
        current_world_base()
    } else {
        engine_dir.trim().to_string()
    };
    crate::bdpack::set_bdpack_active(std::path::Path::new(&base), pack_id, active).unwrap_or(false)
}

pub fn inspect_mcworld_plan_json(src_path: &str, world_base: &str, override_name: &str) -> String {
    let base = if world_base.trim().is_empty() {
        current_world_base()
    } else {
        world_base.to_string()
    };
    let worlds_root = PathBuf::from(&base).join("worlds");
    let ov = if override_name.trim().is_empty() {
        None
    } else {
        Some(override_name.trim())
    };
    match crate::leveldb_store::inspect_mcworld_plan(
        std::path::Path::new(src_path),
        &worlds_root,
        ov,
    ) {
        Ok(plan) => serde_json::to_string(&plan).unwrap_or_else(|_| "{}".to_string()),
        Err(err) => serde_json::json!({
            "valid": false,
            "world_name": "",
            "target_world_id": "",
            "chunks_detected": 0,
            "size_bytes": 0,
            "entry_count": 0,
            "warnings": [err],
            "backup_required": false
        })
        .to_string(),
    }
}

pub fn apply_mcworld_import_json(
    src_path: &str,
    world_base: &str,
    override_name: &str,
    confirmed: bool,
) -> String {
    let base = if world_base.trim().is_empty() {
        current_world_base()
    } else {
        world_base.to_string()
    };
    let ov = if override_name.trim().is_empty() {
        None
    } else {
        Some(override_name.trim())
    };
    match crate::leveldb_store::apply_mcworld_import(
        std::path::Path::new(src_path),
        &base,
        ov,
        confirmed,
    ) {
        Ok(plan) => serde_json::json!({ "ok": true, "plan": plan }).to_string(),
        Err(err) => serde_json::json!({ "ok": false, "error": err }).to_string(),
    }
}

pub fn list_world_packs_json(world_base: &str) -> String {
    let base = if world_base.trim().is_empty() {
        current_world_base()
    } else {
        world_base.to_string()
    };
    let fallback = server_config()
        .lock()
        .map(|c| c.server_name.clone())
        .unwrap_or_else(|_| "BedrockDroid".to_string());
    let wid = crate::storage::active_world_id(&base, &fallback);
    let wdir = crate::storage::world_dir(&base, &wid);
    let packs_dir = wdir.join("packs");
    let reg = if packs_dir.exists() {
        crate::packs::PackRegistry::scan(&wdir)
    } else {
        crate::packs::PackRegistry::scan(std::path::Path::new(&base))
    };
    let disabled: std::collections::HashSet<String> =
        std::fs::read_to_string(wdir.join("disabled_packs.txt"))
            .map(|t| t.lines().map(|l| l.trim().to_string()).collect())
            .unwrap_or_default();
    let items: Vec<serde_json::Value> = reg
        .packs
        .iter()
        .map(|p| {
            serde_json::json!({
                "uuid": p.uuid,
                "name": p.name,
                "kind": format!("{:?}", p.kind),
                "size_bytes": p.data.len(),
                "enabled": !disabled.contains(&p.uuid),
            })
        })
        .collect();
    serde_json::to_string(&items).unwrap_or_else(|_| "[]".to_string())
}

pub fn toggle_world_pack(world_base: &str, pack_uuid: &str, enabled: bool) -> bool {
    let base = if world_base.trim().is_empty() {
        current_world_base()
    } else {
        world_base.to_string()
    };
    let fallback = server_config()
        .lock()
        .map(|c| c.server_name.clone())
        .unwrap_or_else(|_| "BedrockDroid".to_string());
    let wid = crate::storage::active_world_id(&base, &fallback);
    let wdir = crate::storage::world_dir(&base, &wid);
    let path = wdir.join("disabled_packs.txt");
    let mut disabled: std::collections::BTreeSet<String> = std::fs::read_to_string(&path)
        .map(|t| {
            t.lines()
                .map(|l| l.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();
    if enabled {
        disabled.remove(pack_uuid.trim());
    } else if !pack_uuid.trim().is_empty() {
        disabled.insert(pack_uuid.trim().to_string());
    }
    let body: String = disabled.into_iter().map(|s| format!("{}\n", s)).collect();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(&path, body.as_bytes()).is_ok()
}

pub fn get_ops_json(world_base: &str) -> String {
    let base = if world_base.trim().is_empty() {
        current_world_base()
    } else {
        world_base.to_string()
    };
    let ops = crate::config::OpList::load(&base);
    let list: Vec<serde_json::Value> = ops
        .entries()
        .iter()
        .map(|(name, &level)| serde_json::json!({ "name": name, "level": level }))
        .collect();
    serde_json::to_string(&list).unwrap_or_else(|_| "[]".to_string())
}

pub fn set_op_level(world_base: &str, player_name: &str, level: u8) -> bool {
    let base = if world_base.trim().is_empty() {
        current_world_base()
    } else {
        world_base.to_string()
    };
    let mut ops = crate::config::OpList::load(&base);
    ops.set_op(player_name, level);
    ops.save(&base).is_ok()
}

pub fn list_online_players_json() -> String {
    let list: Vec<serde_json::Value> = spawned_players()
        .lock()
        .map(|m| {
            m.values()
                .map(|p| {
                    serde_json::json!({
                        "entity_id": p.entity_id,
                        "name": p.name,
                        "x": p.x,
                        "y": p.y,
                        "z": p.z,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    serde_json::to_string(&list).unwrap_or_else(|_| "[]".to_string())
}

pub fn get_experimental_packs_json(world_id: &str) -> String {
    let wb = current_world_base();
    let hw = current_hardware_profile();
    let Ok(mut lab) = experimental_lab().lock() else {
        return "[]".to_string();
    };
    if lab.ensure_or_create_exp_dir(&wb, world_id).is_err() {
        return "[]".to_string();
    }
    let items = lab.creative_packs.descriptors(hw.effective_tier);
    serde_json::to_string(&items).unwrap_or_else(|_| "[]".to_string())
}

pub fn set_experimental_pack_enabled(world_id: &str, pack_id: &str, enabled: bool) -> bool {
    let wb = current_world_base();
    let Ok(mut lab) = experimental_lab().lock() else {
        return false;
    };
    let Ok(dir) = lab.ensure_or_create_exp_dir(&wb, world_id) else {
        return false;
    };
    if !lab.creative_packs.set_enabled(pack_id, enabled) {
        return false;
    }
    lab.creative_packs.save_to_world_dir(&dir).is_ok()
}

pub fn get_optional_asset_catalog_json(world_id: &str) -> String {
    let wb = current_world_base();
    let Ok(mut lab) = experimental_lab().lock() else {
        return "[]".to_string();
    };
    let Ok(dir) = lab.ensure_or_create_exp_dir(&wb, world_id) else {
        return "[]".to_string();
    };
    let items = crate::experimental::asset_catalog::list_catalog_for_world(&dir);
    serde_json::to_string(&items).unwrap_or_else(|_| "[]".to_string())
}

pub fn register_optional_asset_pack(world_id: &str, pack_id: &str, local_path: &str) -> String {
    let wb = current_world_base();
    let Ok(mut lab) = experimental_lab().lock() else {
        return serde_json::json!({ "ok": false, "error": "lock" }).to_string();
    };
    let Ok(dir) = lab.ensure_or_create_exp_dir(&wb, world_id) else {
        return serde_json::json!({ "ok": false, "error": "invalid_world" }).to_string();
    };
    match crate::experimental::asset_catalog::register_optional_pack(
        &dir,
        pack_id,
        std::path::Path::new(local_path),
    ) {
        Ok(manifest) => serde_json::json!({ "ok": true, "manifest": manifest }).to_string(),
        Err(err) => serde_json::json!({ "ok": false, "error": err }).to_string(),
    }
}

pub fn remove_optional_asset_pack(world_id: &str, pack_id: &str) -> bool {
    let wb = current_world_base();
    let Ok(mut lab) = experimental_lab().lock() else {
        return false;
    };
    let Ok(dir) = lab.ensure_or_create_exp_dir(&wb, world_id) else {
        return false;
    };
    crate::experimental::asset_catalog::remove_optional_pack(&dir, pack_id).unwrap_or(false)
}

pub fn set_cicada_language(player_id: &str, lang: &str, opt_in: bool) -> bool {
    let wb = current_world_base();
    let wid = active_world_id_for_runtime();
    let Ok(mut lab) = experimental_lab().lock() else {
        return false;
    };
    let Ok(dir) = lab.ensure_or_create_exp_dir(&wb, &wid) else {
        return false;
    };
    let profile = crate::experimental::chat_bridge::PlayerConsentProfile {
        player_id: player_id.trim().to_string(),
        preferred_lang: crate::experimental::chat_bridge::Lang::from_code(lang),
        voice_opt_in: opt_in,
        profile_opt_in: opt_in,
    };
    lab.consent.save_profile(&dir, profile).is_ok()
}

pub fn purge_voice_consent(player_id: &str) -> bool {
    let wb = current_world_base();
    let wid = active_world_id_for_runtime();
    let Ok(mut lab) = experimental_lab().lock() else {
        return false;
    };
    let Ok(dir) = lab.ensure_or_create_exp_dir(&wb, &wid) else {
        return false;
    };
    lab.consent.revoke_and_purge(&dir, player_id.trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_base(label: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "bdr_world_io_{}_{}",
            label,
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(1)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");
        dir
    }

    #[test]
    fn previous_world_without_blueprint_freezes_default_and_ignores_global() {
        let _guard = crate::runtime::tests::GLOBAL_WORLD_TEST_MUTEX
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let previous_generator = server_config()
            .lock()
            .map(|c| c.generator.clone())
            .unwrap_or_default();
        if let Ok(mut cfg) = server_config().lock() {
            cfg.generator = "overworld".to_string();
        }

        let base = temp_base("freeze_prev");
        let wdir = base.join("MundoViejo");
        std::fs::create_dir_all(&wdir).expect("world dir");
        let dat = crate::storage::LevelDat {
            random_seed: 4242,
            ..Default::default()
        };
        crate::storage::save_level_dat(&wdir, &dat).expect("level.dat");
        assert!(!wdir.join(crate::storage::WORLD_BLUEPRINT_FILENAME).exists());

        let first = frozen_blueprint_for_world(&wdir).expect("debe congelar default");
        assert!(wdir
            .join(crate::storage::WORLD_BLUEPRINT_FILENAME)
            .is_file());
        assert_eq!(first.seed, Some(4242));
        assert_eq!(first.terrain.preset, crate::packs::WorldPreset::Overworld);

        // El blueprint global cambia: el mundo ya congelado no debe cambiar.
        let mut global = crate::packs::WorldBlueprint::default();
        global.terrain.preset = crate::packs::WorldPreset::Amplified;
        crate::packs::set_active_world_blueprint(Some(global));

        let second = frozen_blueprint_for_world(&wdir).expect("congelado");
        assert_eq!(second.terrain.preset, crate::packs::WorldPreset::Overworld);
        assert_eq!(second.seed, Some(4242));

        crate::packs::set_active_world_blueprint(None);
        if let Ok(mut cfg) = server_config().lock() {
            cfg.generator = previous_generator;
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn legacy_flat_world_freezes_flat_blueprint_instead_of_overworld() {
        let _guard = crate::runtime::tests::GLOBAL_WORLD_TEST_MUTEX
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        let base = temp_base("legacy_flat");
        let wdir = base.join("ViejoPlano");
        std::fs::create_dir_all(&wdir).expect("world dir");

        let previous_generator = server_config()
            .lock()
            .map(|c| c.generator.clone())
            .unwrap_or_default();
        if let Ok(mut cfg) = server_config().lock() {
            cfg.generator = "flat".to_string();
        }

        let bp = frozen_blueprint_for_world(&wdir).expect("debe congelar flat");
        assert_eq!(bp.terrain.preset, crate::packs::WorldPreset::Superflat);
        assert_eq!(bp.id, "legacy_flat");
        let store = build_overworld_store_with_blueprint(Some(&bp), None);
        assert_eq!(
            store.spawn_surface_y(0, 0),
            63,
            "el flat legacy debe conservar superficie y=63"
        );

        if let Ok(mut cfg) = server_config().lock() {
            cfg.generator = previous_generator;
        }
        let _ = std::fs::remove_dir_all(&base);
    }
}
