#![allow(unused_imports)]
use super::*;

/// Abre un contenedor al interactuar con `ClickBlock` y devuelve los paquetes (`ContainerOpen` + `InventoryContent`)
/// listos para enviar al jugador, actualizando `progress.open_container`.
pub fn open_container_on_click_block(
    progress: &mut SessionProgress,
    clicked_block: u32,
    pos: (i32, i32, i32),
) -> Option<Vec<Bytes>> {
    let dim = progress.dimension;
    let chest_id = block_state_hash_nbtx("minecraft:chest");
    let workbench_id = block_state_hash_nbtx("minecraft:crafting_table");
    let furnace_id = block_state_hash_nbtx("minecraft:furnace");
    let lit_furnace_id = block_state_hash_nbtx("minecraft:lit_furnace");
    let anvil_id = block_state_hash_nbtx("minecraft:anvil");
    let brewing_id = block_state_hash_nbtx("minecraft:brewing_stand");
    let stonecutter_id = block_state_hash_nbtx("minecraft:stonecutter_block");
    let smithing_id = block_state_hash_nbtx("minecraft:smithing_table");
    let shulker_id = block_state_hash_nbtx("minecraft:shulker_box");
    let ender_chest_id = block_state_hash_nbtx("minecraft:ender_chest");
    let barrel_id = block_state_hash_nbtx("minecraft:barrel");
    let dispenser_id = block_state_hash_nbtx("minecraft:dispenser");
    let dropper_id = block_state_hash_nbtx("minecraft:dropper");
    let hopper_id = block_state_hash_nbtx("minecraft:hopper");
    let crafter_id = block_state_hash_nbtx("minecraft:crafter");

    let mut alloc_wid = || {
        let wid = (progress.next_window_id % 100).max(1);
        progress.next_window_id = wid.wrapping_add(1).max(1);
        wid
    };

    let mut out = Vec::new();
    if clicked_block == chest_id {
        let wid = alloc_wid();
        progress.open_container = Some((wid, 0, pos));
        out.push(crate::containers::build_v2225_container_open_bytes(
            wid, 0, pos.0, pos.1, pos.2,
        ));
        if let Ok(mut cs) = container_store().lock() {
            let slots = cs.chest_mut_in_dim(dim, pos);
            #[cfg(feature = "protocol-core")]
            out.push(build_v2225_container_content_bytes(wid, slots, 7));
            #[cfg(not(feature = "protocol-core"))]
            let _ = slots;
        }
        Some(out)
    } else if clicked_block == barrel_id {
        let wid = alloc_wid();
        progress.open_container = Some((wid, 30, pos));
        out.push(crate::containers::build_v2225_container_open_bytes(
            wid, 0, pos.0, pos.1, pos.2,
        ));
        if let Ok(mut cs) = container_store().lock() {
            let slots = cs.barrel_mut_in_dim(dim, pos);
            #[cfg(feature = "protocol-core")]
            out.push(build_v2225_container_content_bytes(wid, slots, 7));
            #[cfg(not(feature = "protocol-core"))]
            let _ = slots;
        }
        Some(out)
    } else if clicked_block == dispenser_id || clicked_block == dropper_id {
        let wid = alloc_wid();
        let ctype = if clicked_block == dispenser_id {
            6u8
        } else {
            7u8
        };
        progress.open_container = Some((wid, ctype, pos));
        out.push(crate::containers::build_v2225_container_open_bytes(
            wid, ctype, pos.0, pos.1, pos.2,
        ));
        if let Ok(mut cs) = container_store().lock() {
            let slots = cs.dispenser_mut_in_dim(dim, pos);
            #[cfg(feature = "protocol-core")]
            out.push(build_v2225_container_content_bytes(wid, slots, 7));
            #[cfg(not(feature = "protocol-core"))]
            let _ = slots;
        }
        Some(out)
    } else if clicked_block == hopper_id {
        let wid = alloc_wid();
        progress.open_container = Some((wid, 8, pos));
        out.push(crate::containers::build_v2225_container_open_bytes(
            wid, 8, pos.0, pos.1, pos.2,
        ));
        if let Ok(mut cs) = container_store().lock() {
            let slots = cs.hopper_mut_in_dim(dim, pos);
            #[cfg(feature = "protocol-core")]
            out.push(build_v2225_container_content_bytes(wid, slots, 7));
            #[cfg(not(feature = "protocol-core"))]
            let _ = slots;
        }
        Some(out)
    } else if clicked_block == crafter_id {
        let wid = alloc_wid();
        progress.open_container = Some((wid, 36, pos));
        out.push(crate::containers::build_v2225_container_open_bytes(
            wid, 36, pos.0, pos.1, pos.2,
        ));
        if let Ok(mut cs) = container_store().lock() {
            let slots = cs.crafter_mut_in_dim(dim, pos);
            #[cfg(feature = "protocol-core")]
            out.push(build_v2225_container_content_bytes(wid, slots, 7));
            #[cfg(not(feature = "protocol-core"))]
            let _ = slots;
        }
        Some(out)
    } else if clicked_block == workbench_id {
        let wid = alloc_wid();
        progress.open_container = Some((wid, 1, pos));
        out.push(crate::containers::build_v2225_container_open_bytes(
            wid, 1, pos.0, pos.1, pos.2,
        ));
        Some(out)
    } else if clicked_block == furnace_id || clicked_block == lit_furnace_id {
        let wid = alloc_wid();
        progress.open_container = Some((wid, 2, pos));
        out.push(crate::containers::build_v2225_container_open_bytes(
            wid, 2, pos.0, pos.1, pos.2,
        ));
        if let Ok(mut cs) = container_store().lock() {
            let f = cs.furnace_mut_in_dim(dim, pos);
            #[cfg(feature = "protocol-core")]
            out.push(build_v2225_container_content_bytes(wid, &f.slots, 8));
            for (prop, val) in [(0, f.cook_time), (1, f.burn_time), (2, f.burn_duration)] {
                out.push(crate::containers::build_v2225_container_set_data_bytes(
                    wid, prop, val,
                ));
            }
        }
        Some(out)
    } else if clicked_block == anvil_id
        || clicked_block == brewing_id
        || clicked_block == stonecutter_id
        || clicked_block == smithing_id
    {
        let wid = alloc_wid();
        let ctype: u8 = if clicked_block == anvil_id {
            5
        } else if clicked_block == brewing_id {
            if let Ok(mut cs) = container_store().lock() {
                let _ = cs.brewing_stand_mut_in_dim(dim, pos);
            }
            4
        } else if clicked_block == stonecutter_id {
            26
        } else {
            29
        };
        progress.open_container = Some((wid, ctype, pos));
        out.push(crate::containers::build_v2225_container_open_bytes(
            wid, ctype, pos.0, pos.1, pos.2,
        ));
        Some(out)
    } else if clicked_block == shulker_id {
        let wid = alloc_wid();
        progress.open_container = Some((wid, 13, pos));
        out.push(crate::containers::build_v2225_container_open_bytes(
            wid, 0, pos.0, pos.1, pos.2,
        ));
        if let Ok(mut cs) = container_store().lock() {
            let slots = cs.shulker_mut_in_dim(dim, pos);
            #[cfg(feature = "protocol-core")]
            out.push(build_v2225_container_content_bytes(wid, slots, 7));
            #[cfg(not(feature = "protocol-core"))]
            let _ = slots;
        }
        Some(out)
    } else if clicked_block == ender_chest_id {
        let wid = alloc_wid();
        progress.open_container = Some((wid, 27, pos));
        out.push(crate::containers::build_v2225_container_open_bytes(
            wid, 0, pos.0, pos.1, pos.2,
        ));
        #[cfg(feature = "protocol-core")]
        out.push(build_v2225_container_content_bytes(
            wid,
            &progress.inventory.ender_chest,
            7,
        ));
        Some(out)
    } else {
        None
    }
}

