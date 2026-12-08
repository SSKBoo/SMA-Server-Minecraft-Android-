#![allow(unused_imports)]
use super::*;

pub(crate) fn broadcast_redstone_updates_in_dim(
    dim: crate::dimensions::DimensionId,
    updates: Vec<crate::redstone::RedstoneUpdate>,
) {
    for u in updates {
        match u {
            crate::redstone::RedstoneUpdate::SetBlock {
                x,
                y,
                z,
                runtime_id,
            } => {
                invalidate_chunk_cache_block(dim.as_i32(), x, z);
                publish_to_dim(
                    dim,
                    build_v2225_update_block_bytes(
                        x,
                        y,
                        z,
                        normalize_override_runtime_id(runtime_id),
                    ),
                );
            }
            crate::redstone::RedstoneUpdate::BlockEvent {
                x,
                y,
                z,
                event_type,
                event_data,
            } => {
                publish_to_dim(
                    dim,
                    crate::redstone::build_v2225_block_event_bytes(x, y, z, event_type, event_data),
                );
            }
            crate::redstone::RedstoneUpdate::PistonBlockActorData {
                x,
                y,
                z,
                sticky,
                state,
                progress,
            } => {
                publish_to_dim(
                    dim,
                    crate::redstone::build_v2225_piston_block_actor_data_bytes(
                        x, y, z, sticky, state, progress,
                    ),
                );
            }
            crate::redstone::RedstoneUpdate::MoveBlockEntity { from, to, applied } => {
                if !applied {
                    if let Ok(mut cs) = container_store().lock() {
                        cs.move_container(
                            (dim.as_i32(), from.0, from.1, from.2),
                            (dim.as_i32(), to.0, to.1, to.2),
                        );
                    }
                }
            }
        }
    }
}

pub(crate) fn broadcast_redstone_updates(updates: Vec<crate::redstone::RedstoneUpdate>) {
    broadcast_redstone_updates_in_dim(crate::dimensions::DimensionId::Overworld, updates);
}

/// Emite una vibración Sculk en tiempo real respetando el orden canónico de locks:
/// `store_for_dimension` -> (`sculk_world_for_dim`, `redstone_engine_for_dim`) -> liberar -> `publish_to_dim`.
pub fn emit_sculk_vibration_in_dim(
    dim: crate::dimensions::DimensionId,
    src: (i32, i32, i32),
    kind: crate::copper_sculk::VibrationKind,
) -> Vec<((i32, i32, i32), u8)> {
    let (triggered, shriek_summon, rs_updates) = if let Ok(mut store) =
        store_for_dimension(dim).lock()
    {
        let (trig, summon) = if let Ok(mut sw) = sculk_world_for_dim(dim).lock() {
            if sw.sensors.is_empty() && sw.shriekers.is_empty() {
                (Vec::new(), None)
            } else {
                let trig = sw.emit_vibration(&store, src, kind);
                let summon = if !trig.is_empty() {
                    sw.on_vibration_near_shrieker(src)
                } else {
                    None
                };
                (trig, summon)
            }
        } else {
            (Vec::new(), None)
        };
        let mut rsu = Vec::new();
        if !trig.is_empty() {
            if let Ok(mut rs) = redstone_engine_for_dim(dim).lock() {
                for &(spos, _) in &trig {
                    rs.notify_comparators_around(&store, (dim.as_i32(), spos.0, spos.1, spos.2));
                    rsu.extend(rs.on_block_changed(&mut store, spos));
                }
            }
        }
        (trig, summon, rsu)
    } else {
        (Vec::new(), None, Vec::new())
    };
    broadcast_redstone_updates_in_dim(dim, rs_updates);
    for &((sx, sy, sz), freq) in &triggered {
        publish_to_dim(
            dim,
            crate::redstone::build_v2225_block_event_bytes(sx, sy, sz, 1, i32::from(freq)),
        );
    }
    if let Some((wx, wy, wz)) = shriek_summon {
        publish_to_dim(
            dim,
            crate::redstone::build_v2225_block_event_bytes(wx, wy, wz, 1, 4),
        );
        publish_to_dim(
            dim,
            build_v2225_raw_text_bytes(
                "[Sculk] Un Screamer (Sculk Shrieker) alerta la presencia de un Warden cercano.",
            ),
        );
    }
    triggered
}

pub(crate) fn snapshot_command_block_positions(
    dim: crate::dimensions::DimensionId,
) -> Vec<(i32, i32, i32)> {
    command_block_world_for_dim(dim)
        .lock()
        .map(|cbw| cbw.blocks.keys().copied().collect())
        .unwrap_or_default()
}

pub(crate) fn eval_command_block_power(
    positions: &[(i32, i32, i32)],
    store: &crate::world::ChunkStore,
    rs: &crate::redstone::RedstoneEngine,
) -> Vec<((i32, i32, i32), bool)> {
    positions
        .iter()
        .map(|&pos| (pos, rs.power_at(store, pos) > 0))
        .collect()
}

/// Ejecuta los `CommandBlock` energizados (Impulse en flanco + Repeat + Chain) fuera de cualquier lock de mundo.
pub fn step_command_blocks_for_dim(
    dim: crate::dimensions::DimensionId,
    power_states: &[((i32, i32, i32), bool)],
) -> Vec<String> {
    let mut queued: Vec<String> = Vec::new();
    if let Ok(mut cbw) = command_block_world_for_dim(dim).lock() {
        for &(pos, powered) in power_states {
            let _ = cbw.set_redstone_power(pos, powered, &mut |cmd| {
                queued.push(cmd.to_string());
                true
            });
        }
        if !cbw.blocks.is_empty() {
            let _ = cbw.tick(&mut |cmd| {
                queued.push(cmd.to_string());
                true
            });
        }
    }
    for cmd in &queued {
        let _ = execute_console_command(cmd);
    }
    queued
}

#[derive(Default)]
pub(crate) struct SecondaryDimTickOutcome {
    rs_updates: Vec<crate::redstone::RedstoneUpdate>,
    fluid_updates: Vec<crate::fluids::FluidUpdate>,
    drop_res: crate::drops::DropTickResult,
    cb_power: Vec<((i32, i32, i32), bool)>,
}