/// Procesa un `ItemStackRequest (0x93)` completo respetando la dimensión y tipo de contenedor abierto.
/// Devuelve `(paquetes_respuesta_y_sync, items_dropeados)`.
pub fn process_item_stack_request_for_player(
    progress: &mut SessionProgress,
    body: &[u8],
) -> Option<(Vec<Bytes>, Vec<crate::inventory::InvSlot>)> {
    let dim = progress.dimension;
    let open = progress.open_container;
    let req_res = match open {
        Some((_, 0, cpos)) => container_store().lock().ok().and_then(|mut cs| {
            crate::inventory::handle_item_stack_request_bytes_with_gui(
                &mut progress.inventory,
                crate::inventory::OpenGuiKind::Chest,
                Some(cs.chest_mut_in_dim(dim, cpos)),
                &mut progress.survival.xp_level,
                body,
            )
        }),
        Some((_, 2, fpos)) => container_store().lock().ok().and_then(|mut cs| {
            crate::inventory::handle_item_stack_request_bytes_with_gui(
                &mut progress.inventory,
                crate::inventory::OpenGuiKind::Furnace,
                Some(&mut cs.furnace_mut_in_dim(dim, fpos).slots),
                &mut progress.survival.xp_level,
                body,
            )
        }),
        Some((_, ctype @ (6 | 7), dpos)) => container_store().lock().ok().and_then(|mut cs| {
            crate::inventory::handle_item_stack_request_bytes_with_gui(
                &mut progress.inventory,
                crate::inventory::OpenGuiKind::from_container_type(ctype),
                Some(cs.dispenser_mut_in_dim(dim, dpos)),
                &mut progress.survival.xp_level,
                body,
            )
        }),
        Some((_, 8, hpos)) => container_store().lock().ok().and_then(|mut cs| {
            crate::inventory::handle_item_stack_request_bytes_with_gui(
                &mut progress.inventory,
                crate::inventory::OpenGuiKind::Hopper,
                Some(cs.hopper_mut_in_dim(dim, hpos)),
                &mut progress.survival.xp_level,
                body,
            )
        }),
        Some((_, 13, spos)) => container_store().lock().ok().and_then(|mut cs| {
            crate::inventory::handle_item_stack_request_bytes_with_gui(
                &mut progress.inventory,
                crate::inventory::OpenGuiKind::ShulkerBox,
                Some(cs.shulker_mut_in_dim(dim, spos)),
                &mut progress.survival.xp_level,
                body,
            )
        }),
        Some((_, 30, bpos)) => container_store().lock().ok().and_then(|mut cs| {
            crate::inventory::handle_item_stack_request_bytes_with_gui(
                &mut progress.inventory,
                crate::inventory::OpenGuiKind::Barrel,
                Some(cs.barrel_mut_in_dim(dim, bpos)),
                &mut progress.survival.xp_level,
                body,
            )
        }),
        Some((_, 36, cpos)) => container_store().lock().ok().and_then(|mut cs| {
            crate::inventory::handle_item_stack_request_bytes_with_gui(
                &mut progress.inventory,
                crate::inventory::OpenGuiKind::Crafter,
                Some(cs.crafter_mut_in_dim(dim, cpos)),
                &mut progress.survival.xp_level,
                body,
            )
        }),
        Some((_, ctype, _)) => crate::inventory::handle_item_stack_request_bytes_with_gui(
            &mut progress.inventory,
            crate::inventory::OpenGuiKind::from_container_type(ctype),
            None,
            &mut progress.survival.xp_level,
            body,
        ),
        None => crate::inventory::handle_item_stack_request_bytes_with_gui(
            &mut progress.inventory,
            crate::inventory::OpenGuiKind::None,
            None,
            &mut progress.survival.xp_level,
            body,
        ),
    }?;

    let (resp, dropped) = req_res;
    let was_ok = resp.get(3) == Some(&0x00);
    let mut packets = vec![resp];
    if was_ok {
        #[cfg(feature = "protocol-core")]
        packets.push(build_v2225_inventory_content_from_player(
            &progress.inventory,
        ));
        if let Some((wid, ctype, cpos)) = open {
            #[cfg(feature = "protocol-core")]
            if matches!(ctype, 0 | 2 | 6 | 7 | 8 | 13 | 30 | 36) {
                if let Ok(mut cs) = container_store().lock() {
                    let (slots_vec, net_cid): (Vec<crate::inventory::InvSlot>, u8) = match ctype {
                        0 => (cs.chest_mut_in_dim(dim, cpos).to_vec(), 7),
                        2 => (cs.furnace_mut_in_dim(dim, cpos).slots.to_vec(), 8),
                        6 | 7 => (cs.dispenser_mut_in_dim(dim, cpos).to_vec(), 7),
                        8 => (cs.hopper_mut_in_dim(dim, cpos).to_vec(), 7),
                        13 => (cs.shulker_mut_in_dim(dim, cpos).to_vec(), 7),
                        30 => (cs.barrel_mut_in_dim(dim, cpos).to_vec(), 7),
                        _ => (cs.crafter_mut_in_dim(dim, cpos).to_vec(), 7),
                    };
                    packets.push(build_v2225_container_content_bytes(
                        wid, &slots_vec, net_cid,
                    ));
                }
            }
            #[cfg(not(feature = "protocol-core"))]
            let _ = wid;
            if let Ok(store) = store_for_dimension(dim).lock() {
                if let Ok(mut rs) = redstone_engine_for_dim(dim).lock() {
                    rs.notify_comparators_around(&store, (dim.as_i32(), cpos.0, cpos.1, cpos.2));
                }
            }
        }
    }
    Some((packets, dropped))
}