pub(crate) fn tick_secondary_dimension(
    dim: crate::dimensions::DimensionId,
    rs_budget: usize,
    rs_parity: crate::redstone::RedstoneParity,
    dim_players: &[(SocketAddr, u64, f32, f32, f32)],
) -> SecondaryDimTickOutcome {
    let cb_positions = snapshot_command_block_positions(dim);
    let mut outcome = if let Ok(mut store) = store_for_dimension(dim).lock() {
        let (rsu, cbp) = if let (Ok(mut cs), Ok(mut dw), Ok(mut rs)) = (
            container_store().lock(),
            drop_world_for_dim(dim).lock(),
            redstone_engine_for_dim(dim).lock(),
        ) {
            rs.set_parity(rs_parity);
            let u = rs.drain_tick_budgeted_in_dim(
                dim,
                &mut store,
                rs_budget,
                Some(&mut cs),
                Some(&mut dw),
                None,
            );
            let p = eval_command_block_power(&cb_positions, &store, &rs);
            (u, p)
        } else {
            (Vec::new(), Vec::new())
        };
        let flu = fluid_engine()
            .lock()
            .map(|mut fe| fe.drain_tick_in_dim(dim, &mut store))
            .unwrap_or_default();
        if !rsu.is_empty() {
            if let Ok(mut le) = light_engine_for_dim(dim).lock() {
                for u in &rsu {
                    if let crate::redstone::RedstoneUpdate::SetBlock {
                        x,
                        y,
                        z,
                        runtime_id,
                    } = *u
                    {
                        le.on_post_set_block_changed(
                            &store,
                            (x, y, z),
                            normalize_override_runtime_id(runtime_id),
                        );
                    }
                }
            }
        }
        let dr = drop_world_for_dim(dim)
            .lock()
            .map(|mut dw| dw.step_tick(&store, dim_players))
            .unwrap_or_default();
        SecondaryDimTickOutcome {
            rs_updates: rsu,
            fluid_updates: flu,
            drop_res: dr,
            cb_power: cbp,
        }
    } else {
        SecondaryDimTickOutcome::default()
    };

    if !outcome.cb_power.is_empty()
        || command_block_world_for_dim(dim)
            .lock()
            .map(|c| !c.blocks.is_empty())
            .unwrap_or(false)
    {
        let _ = step_command_blocks_for_dim(dim, &outcome.cb_power);
    }
    if let Ok(mut sw) = sculk_world_for_dim(dim).lock() {
        sw.tick();
    }
    if !outcome.rs_updates.is_empty() {
        broadcast_redstone_updates_in_dim(dim, std::mem::take(&mut outcome.rs_updates));
    }
    for fu in &outcome.fluid_updates {
        invalidate_chunk_cache_block(dim.as_i32(), fu.pos.0, fu.pos.2);
        publish_to_dim(
            dim,
            build_v2225_update_block_bytes(fu.pos.0, fu.pos.1, fu.pos.2, fu.runtime_id),
        );
    }
    for moved_item in &outcome.drop_res.moved {
        publish_to_dim(
            dim,
            crate::drops::build_v2225_move_item_actor_bytes(moved_item),
        );
    }
    for &rem_id in &outcome.drop_res.removed_ids {
        publish_to_dim(dim, crate::drops::build_remove_drop_bytes(rem_id));
    }
    outcome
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
    let tmp_dir = std::env::temp_dir()
        .join("bedrockdroid_runtime")
        .to_string_lossy()
        .to_string();
    start_async_engine(
        &tmp_dir,
        "BedrockDroid RS",
        "BEDROCK",
        19132,
        25565,
        max_ram_mb,
        blocking_threads,
        net_cfg,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn start_async_engine(
    data_dir: &str,
    server_name: &str,
    lane_name: &str,
    bedrock_port: u16,
    java_port: u16,
    max_ram_mb: u32,
    blocking_threads: usize,
    net_cfg: LowLatencyConfig,
) -> Result<String, String> {
    init_android_logging();

    let trimmed_dir = data_dir.trim();
    if trimmed_dir.is_empty() {
        return Err("engine_dir vacío".to_string());
    }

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
    let dir_owned = trimmed_dir.to_string();
    let _ = crate::packs::reload_active_packs(&dir_owned);
    let _ = crate::bdpack::reload_active_bdpacks(std::path::Path::new(&dir_owned));
    let loaded_cfg = crate::config::ServerConfig::load_or_create(&dir_owned);
    if let Ok(mut g) = server_config().lock() {
        *g = loaded_cfg.clone();
    }
    reload_world_stores(&dir_owned);
    let server_name_owned = server_name.to_string();
    let effective_java_hint = if java_port >= 1024 {
        java_port
    } else {
        loaded_cfg.java_port
    };
    let profile = EngineProfile::load(&dir_owned, lane_name, bedrock_port, effective_java_hint);
    set_active_engine_profile(profile.clone());
    let lane_owned = profile.active_lane.clone();
    let enable_bedrock = profile.enables_bedrock();
    let enable_java = profile.enables_java();
    if lane_owned.eq_ignore_ascii_case("HYBRID") && profile.floodgate_enabled {
        log::info!(
            "[Hybrid/Floodgate] Mapeo Bedrock->Java (prefijo '.') habilitado · ViaVersion={}",
            profile.via_version_enabled
        );
    }

    let effective_bedrock_port = if profile.bedrock_port > 0 {
        profile.bedrock_port
    } else {
        bedrock_port
    };
    let bind_addr: SocketAddr = format!("0.0.0.0:{}", effective_bedrock_port)
        .parse()
        .map_err(|e| format!("invalid bind addr: {}", e))?;

    // Bind coordinado de TCP/UDP Bedrock (solo si el carril incluye Bedrock o Híbrido)
    let bedrock_bound = if enable_bedrock {
        let (tcp, udp, local_addr, v6_opt) = rt.block_on(async move {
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
            let v6_opt = if profile.dual_stack_ipv6 {
                bind_optional_ipv6_sockets(local_tcp_addr.port())
            } else {
                None
            };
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
        Some((tcp, udp, local_addr, v6_opt))
    } else {
        None
    };

    let effective_port = bedrock_bound
        .as_ref()
        .map(|(_, _, addr, _)| addr.port())
        .unwrap_or(profile.java_port);
    let (java_port, java_motd, java_max_players, java_view_dist) = server_config()
        .lock()
        .map(|c| {
            (
                if profile.java_port > 0 {
                    profile.java_port
                } else {
                    c.java_port
                },
                if server_name_owned.trim().is_empty() {
                    c.server_name.clone()
                } else {
                    server_name_owned.clone()
                },
                c.max_players,
                c.view_distance,
            )
        })
        .unwrap_or((profile.java_port, server_name_owned.clone(), 10, 4));
    if enable_java {
        let java_cancel = cancel.clone();
        let java_flavor_lbl = profile.java_flavor_label();
        let java_ver = profile.java_version.clone();
        rt.spawn(async move {
            let jaddr = format!("0.0.0.0:{}", java_port);
            match tokio::net::TcpListener::bind(&jaddr).await {
                Ok(jlistener) => {
                    log::info!(
                        "[JavaTCP] Listener Java Native Beta {} {} (proto 769) activo en {}",
                        java_flavor_lbl,
                        java_ver,
                        jaddr
                    );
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
                    log::warn!("[JavaTCP] No se pudo enlazar {}: {}", jaddr, e);
                }
            }
        });
    } else {
        log::info!("[JavaTCP] Omitido en carril BEDROCK puro");
    }

    let bind_report = match bedrock_bound.as_ref() {
        Some((_, _, actual_addr, Some((_, _, v6only)))) => BindReport {
            bind_v4: actual_addr.to_string(),
            bind_v6: format!("[::]:{}", effective_port),
            ipv6_v6only: *v6only,
            dual_stack_active: true,
        },
        Some((_, _, actual_addr, None)) => BindReport {
            bind_v4: actual_addr.to_string(),
            bind_v6: "none".to_string(),
            ipv6_v6only: false,
            dual_stack_active: false,
        },
        None => BindReport {
            bind_v4: format!("java-tcp:{}", java_port),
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
    load_world_overrides_if_stale(&world_base);

    if let Some((tcp_listener, udp_socket, actual_addr, v6_bound)) = bedrock_bound {
        let udp_shared = Arc::new(udp_socket);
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
                            crate::bridge::UnifiedEvent::BlockUpdate { x, y, z, bedrock_id, origin, .. } => {
                                // Solo los cambios originados por Java; Bedrock ya los difundio por su canal.
                                if origin == crate::bridge::ClientEdition::Java {
                                    publish_broadcast(build_v2225_update_block_bytes(x, y, z, bedrock_id));
                                }
                            }
                            _ => {}
                        }
                    }
                }
                _ = task_cancel.cancelled() => {
                    log::info!("Servidor NetherNet cancelado por CancellationToken; guardando jugadores y mundo");
                    let snapshots: Vec<SessionProgress> = peers
                        .lock()
                        .map(|g| g.values().map(|p| p.progress.clone()).collect())
                        .unwrap_or_default();
                    for snap in &snapshots {
                        save_peer_progress_to_disk(snap);
                    }
                    save_world_overrides(&world_base);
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
                                save_peer_progress_to_disk(&removed.progress);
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
                    let (player_positions, player_positions_ne, player_positions_ed, active_dims_and_pos) =
                        if let Ok(guard) = peers.lock() {
                            let mut ow = Vec::new();
                            let mut ne = Vec::new();
                            let mut ed = Vec::new();
                            let mut dims = Vec::with_capacity(guard.len());
                            for p in guard.values() {
                                dims.push((p.progress.dimension, p.progress.last_position));
                                if !p.progress.client_sent_local_player_init {
                                    continue;
                                }
                                let entry = (
                                    p.remote_addr,
                                    p.progress.remote_entity_id.max(1),
                                    p.progress.last_position.0,
                                    p.progress.last_position.1 - crate::physics::PLAYER_EYE_HEIGHT,
                                    p.progress.last_position.2,
                                );
                                match p.progress.dimension {
                                    crate::dimensions::DimensionId::Overworld => ow.push(entry),
                                    crate::dimensions::DimensionId::Nether => ne.push(entry),
                                    crate::dimensions::DimensionId::TheEnd => ed.push(entry),
                                }
                            }
                            (ow, ne, ed, dims)
                        } else {
                            (Vec::new(), Vec::new(), Vec::new(), Vec::new())
                        };
                    let (rs_budget, rs_parity) = server_config()
                        .lock()
                        .map(|c| (c.max_redstone_updates_per_tick, c.redstone_parity_mode()))
                        .unwrap_or((512, crate::redstone::RedstoneParity::BedrockVanilla));
                    let cb_positions_ow =
                        snapshot_command_block_positions(crate::dimensions::DimensionId::Overworld);
                    // Orden canónico de locks:
                    // 1) peers (recolección rápida y liberación)
                    // 2) Overworld -> Nether -> TheEnd (`world_store` -> motores locales, nunca `peers` ni `sculk_world` ni `command_block_world` ni `execute_console_command` dentro de world locks)
                    // 3) sculk_world() / command_block_world() / boss_world() / raid_manager() -> peers
                    let (
                        rs_updates,
                        fluid_updates,
                        copper_updates,
                        cb_power_ow,
                        drop_res,
                        falling_res,
                        bubble_deltas,
                        conduit_targets,
                    ) = if let Ok(mut store) = world_store().lock() {
                        let (rsu, cb_ow) = if let (Ok(mut cs), Ok(mut dw), Ok(mut pw), Ok(mut rs)) = (
                            container_store().lock(),
                            drop_world().lock(),
                            projectile_world().lock(),
                            redstone_engine().lock(),
                        ) {
                            rs.set_parity(rs_parity);
                            let u = rs.drain_tick_budgeted_in_dim(
                                crate::dimensions::DimensionId::Overworld,
                                &mut store,
                                rs_budget,
                                Some(&mut cs),
                                Some(&mut dw),
                                Some(&mut pw),
                            );
                            let p = eval_command_block_power(&cb_positions_ow, &store, &rs);
                            (u, p)
                        } else {
                            let u = redstone_engine()
                                .lock()
                                .map(|mut rs| {
                                    rs.set_parity(rs_parity);
                                    rs.drain_tick_budgeted_in_dim(
                                        crate::dimensions::DimensionId::Overworld,
                                        &mut store,
                                        rs_budget,
                                        None,
                                        None,
                                        None,
                                    )
                                })
                                .unwrap_or_default();
                            (u, Vec::new())
                        };
                        let flu = fluid_engine()
                            .lock()
                            .map(|mut fe| {
                                fe.drain_tick_in_dim(
                                    crate::dimensions::DimensionId::Overworld,
                                    &mut store,
                                )
                            })
                            .unwrap_or_default();
                        if !rsu.is_empty() {
                            if let Ok(mut le) = light_engine_for_dim(
                                crate::dimensions::DimensionId::Overworld,
                            )
                            .lock()
                            {
                                for u in &rsu {
                                    if let crate::redstone::RedstoneUpdate::SetBlock {
                                        x,
                                        y,
                                        z,
                                        runtime_id,
                                    } = *u
                                    {
                                        le.on_post_set_block_changed(
                                            &store,
                                            (x, y, z),
                                            normalize_override_runtime_id(runtime_id),
                                        );
                                    }
                                }
                            }
                        }
                        let dr = drop_world()
                            .lock()
                            .map(|mut dw| dw.step_tick(&store, &player_positions))
                            .unwrap_or_default();
                        let fb_res = falling_blocks()
                            .lock()
                            .map(|mut fb| fb.step(&mut store))
                            .unwrap_or_default();
                        if let Ok(mut cs) = container_store().lock() {
                            let _ = cs.tick_brewing_stands();
                        }
                        if let Ok(mut vw) = vehicle_world().lock() {
                            let _ = vw.step(&store);
                        }
                        if let Ok(mut fw) = fishing_world().lock() {
                            let _ = fw.step();
                        }
                        let world_day = (WORLD_TIME
                            .load(std::sync::atomic::Ordering::Relaxed)
                            .max(0) as u64)
                            / 24_000;
                        if let Ok(mut reg) = trade_registry().lock() {
                            reg.restock_all_if_due(world_day);
                            let wt = WORLD_TIME.load(std::sync::atomic::Ordering::Relaxed);
                            let activity =
                                crate::trading::VillagerScheduleActivity::activity_for_time(wt);
                            let sched_target = reg.iter_values().find_map(|vm| match activity {
                                crate::trading::VillagerScheduleActivity::Work => vm.workstation,
                                crate::trading::VillagerScheduleActivity::Sleep => vm.bed,
                                _ => None,
                            });
                            if let Some((tx, ty, tz)) = sched_target {
                                if let Ok(mut ew) = entity_world().lock() {
                                    let vids: Vec<u64> = ew
                                        .list()
                                        .into_iter()
                                        .filter(|m| m.entity_type.contains("villager"))
                                        .map(|m| m.runtime_id)
                                        .collect();
                                    for vid in vids {
                                        let _ = ew.step_toward_target(
                                            vid,
                                            (tx as f32 + 0.5, ty as f32, tz as f32 + 0.5),
                                            0.2,
                                            &store,
                                        );
                                    }
                                }
                            }
                        }
                        let mut c_updates: Vec<((i32, i32, i32), u32)> = Vec::new();
                        if let Ok(mut cw) = copper_world().lock() {
                            if !cw.blocks.is_empty() {
                                for cpos in cw.tick_oxidation(&mut store, 24_000) {
                                    c_updates.push((cpos, store.get_block(cpos.0, cpos.1, cpos.2)));
                                }
                            }
                        }
                        if let Ok(mut ws) = weather_state().lock() {
                            for wpkt in ws.tick() {
                                publish_broadcast(wpkt);
                            }
                        }
                        if let Ok(crops) = tracked_crops().lock() {
                            if !crops.is_empty() {
                                let wt = WORLD_TIME
                                    .load(std::sync::atomic::Ordering::Relaxed)
                                    .max(0) as u64;
                                for (cx, cy, cz, cid) in
                                    crate::farming::tick_random_crop_growth(&mut store, &crops, wt)
                                {
                                    publish_broadcast(build_v2225_update_block_bytes(
                                        cx, cy, cz, cid,
                                    ));
                                }
                            }
                        }
                        if let Ok(dp) = datapack_registry().lock() {
                            if !dp.tick_tag.is_empty() {
                                let _ = dp.run_tick_tag(&mut |cmd| dispatch_datapack_command(cmd));
                            }
                        }
                        let mut bubble_deltas: Vec<(SocketAddr, f32)> = Vec::new();
                        let mut conduit_targets: Vec<SocketAddr> = Vec::new();
                        {
                            let water_id = fluid_engine()
                                .lock()
                                .map(|fe| fe.table.state_id(crate::fluids::FluidKind::Water, 0))
                                .unwrap_or(0);
                            let soul_sand_id = block_state_hash_nbtx("minecraft:soul_sand");
                            let magma_id = block_state_hash_nbtx("minecraft:magma");
                            if water_id != 0 {
                                for &(paddr, _, px, py, pz) in &player_positions {
                                    if let Some(kind) = crate::fluids::classify_bubble_column(
                                        &store,
                                        (px.floor() as i32, py.floor() as i32, pz.floor() as i32),
                                        water_id,
                                        soul_sand_id,
                                        magma_id,
                                    ) {
                                        bubble_deltas.push((
                                            paddr,
                                            crate::fluids::bubble_column_vertical_velocity(kind),
                                        ));
                                    }
                                }
                                if let Ok(cp) = conduit_positions().lock() {
                                    if !cp.is_empty() {
                                        let prismarine_ids = [
                                            block_state_hash_nbtx("minecraft:prismarine"),
                                            block_state_hash_nbtx("minecraft:prismarine_bricks"),
                                            block_state_hash_nbtx("minecraft:dark_prismarine"),
                                            block_state_hash_nbtx("minecraft:sea_lantern"),
                                        ];
                                        for &(cdim, cx, cy, cz) in cp.iter() {
                                            if cdim != crate::dimensions::DimensionId::Overworld {
                                                continue;
                                            }
                                            let frame = crate::fluids::check_conduit_frame(
                                                &store,
                                                (cx, cy, cz),
                                                &prismarine_ids,
                                                water_id,
                                            );
                                            let rad = crate::fluids::conduit_effect_radius(frame);
                                            if rad > 0.0 {
                                                for &(paddr, _, px, py, pz) in &player_positions {
                                                    let dx = px - (cx as f32 + 0.5);
                                                    let dy = py - (cy as f32 + 0.5);
                                                    let dz = pz - (cz as f32 + 0.5);
                                                    if dx * dx + dy * dy + dz * dz <= rad * rad {
                                                        conduit_targets.push(paddr);
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        (
                            rsu,
                            flu,
                            c_updates,
                            cb_ow,
                            dr,
                            fb_res,
                            bubble_deltas,
                            conduit_targets,
                        )
                    } else {
                        (
                            Vec::new(),
                            Vec::new(),
                            Vec::new(),
                            Vec::new(),
                            crate::drops::DropTickResult::default(),
                            crate::falling_blocks::FallingStepOutcome::default(),
                            Vec::new(),
                            Vec::new(),
                        )
                    };
                    if !cb_power_ow.is_empty()
                        || command_block_world()
                            .lock()
                            .map(|c| !c.blocks.is_empty())
                            .unwrap_or(false)
                    {
                        let _ = step_command_blocks_for_dim(
                            crate::dimensions::DimensionId::Overworld,
                            &cb_power_ow,
                        );
                    }
                    let nether_tick_outcome = tick_secondary_dimension(
                        crate::dimensions::DimensionId::Nether,
                        rs_budget,
                        rs_parity,
                        &player_positions_ne,
                    );
                    let end_tick_outcome = tick_secondary_dimension(
                        crate::dimensions::DimensionId::TheEnd,
                        rs_budget,
                        rs_parity,
                        &player_positions_ed,
                    );
                    if !bubble_deltas.is_empty() || !conduit_targets.is_empty() {
                        if let Ok(mut guard) = peers.lock() {
                            for (addr, dy) in bubble_deltas {
                                if let Some(peer) =
                                    guard.values_mut().find(|p| p.remote_addr == addr)
                                {
                                    peer.progress.last_position.1 =
                                        (peer.progress.last_position.1 + dy).clamp(-64.0, 319.0);
                                }
                            }
                            for addr in conduit_targets {
                                if let Some(peer) =
                                    guard.values_mut().find(|p| p.remote_addr == addr)
                                {
                                    peer.progress.survival.effects.apply(
                                        crate::effects::EffectKind::ConduitPower,
                                        0,
                                        260,
                                    );
                                }
                            }
                        }
                    }
                    // Ejecutar hooks WASM / scripts / Sculk / BossWorld (1x por dimensión) / Raids fuera del lock de world_store()
                    if let Ok(mut sw) = sculk_world().lock() {
                        sw.tick();
                    }
                    let mut unique_dims: Vec<(crate::dimensions::DimensionId, (f32, f32, f32))> =
                        Vec::new();
                    for &(dim, pos) in &active_dims_and_pos {
                        if !unique_dims.iter().any(|&(d, _)| d == dim) {
                            unique_dims.push((dim, pos));
                        }
                    }
                    let mut boss_outcomes: Vec<(
                        crate::dimensions::DimensionId,
                        crate::bosses::BossDimensionStepOutcome,
                    )> = Vec::new();
                    if let Ok(mut bw) = boss_world().lock() {
                        let t = WORLD_TIME.load(std::sync::atomic::Ordering::Relaxed);
                        for &(dim, pos) in &unique_dims {
                            let out = bw.step_dimension(dim, pos);
                            if out.player_damage > 0.0 || out.apply_darkness {
                                boss_outcomes.push((dim, out));
                            }
                            if t % 20 == 0 {
                                if let Some((bid, title, pct)) = bw.boss_bar_snapshot(dim) {
                                    publish_broadcast(
                                        crate::bosses::build_v2225_boss_event_bytes(
                                            bid as i64,
                                            0,
                                            title,
                                            pct,
                                        ),
                                    );
                                }
                            }
                        }
                    }
                    if !boss_outcomes.is_empty() {
                        if let Ok(mut guard) = peers.lock() {
                            for p in guard.values_mut() {
                                for &(dim, out) in &boss_outcomes {
                                    if p.progress.dimension == dim {
                                        if out.player_damage > 0.0 {
                                            let px = p.progress.last_position.0;
                                            let pz = p.progress.last_position.2;
                                            let _ = apply_player_damage_with_shield_and_totem(
                                                &mut p.progress,
                                                (px, pz),
                                                out.player_damage,
                                                false,
                                                true,
                                            );
                                        }
                                        if out.apply_darkness {
                                            let _ = p.progress.survival.effects.apply(
                                                crate::effects::EffectKind::Darkness,
                                                0,
                                                200,
                                            );
                                        }
                                    }
                                }
                            }
                        }
                    }
                    let raid_hero_level = if let (Ok(mut rm), Ok(mut ew)) =
                        (raid_manager().lock(), entity_world().lock())
                    {
                        let res = rm.tick(&mut ew);
                        if res.wave_spawned.is_some() {
                            if let Some((bar_id, title, pct)) = rm.raid_boss_bar_info() {
                                publish_broadcast(crate::bosses::build_v2225_boss_event_bytes(
                                    bar_id as i64,
                                    0,
                                    &title,
                                    pct,
                                ));
                            }
                        }
                        res.victory_hero_level
                    } else {
                        None
                    };
                    if let Some(hero_lvl) = raid_hero_level {
                        if let Ok(mut guard) = peers.lock() {
                            for p in guard.values_mut() {
                                let _ = p.progress.survival.effects.apply(
                                    crate::effects::EffectKind::HeroOfTheVillage,
                                    hero_lvl.saturating_sub(1),
                                    40 * 60 * 20,
                                );
                                if let Some(msg) = p.progress.survival.advancements.grant(
                                    crate::advancements::AdvancementId::HeroOfTheVillage,
                                    &p.progress.player_name,
                                ) {
                                    log::info!("[Advancement] {}", msg);
                                }
                            }
                        }
                    }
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
                    broadcast_redstone_updates_in_dim(
                        crate::dimensions::DimensionId::Overworld,
                        rs_updates,
                    );
                    for ((cx, cy, cz), bid) in copper_updates {
                        invalidate_chunk_cache_block(0, cx, cz);
                        publish_to_dim(
                            crate::dimensions::DimensionId::Overworld,
                            build_v2225_update_block_bytes(cx, cy, cz, bid),
                        );
                    }
                    for fu in &fluid_updates {
                        invalidate_chunk_cache_block(0, fu.pos.0, fu.pos.2);
                        publish_to_dim(
                            crate::dimensions::DimensionId::Overworld,
                            build_v2225_update_block_bytes(
                                fu.pos.0,
                                fu.pos.1,
                                fu.pos.2,
                                fu.runtime_id,
                            ),
                        );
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
                                origin: crate::bridge::ClientEdition::Bedrock,
                                actor_entity_id: None,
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
                    let secondary_pickups = nether_tick_outcome
                        .drop_res
                        .pickups
                        .into_iter()
                        .map(|pk| (crate::dimensions::DimensionId::Nether, pk))
                        .chain(
                            end_tick_outcome
                                .drop_res
                                .pickups
                                .into_iter()
                                .map(|pk| (crate::dimensions::DimensionId::TheEnd, pk)),
                        );
                    let mut all_pickups: Vec<(crate::dimensions::DimensionId, crate::drops::PickupEvent)> = drop_res
                        .pickups
                        .into_iter()
                        .map(|pk| (crate::dimensions::DimensionId::Overworld, pk))
                        .collect();
                    all_pickups.extend(secondary_pickups);
                    if !all_pickups.is_empty() {
                        let mut inv_packets: Vec<(SocketAddr, Bytes)> = Vec::new();
                        if let Ok(mut guard) = peers.lock() {
                            for (_pdim, pk) in &all_pickups {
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
                        for (pdim, pk) in all_pickups {
                            publish_to_dim(
                                pdim,
                                build_v2225_take_item_actor_packet_bytes(
                                    pk.item_runtime_id,
                                    pk.taker_runtime_id,
                                ),
                            );
                        }
                        for (addr, inv_pkt) in inv_packets {
                            publish_to(BroadcastTarget::Only(addr), inv_pkt);
                        }
                    }
                    let furnace_updates = container_store()
                        .lock()
                        .map(|mut cs| cs.tick_furnaces_with_dim())
                        .unwrap_or_default();
                    if !furnace_updates.is_empty() {
                        let mut to_send: Vec<(SocketAddr, Bytes)> = Vec::new();
                        if let Ok(guard) = peers.lock() {
                            for peer in guard.values() {
                                if let Some((wid, 2, fpos)) = peer.progress.open_container {
                                    if let Some((_, _, cook, burn, dur)) = furnace_updates
                                        .iter()
                                        .find(|(fdim, p, _, _, _)| {
                                            *fdim == peer.progress.dimension && *p == fpos
                                        })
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
                    let (mob_res, proj_res, player_env) = if let Ok(store) = world_store().lock() {
                        let mut env_map: HashMap<SocketAddr, (bool, bool)> =
                            HashMap::with_capacity(ai_players.len());
                        if let Ok(fe) = fluid_engine().lock() {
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
                            }
                        }
                        let (m_res, p_res) = if let Ok(mut ew) = entity_world().lock() {
                            let m = ew.tick_ai(ai_tick, cur_world_time, &store, &ai_players);
                            let p = projectile_world()
                                .lock()
                                .map(|mut pw| pw.step(&store, &mut ew))
                                .unwrap_or_default();
                            (m, p)
                        } else {
                            (
                                crate::entities::MobTickResult::default(),
                                crate::projectiles::ProjectileStepOutcome::default(),
                            )
                        };
                        (m_res, p_res, env_map)
                    } else {
                        (
                            crate::entities::MobTickResult::default(),
                            crate::projectiles::ProjectileStepOutcome::default(),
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
                                    origin: crate::bridge::ClientEdition::Bedrock,
                                    actor_entity_id: None,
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
                            let feet_y = if !peer.progress.physics.grounded
                                && peer.progress.physics.feet_y <= crate::physics::VOID_Y_LIMIT
                            {
                                -65.0
                            } else {
                                peer.progress.last_position.1 - crate::physics::PLAYER_EYE_HEIGHT
                            };
                            let (in_water, in_lava) =
                                player_env.get(&paddr).copied().unwrap_or((false, false));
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
                    let wdir = crate::storage::world_dir(&wb, &level_name);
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
                                if !msg.target.includes_in_dim(peer.remote_addr, peer.progress.dimension) {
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
    }

    *guard = Some(ServerHandle { rt, cancel, arena });
    Ok(format!("engine=running nethernet={}", bind_report_summary))
}

pub fn stop_async_engine() {
    set_current_bind_report(None);
    reset_player_state();
    if let Ok(mut last) = last_boot_loaded_world().lock() {
        *last = None;
    }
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

pub(crate) static HARDWARE_TIER_STATE: OnceLock<Mutex<(crate::config::HardwareTier, u32, usize)>> =
    OnceLock::new();

pub(crate) fn hardware_tier_state() -> &'static Mutex<(crate::config::HardwareTier, u32, usize)> {
    HARDWARE_TIER_STATE.get_or_init(|| {
        let cores = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4);
        Mutex::new((crate::config::HardwareTier::Auto, 4096, cores))
    })
}

pub fn current_hardware_profile() -> crate::config::HardwareProfile {
    let (tier, ram_mb, cores) = hardware_tier_state().lock().map(|g| *g).unwrap_or((
        crate::config::HardwareTier::Auto,
        4096,
        4,
    ));
    tier.profile(ram_mb, cores)
}

pub fn set_hardware_tier(tier_str: &str, ram_mb: u32) -> String {
    let tier = crate::config::HardwareTier::from_str_lossy(tier_str);
    let cores = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    if let Ok(mut g) = hardware_tier_state().lock() {
        g.0 = tier;
        if ram_mb > 0 {
            g.1 = ram_mb;
        }
        g.2 = cores;
    }
    get_hardware_profile_json()
}

pub fn get_hardware_profile_json() -> String {
    let (tier, ram_mb, cores) = hardware_tier_state().lock().map(|g| *g).unwrap_or((
        crate::config::HardwareTier::Auto,
        4096,
        4,
    ));
    let prof = tier.profile(ram_mb, cores);
    serde_json::json!({
        "configured_tier": tier.as_str(),
        "effective_tier": prof.effective_tier.as_str(),
        "simulation_distance": prof.simulation_distance,
        "max_view_distance": prof.max_view_distance,
        "max_mobs": prof.max_mobs,
        "fluid_tick_divisor": prof.fluid_tick_divisor,
        "particle_budget_per_tick": prof.particle_budget_per_tick,
        "ram_mb": ram_mb,
        "cpu_cores": cores
    })
    .to_string()
}