pub(crate) static SPAWN_CHUNK_TEMPLATE: OnceLock<Vec<u8>> = OnceLock::new();

pub(crate) fn cached_spawn_chunk_payload() -> &'static Vec<u8> {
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
        let (has_overrides, spawn_surface_y, uses_blueprint) = world_store()
            .lock()
            .map(|s| {
                (
                    !s.overrides_map().is_empty(),
                    s.spawn_surface_y(0, 0),
                    s.uses_blueprint(),
                )
            })
            .unwrap_or((false, 63, false));
        let custom_spawn_surface = spawn_surface_y != 63;
        let (use_dynamic_chunks, template) = (
            has_overrides
                || uses_blueprint
                || custom_spawn_surface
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
            let chunk_payload = if let Ok(mut cache) = chunk_payload_cache().lock() {
                cache.get(dim_id, cx, cz, crate::world::ChunkCacheFormat::Bedrock)
            } else {
                None
            }
            .unwrap_or_else(|| {
                let built = if use_dynamic_chunks {
                    let snap = store_for_dimension(progress.dimension)
                        .lock()
                        .ok()
                        .map(|s| s.snapshot_chunk_build(cx, cz));
                    snap.map(|s| s.build_chunk_payload_for_dim(DEFAULT_SPAWN_BIOME_ID, dim_id))
                        .unwrap_or_else(|| template.to_vec())
                } else {
                    template.to_vec()
                };
                if let Ok(mut cache) = chunk_payload_cache().lock() {
                    cache.insert(
                        dim_id,
                        cx,
                        cz,
                        crate::world::ChunkCacheFormat::Bedrock,
                        built.clone(),
                    );
                }
                built
            });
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
                        "[Bedrock World] Chunk spawn ({},{}) enviado primero a {}: payload={} bytes, packet={} bytes, subchunks=9, superficie y={} (dinamico={}), biome_id={} Plains, crc32=0x{:08x}, fnv1a=0x{:08x}, is_client_biome_update=false (restantes={})",
                        cx,
                        cz,
                        peer_addr,
                        payload_size,
                        first_packet_size,
                        spawn_surface_y,
                        use_dynamic_chunks,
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

        // Fast-Spawn: emitir PlayStatus::PlayerSpawn inmediatamente al completar el anillo 3×3 (9 chunks),
        // manteniendo el resto del radio de visión en streaming espiral progresivo.
        if progress.pending_spawn_finish
            && !progress.has_sent_player_spawn_status
            && (progress.chunks_sent_count >= 9 || progress.pending_chunks.is_empty())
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

    let (has_overrides, spawn_surface_y, uses_blueprint) = world_store()
        .lock()
        .map(|s| {
            (
                !s.overrides_map().is_empty(),
                s.spawn_surface_y(0, 0),
                s.uses_blueprint(),
            )
        })
        .unwrap_or((false, 63, false));
    let use_dynamic_chunks = has_overrides
        || uses_blueprint
        || spawn_surface_y != 63
        || server_config()
            .lock()
            .map(|c| c.generator == "overworld")
            .unwrap_or(false);

    if let Ok(pub_pkt) = encode_bedrock_v2225_packet(&NetworkChunkPublisherUpdatePacket::<V2225> {
        new_view_position: BlockPos {
            x: 0,
            y: spawn_surface_y + 1,
            z: 0,
        },
        new_view_radius: (clamped_radius as u32) * 16,
        server_built_chunks: Vec::new(),
    }) {
        send_session_batch(conn, session, progress, &[pub_pkt], now);
    }

    let template = cached_spawn_chunk_payload();
    let mut sent_count = 0usize;
    for (cx, cz) in build_spawn_chunk_ring_coords() {
        let payload = if use_dynamic_chunks {
            ensure_chunk_structures_generated(progress.dimension, cx, cz);
            let built = store_for_dimension(progress.dimension)
                .lock()
                .ok()
                .map(|s| s.snapshot_chunk_build(cx, cz))
                .map(|s| {
                    s.build_chunk_payload_for_dim(
                        DEFAULT_SPAWN_BIOME_ID,
                        progress.dimension.as_i32(),
                    )
                })
                .unwrap_or_else(|| template.clone());
            if let Ok(mut cache) = chunk_payload_cache().lock() {
                cache.insert(
                    progress.dimension.as_i32(),
                    cx,
                    cz,
                    crate::world::ChunkCacheFormat::Bedrock,
                    built.clone(),
                );
            }
            built
        } else {
            template.clone()
        };
        if let Ok(chunk_bytes) = build_v2225_level_chunk_packet_bytes(cx, cz, payload) {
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

    let world_spawn_y = crate::runtime::world_io::current_world_spawn_y();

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
                        "[Bedrock Session] StartGamePacket enviado a {} (spawn=0,{:.2},0, dim=0 Overworld)",
                        peer_addr,
                        world_spawn_y as f32 + crate::physics::PLAYER_EYE_HEIGHT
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
                let item_bytes = build_v2225_item_component_registry_bytes();
                let spawn_pos_bytes = build_v2225_set_spawn_position_packet_bytes(
                    0,
                    (world_spawn_y - 1) as u32,
                    0,
                    0,
                );
                let difficulty_bytes = build_v2225_set_difficulty_packet_bytes(2);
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

            if let Ok(time_bytes) = encode_bedrock_v2225_packet(&SetTimePacket { time: 6000 }) {
                send_session_batch(conn, session, progress, &[time_bytes], now);
                log::info!(
                    "[Bedrock Session] SetTimePacket (0x0a, time=6000) enviado a {} -> esperando RequestChunkRadius (0x45)",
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
pub(crate) fn send_session_batch(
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
                        let batch = session.encode(&[encoded.freeze()]);
                        conn.send(batch, now);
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
                            let hs_batch = session.encode(&[handshake_pkt]);
                            conn.send(hs_batch, now);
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
                            let hs_batch = session.encode(&[handshake_pkt]);
                            conn.send(hs_batch, now);
                        }
                    }

                    if !progress.player_logged_in {
                        progress.player_logged_in = true;
                        progress.player_name = player_name.clone();
                        progress.player_uuid = derive_player_uuid_bytes(&player_name);
                        notify_player_login(&player_name);
                    }

                    if progress.pending_session_crypto.is_none() {
                        let play_status = PlayStatus {
                            status: PlayStatusStatus::LoginSuccess,
                        };
                        let mut status_buf = BytesMut::new();
                        encode_packet(&play_status, &mut status_buf);
                        let status_batch = session.encode(&[status_buf.freeze()]);
                        conn.send(status_batch, now);
                        progress.has_sent_login_success = true;
                        log::info!(
                            "[Bedrock Login] PlayStatus (0x02, status=0 / LoginSuccess) enviado a {}",
                            peer_addr
                        );
                    }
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
                        if let Ok(reg) = pack_registry().lock() {
                            for pid in &raw_requested {
                                if let Some(pack) = reg.find_by_id(pid) {
                                    let info_pkt =
                                        crate::packs::build_v2225_resource_pack_data_info_bytes(
                                            pack,
                                        );
                                    send_session_batch(conn, session, progress, &[info_pkt], now);
                                    sent_info = true;
                                }
                            }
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
                                    if let Ok(reg) = pack_registry().lock() {
                                        for pid in &requested_ids {
                                            if let Some(pack) = reg.find_by_id(pid) {
                                                let info_pkt = crate::packs::build_v2225_resource_pack_data_info_bytes(pack);
                                                send_session_batch(
                                                    conn,
                                                    session,
                                                    progress,
                                                    &[info_pkt],
                                                    now,
                                                );
                                                sent_info = true;
                                            }
                                        }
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
                        if let Ok(reg) = pack_registry().lock() {
                            if let Some(pack) = reg.find_by_id(&pack_id) {
                                if let Some(chunk_pkt) =
                                    crate::packs::build_v2225_resource_pack_chunk_data_bytes(
                                        pack, chunk_idx,
                                    )
                                {
                                    send_session_batch(conn, session, progress, &[chunk_pkt], now);
                                }
                            }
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
                            let _ = prewarm_spawn_ring(progress.dimension, 0, 0);
                            queued_total = queue_spawn_chunks(progress);
                            immediate_sent = pump_pending_chunks_batch(
                                conn, session, progress, peer_addr, now, 9,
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
                        let yaw_r = input.yaw.to_radians();
                        let pitch_r = input.pitch.to_radians();
                        let cp = pitch_r.cos();
                        progress.look_dir = (-yaw_r.sin() * cp, -pitch_r.sin(), yaw_r.cos() * cp);
                        progress.shield.tick();
                        if progress.elytra.gliding {
                            let mut vx = input.x - prev_x;
                            let mut vy = 0.0f32;
                            let mut vz = input.z - prev_z;
                            let kinetic = progress.elytra.step_glide(
                                &mut progress.inventory,
                                false,
                                &mut vx,
                                &mut vy,
                                &mut vz,
                                false,
                            );
                            if kinetic > 0.0 {
                                let _ = apply_player_damage_with_shield_and_totem(
                                    progress,
                                    (input.x, input.z),
                                    kinetic,
                                    false,
                                    true,
                                );
                            }
                        }
                        if let Some(bad_omen) = progress
                            .survival
                            .effects
                            .get(crate::effects::EffectKind::BadOmen)
                        {
                            let v = crate::structures::locate_nearest_structure(
                                12345,
                                crate::structures::StructureKind::Village,
                                input.x.floor() as i32,
                                input.z.floor() as i32,
                            );
                            let dx = v.block_x - input.x.floor() as i32;
                            let dz = v.block_z - input.z.floor() as i32;
                            if dx * dx + dz * dz <= 64 * 64 {
                                progress
                                    .survival
                                    .effects
                                    .remove(crate::effects::EffectKind::BadOmen);
                                if let (Ok(mut rm), Ok(mut ew)) =
                                    (raid_manager().lock(), entity_world().lock())
                                {
                                    if let Some(_rid) = rm.start_raid(
                                        (v.block_x, v.block_y, v.block_z),
                                        bad_omen.amplifier.saturating_add(1),
                                        &mut ew,
                                    ) {
                                        if let Some((bar_id, title, pct)) = rm.raid_boss_bar_info()
                                        {
                                            publish_broadcast(
                                                crate::bosses::build_v2225_boss_event_bytes(
                                                    bar_id as i64,
                                                    0,
                                                    &title,
                                                    pct,
                                                ),
                                            );
                                        }
                                    }
                                }
                            }
                        }
                        if let Ok(mut ew) = entity_world().lock() {
                            ew.set_player_look(peer_addr, input.yaw, input.pitch);
                        }
                        if progress.remote_entity_id == 0 {
                            progress.remote_entity_id = allocate_remote_entity_id();
                        }
                        // Física Bedrock + colisión AABB contra ChunkStore.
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
                                    let _ = prewarm_spawn_ring(target_dim, tx, tz);
                                    progress.dimension = target_dim;
                                    progress.survival.dimension = target_dim.as_i32();
                                    progress.portal_cooldown_ticks = 80;
                                    progress.last_position =
                                        (tx as f32 + 0.5, ty as f32 + 1.62, tz as f32 + 0.5);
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
                                    {
                                        let base_cx = tx.div_euclid(16);
                                        let base_cz = tz.div_euclid(16);
                                        let mut snaps = Vec::with_capacity(9);
                                        if let Ok(store) = store_for_dimension(target_dim).lock() {
                                            for dx in -1..=1 {
                                                for dz in -1..=1 {
                                                    let (cx, cz) = (base_cx + dx, base_cz + dz);
                                                    snaps.push((
                                                        cx,
                                                        cz,
                                                        store.snapshot_chunk_build(cx, cz),
                                                    ));
                                                }
                                            }
                                        }
                                        for (cx, cz, snap) in snaps {
                                            let payload = snap.build_chunk_payload_for_dim(
                                                DEFAULT_SPAWN_BIOME_ID,
                                                target_dim.as_i32(),
                                            );
                                            if let Ok(pkt) = build_v2225_level_chunk_packet_for_dim(
                                                cx,
                                                cz,
                                                target_dim.as_i32(),
                                                payload,
                                            ) {
                                                progress.sent_chunks.insert((cx, cz));
                                                publish_to(BroadcastTarget::Only(peer_addr), pkt);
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
                    let wb = current_world_base();
                    let world_id = crate::storage::active_world_id(&wb, &level_name);
                    let wdir = crate::storage::world_dir(&wb, &world_id);
                    let pkey = if progress.player_name.trim().is_empty() {
                        format!("{:?}", progress.player_uuid)
                    } else {
                        progress.player_name.clone()
                    };
                    if let Some((saved_pos, saved_gm)) = crate::storage::load_player_data_full(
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
                        progress.game_mode = crate::config::GameMode::from_u8(saved_gm);
                        if let Some((px, py, pz)) = saved_pos {
                            if px.is_finite() && py.is_finite() && pz.is_finite() {
                                progress.last_position = (px, py, pz);
                                progress.physics.feet_y = py - 1.62;
                            }
                        }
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
                            if !handle_player_survival_command(&cmd.command, progress, peer_addr)
                                && !handle_world_command(&cmd.command, peer_addr)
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
                        Ok((4, target)) => {
                            let is_villager = entity_world()
                                .lock()
                                .ok()
                                .and_then(|ew| {
                                    ew.list()
                                        .into_iter()
                                        .find(|m| m.runtime_id == target)
                                        .map(|m| m.entity_type.contains("villager"))
                                })
                                .unwrap_or(false);
                            if is_villager {
                                if let Ok(mut reg) = trade_registry().lock() {
                                    let vm = reg.session_mut(peer_addr, target);
                                    let trade_pkt = crate::trading::build_v2225_update_trade_bytes(
                                        target as i64,
                                        progress.remote_entity_id.max(1) as i64,
                                        2,
                                        vm.profession,
                                        vm.level,
                                        &vm.offers,
                                        vm.cured_discount,
                                    );
                                    send_session_batch(conn, session, progress, &[trade_pkt], now);
                                }
                            } else {
                                log::info!(
                                    "[Bedrock Inventory] Interact acción=4 target={} de {} (sin manejar)",
                                    target,
                                    peer_addr
                                );
                            }
                        }
                        Ok((action, target)) => log::info!(
                            "[Bedrock Inventory] Interact acción={} target={} de {} (sin manejar)",
                            action,
                            target,
                            peer_addr
                        ),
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
                                            } else if let Some(pkts) = open_container_on_click_block(
                                                progress,
                                                clicked_block,
                                                (pos.x, pos.y, pos.z),
                                            ) {
                                                for pkt in pkts {
                                                    publish_to(
                                                        BroadcastTarget::Only(peer_addr),
                                                        pkt,
                                                    );
                                                }
                                                container_handled = true;
                                            }

                                            let obsidian_id =
                                                block_state_hash_nbtx("minecraft:obsidian");
                                            let held_id = use_item.held_item.network_id as i32;
                                            let lit_portal = if (held_id == 259 || held_id == 299)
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
                                            let lit_end_portal = if held_id == 381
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
                                            } else {
                                                let rs_res = if let (Ok(mut store), Ok(mut rs)) = (
                                                    store_for_dimension(progress.dimension).lock(),
                                                    redstone_engine_for_dim(progress.dimension)
                                                        .lock(),
                                                ) {
                                                    Some(rs.on_player_interact(
                                                        &mut store,
                                                        (pos.x, pos.y, pos.z),
                                                    ))
                                                } else {
                                                    None
                                                };
                                                if let Some((ok, updates)) = rs_res {
                                                    if ok {
                                                        broadcast_redstone_updates_in_dim(
                                                            progress.dimension,
                                                            updates,
                                                        );
                                                        let _ = emit_sculk_vibration_in_dim(
                                                            progress.dimension,
                                                            (pos.x, pos.y, pos.z),
                                                            crate::copper_sculk::VibrationKind::EntityInteract,
                                                        );
                                                    }
                                                    ok
                                                } else {
                                                    false
                                                }
                                            };
                                            if !interacted && use_item.held_item.network_id != 0 {
                                                // `block_runtime_id` es el bloque apuntado, no el
                                                // seleccionado. Resolvemos el ítem por su id de red
                                                // (el que enviamos en InventoryContent).
                                                let held = use_item.held_item.network_id as i32;
                                                let place_id = STARTER_ITEMS
                                                    .iter()
                                                    .find(|(_, id, is_block)| {
                                                        *id == held && *is_block
                                                    })
                                                    .map(|(name, _, _)| block_state_hash_nbtx(name))
                                                    .unwrap_or(use_item.held_item.block_runtime_id);
                                                if place_id != 0 {
                                                    let (dx, dy, dz) = face_offset(use_item.face);
                                                    let (px, py, pz) =
                                                        (pos.x + dx, pos.y + dy, pos.z + dz);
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
                                        TransactionUseItemActionType::ClickAir => {
                                            let held_id = use_item.held_item.network_id as i32;
                                            if held_id == 300 || held_id == 261 {
                                                spawn_player_arrow(progress, 0.0, 0.2, 1.5);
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
                                    let attacker_xz =
                                        (progress.last_position.0, progress.last_position.2);
                                    let melee_dmg = crate::tools::effective_melee_damage(
                                        &progress.inventory.held_item(),
                                    );
                                    let mob_hit = if let Ok(mut ew) = entity_world().lock() {
                                        let info = ew.get(target_id);
                                        if let Some((dead, rem)) =
                                            ew.damage_mob(target_id, melee_dmg)
                                        {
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
                                            publish_broadcast(build_v2225_set_actor_motion_bytes(
                                                target_id,
                                                kx,
                                                ky,
                                                kz,
                                                progress.movement_tick,
                                            ));
                                            if dead {
                                                progress.survival.add_xp(5);
                                                if progress.survival.take_dirty_attributes() {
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
                                                    mob_type_to_drop_item(&m.entity_type);
                                                spawn_drop_and_broadcast(
                                                    net_id,
                                                    block_rid,
                                                    count,
                                                    (m.x, m.y + 0.5, m.z),
                                                    (0.0, 0.2, 0.0),
                                                    10,
                                                );
                                            }
                                        }
                                    } else if target_id != 0
                                        && target_id != progress.remote_entity_id
                                    {
                                        // Posible golpe PvP a otro jugador conectado; se aplica en el tick 20 TPS.
                                        if let Ok(mut q) = pending_pvp_hits().lock() {
                                            q.push((target_id, attacker_xz, melee_dmg));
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
                            let feet = crate::runtime::world_io::current_world_spawn_y();
                            publish_to(
                                BroadcastTarget::Only(peer_addr),
                                build_v2225_respawn_bytes(
                                    (0.0, feet as f32 + crate::physics::PLAYER_EYE_HEIGHT, 0.0),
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

                // P1: ItemStackRequest (0x93) -> ItemStackResponse (0x94) + Contenedores/Crafteo/Drops
                0x93 => {
                    progress.last_packet_name = "ItemStackRequest".to_string();
                    if let Some((packets, dropped)) =
                        process_item_stack_request_for_player(progress, &pkt.body)
                    {
                        for p in packets {
                            publish_to(BroadcastTarget::Only(peer_addr), p);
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

                // P1: BookEdit (0x61) -> edición acotada y firmado de libros
                0x61 => {
                    progress.last_packet_name = "BookEdit".to_string();
                    if let Some(act) = crate::maps_books::parse_book_edit_payload(&pkt.body) {
                        let mut book = crate::maps_books::EditableBook::default();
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

                // P1: MobEquipment (0x1f) -> actualizar hotbar seleccionado
                0x1f => {
                    progress.last_packet_name = "MobEquipment".to_string();
                    if let Some(&slot) = pkt.body.last() {
                        if slot < 9 {
                            progress.inventory.selected_hotbar_slot = slot;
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
