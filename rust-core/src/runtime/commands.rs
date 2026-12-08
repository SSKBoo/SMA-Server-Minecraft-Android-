#![allow(unused_imports)]
use super::*;

pub fn execute_console_command(cmd: &str) -> String {
    let trimmed = cmd.trim();
    if trimmed.is_empty() {
        return "Comando vacío.".to_string();
    }
    let world_base = current_world_base();
    if trimmed.eq_ignore_ascii_case("/help") || trimmed == "?" {
        return "[Console] Comandos: /help, /say <msg>, /save, /backup, /time <day|noon|night|midnight|n>, /weather <clear|rain|thunder>, /gamemode <mode> [player], /tp <player> <x> <y> <z>, /op <player>, /deop <player>, /kick <player>, /allowlist <add|remove|list|on|off> [player], /tickingarea <add|remove|list>, /reload, /seed, /list, /lab ...".to_string();
    }
    if let Some(rest) = trimmed.strip_prefix("/say") {
        let msg = rest.trim();
        if !msg.is_empty() {
            publish_broadcast(build_v2225_raw_text_bytes(&format!("[Server] {}", msg)));
            return format!("[Console] Anunciado: {}", msg);
        }
    }
    if trimmed.eq_ignore_ascii_case("/save") || trimmed.eq_ignore_ascii_case("/save-all") {
        let n = save_world_overrides(&world_base);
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
    if let Some(rest) = trimmed.strip_prefix("/weather") {
        let arg = rest.trim().to_ascii_lowercase();
        let kind = match arg.as_str() {
            "clear" => Some(crate::weather::WeatherKind::Clear),
            "rain" => Some(crate::weather::WeatherKind::Rain),
            "thunder" => Some(crate::weather::WeatherKind::Thunder),
            _ => None,
        };
        if let Some(wkind) = kind {
            let pkts = weather_state()
                .lock()
                .map(|mut ws| ws.set_weather(wkind, None))
                .unwrap_or_default();
            for pkt in pkts {
                publish_broadcast(pkt);
            }
            return format!("[Console] Clima cambiado a {}.", wkind.as_str());
        }
        return "[Console] Uso: /weather <clear|rain|thunder>".to_string();
    }
    if trimmed.eq_ignore_ascii_case("/seed") {
        let seed = server_config()
            .lock()
            .map(|c| c.level_seed)
            .unwrap_or(12345);
        return format!("[Console] Semilla del mundo: {}", seed);
    }
    if trimmed.eq_ignore_ascii_case("/reload") {
        if !world_base.trim().is_empty() {
            // B-02: limpiar una sola vez al inicio; los sub-reloads solo registran sus propios errores.
            crate::storage::clear_blueprint_parse_warning();
            let cfg = crate::config::ServerConfig::load_or_create(&world_base);
            if let Ok(mut g) = server_config().lock() {
                *g = cfg;
            }
            let _ = crate::packs::reload_active_packs(&world_base);
            let _ = crate::bdpack::reload_active_bdpacks(std::path::Path::new(&world_base));
            reload_world_stores(&world_base);
        }
        publish_broadcast(build_v2225_raw_text_bytes(
            "[Server] Packs y configuración recargados.",
        ));
        return "[Console] Packs, .bdpack y configuración recargados en caliente.".to_string();
    }
    if let Some(rest) = trimmed.strip_prefix("/op") {
        let target = rest.trim();
        if target.is_empty() {
            return "[Console] Uso: /op <jugador>".to_string();
        }
        let ok = set_op_level(&world_base, target, 4);
        return if ok {
            format!("[Console] {} ahora es OP (nivel 4).", target)
        } else {
            format!("[Console] No se pudo otorgar OP a {}.", target)
        };
    }
    if let Some(rest) = trimmed.strip_prefix("/deop") {
        let target = rest.trim();
        if target.is_empty() {
            return "[Console] Uso: /deop <jugador>".to_string();
        }
        let ok = set_op_level(&world_base, target, 0);
        return if ok {
            format!("[Console] Se retiró OP a {}.", target)
        } else {
            format!("[Console] No se pudo retirar OP a {}.", target)
        };
    }
    if let Some(rest) = trimmed.strip_prefix("/kick") {
        let mut parts = rest.split_whitespace();
        let Some(target) = parts.next() else {
            return "[Console] Uso: /kick <jugador> [motivo]".to_string();
        };
        let reason: String = parts.collect::<Vec<_>>().join(" ");
        let msg = if reason.is_empty() {
            format!("[Server] {} fue expulsado.", target)
        } else {
            format!("[Server] {} fue expulsado ({}).", target, reason)
        };
        if let Ok(mut map) = spawned_players().lock() {
            let key = map
                .iter()
                .find(|(_, info)| info.name.eq_ignore_ascii_case(target))
                .map(|(addr, _)| *addr);
            if let Some(addr) = key {
                map.remove(&addr);
            }
        }
        publish_broadcast(build_v2225_raw_text_bytes(&msg));
        return format!("[Console] {}", msg);
    }
    if let Some(rest) = trimmed.strip_prefix("/gamemode") {
        let parts: Vec<_> = rest.split_whitespace().collect();
        let Some(mode_raw) = parts.first().copied() else {
            return "[Console] Uso: /gamemode <survival|creative|adventure|spectator> [jugador]"
                .to_string();
        };
        let Some(gm) = crate::config::GameMode::from_str_name(mode_raw) else {
            return format!("[Console] Modo de juego inválido: {}", mode_raw);
        };
        let gm_label = match gm {
            crate::config::GameMode::Survival => "survival",
            crate::config::GameMode::Creative => "creative",
            crate::config::GameMode::Adventure => "adventure",
            crate::config::GameMode::Spectator => "spectator",
        };
        if let Some(player) = parts.get(1) {
            publish_broadcast(build_v2225_raw_text_bytes(&format!(
                "[Server] Modo de {} -> {}",
                player, gm_label
            )));
            return format!(
                "[Console] Modo de {} ajustado a {} ({}).",
                player,
                gm_label,
                gm.as_i32()
            );
        }
        if let Ok(mut cfg) = server_config().lock() {
            cfg.gamemode = gm_label.to_string();
            let _ = cfg.save(&world_base);
        }
        return format!(
            "[Console] Modo de juego por defecto -> {} ({}).",
            gm_label,
            gm.as_i32()
        );
    }
    if let Some(rest) = trimmed.strip_prefix("/tp") {
        let parts: Vec<_> = rest.split_whitespace().collect();
        if parts.len() == 4 {
            if let (Ok(x), Ok(y), Ok(z)) = (
                parts[1].parse::<f32>(),
                parts[2].parse::<f32>(),
                parts[3].parse::<f32>(),
            ) {
                if let Ok(mut map) = spawned_players().lock() {
                    if let Some((_, info)) = map
                        .iter_mut()
                        .find(|(_, info)| info.name.eq_ignore_ascii_case(parts[0]))
                    {
                        info.x = x;
                        info.y = y;
                        info.z = z;
                    }
                }
                publish_broadcast(build_v2225_raw_text_bytes(&format!(
                    "[Server] {} teletransportado a ({:.1}, {:.1}, {:.1})",
                    parts[0], x, y, z
                )));
                return format!(
                    "[Console] Teletransportado {} a ({:.1}, {:.1}, {:.1}).",
                    parts[0], x, y, z
                );
            }
        }
        return "[Console] Uso: /tp <jugador> <x> <y> <z>".to_string();
    }
    if let Some(rest) = trimmed.strip_prefix("/allowlist") {
        let parts: Vec<_> = rest.split_whitespace().collect();
        match parts
            .first()
            .copied()
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("add") if parts.len() >= 2 => {
                if let Ok(mut al) = allow_list().lock() {
                    al.add(parts[1]);
                    let _ = al.save(&world_base);
                }
                return format!("[Console] Añadido {} a la allowlist.", parts[1]);
            }
            Some("remove") if parts.len() >= 2 => {
                if let Ok(mut al) = allow_list().lock() {
                    al.remove(parts[1]);
                    let _ = al.save(&world_base);
                }
                return format!("[Console] Eliminado {} de la allowlist.", parts[1]);
            }
            Some("on") => {
                if let Ok(mut cfg) = server_config().lock() {
                    cfg.allow_list = true;
                    let _ = cfg.save(&world_base);
                }
                return "[Console] Allowlist activada.".to_string();
            }
            Some("off") => {
                if let Ok(mut cfg) = server_config().lock() {
                    cfg.allow_list = false;
                    let _ = cfg.save(&world_base);
                }
                return "[Console] Allowlist desactivada.".to_string();
            }
            Some("list") => {
                let names = allow_list()
                    .lock()
                    .map(|al| al.names_sorted().join(", "))
                    .unwrap_or_default();
                return format!(
                    "[Console] Allowlist: {}",
                    if names.is_empty() { "(vacía)" } else { &names }
                );
            }
            _ => return "[Console] Uso: /allowlist <add|remove|list|on|off> [jugador]".to_string(),
        }
    }
    if let Some(rest) = trimmed.strip_prefix("/tickingarea") {
        let parts: Vec<_> = rest.split_whitespace().collect();
        return match parts.first().copied() {
            Some("add") if parts.len() >= 6 => {
                let name = parts[1];
                let cx1 = parts[2].parse::<i32>().unwrap_or(0).div_euclid(16);
                let cz1 = parts[3].parse::<i32>().unwrap_or(0).div_euclid(16);
                let cx2 = parts[4].parse::<i32>().unwrap_or(0).div_euclid(16);
                let cz2 = parts[5].parse::<i32>().unwrap_or(0).div_euclid(16);
                ticking_areas()
                    .lock()
                    .map(|mut mgr| match mgr.add(name, 0, cx1, cz1, cx2, cz2) {
                        Ok(area) => format!(
                            "[Console] TickingArea '{}' ({},{}..={},{}).",
                            area.name, area.min_cx, area.min_cz, area.max_cx, area.max_cz
                        ),
                        Err(e) => format!("[Console] {}", e),
                    })
                    .unwrap_or_else(|_| "[Console] TickingArea ocupado.".to_string())
            }
            Some("remove") if parts.len() >= 2 => {
                let removed = ticking_areas()
                    .lock()
                    .map(|mut mgr| mgr.remove(parts[1]))
                    .unwrap_or(false);
                format!(
                    "[Console] TickingArea '{}' eliminada={}.",
                    parts[1], removed
                )
            }
            Some("list") => {
                let names: Vec<String> = ticking_areas()
                    .lock()
                    .map(|mgr| {
                        mgr.list()
                            .iter()
                            .map(|a| format!("{}(d{})", a.name, a.dim_id))
                            .collect()
                    })
                    .unwrap_or_default();
                format!(
                    "[Console] TickingAreas: {}",
                    if names.is_empty() {
                        "(ninguna)".to_string()
                    } else {
                        names.join(", ")
                    }
                )
            }
            _ => "[Console] Uso: /tickingarea <add|remove|list> ...".to_string(),
        };
    }
    if let Some(rest) = trimmed.strip_prefix("/lab") {
        let wid = active_world_id_for_runtime();
        let hw = current_hardware_profile();
        return experimental_lab()
            .lock()
            .map(|mut lab| {
                lab.dispatch_lab_command(
                    &world_base,
                    &wid,
                    4,
                    rest,
                    hw,
                    crate::experimental::chat_bridge::Lang::Es,
                )
            })
            .unwrap_or_else(|_| "ExperimentalLab ocupado.".to_string());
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
    format!(
        "[Console] Comando no reconocido o sin objetivo: {}",
        trimmed
    )
}

pub(crate) fn peer_op_level(world_base: &str, peer_addr: SocketAddr) -> u8 {
    let player_name = spawned_players()
        .lock()
        .ok()
        .and_then(|m| m.get(&peer_addr).map(|p| p.name.clone()));
    let ops_path = crate::config::OpList::ops_path(world_base);
    if ops_path.exists() {
        let ops = crate::config::OpList::load(world_base);
        return player_name.as_deref().map(|n| ops.level_of(n)).unwrap_or(0);
    }
    // Si no existe ops.json aún, permitir únicamente administración desde loopback local.
    let is_loopback = match peer_addr.ip() {
        std::net::IpAddr::V4(v4) => v4.is_loopback(),
        std::net::IpAddr::V6(v6) => {
            v6.is_loopback() || v6.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback())
        }
    };
    if is_loopback {
        4
    } else {
        0
    }
}

pub(crate) fn is_peer_op(world_base: &str, peer_addr: SocketAddr) -> bool {
    peer_op_level(world_base, peer_addr) >= 2
}

/// Maneja comandos de supervivencia (`/heal`, `/kill`) con acceso directo a `SessionProgress`.
pub(crate) fn handle_player_survival_command(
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
        {
            let mut snaps = Vec::with_capacity(9);
            if let Ok(store) = store_for_dimension(target_dim).lock() {
                for cx in -1..=1 {
                    for cz in -1..=1 {
                        snaps.push((cx, cz, store.snapshot_chunk_build(cx, cz)));
                    }
                }
            }
            for (cx, cz, snap) in snaps {
                let payload =
                    snap.build_chunk_payload_for_dim(DEFAULT_SPAWN_BIOME_ID, target_dim.as_i32());
                if let Ok(pkt) =
                    build_v2225_level_chunk_packet_for_dim(cx, cz, target_dim.as_i32(), payload)
                {
                    publish_to(BroadcastTarget::Only(peer_addr), pkt);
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
    if let Some(rest) = trimmed.strip_prefix("/gamemode") {
        let world_base = current_world_base();
        if peer_op_level(&world_base, peer_addr)
            < crate::config::required_op_level_for_command("/gamemode")
        {
            send_server_chat(peer_addr, "Permiso denegado: requiere nivel OP 2.");
            return true;
        }
        if let Some(gm) = crate::config::GameMode::from_str_name(rest) {
            progress.game_mode = gm;
            send_server_chat(peer_addr, &format!("Gamemode actualizado a {:?}.", gm));
        } else {
            send_server_chat(
                peer_addr,
                "Uso: /gamemode <survival|creative|adventure|spectator>",
            );
        }
        return true;
    }
    if let Some(rest) = trimmed.strip_prefix("/trade") {
        let idx: usize = rest.trim().parse().unwrap_or(0);
        let trade_res = trade_registry()
            .lock()
            .map(|mut reg| {
                reg.session_mut(peer_addr, 0)
                    .trade(&mut progress.inventory, idx)
            })
            .unwrap_or(crate::trading::TradeResult::InvalidOffer);
        if trade_res == crate::trading::TradeResult::Success {
            if let Some(msg) = progress.survival.advancements.grant(
                crate::advancements::AdvancementId::WhatADeal,
                &progress.player_name,
            ) {
                send_server_chat(peer_addr, &msg);
            }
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
        let px = progress.last_position.0.floor() as i32;
        let py = progress.last_position.1.floor() as i32;
        let pz = progress.last_position.2.floor() as i32;
        let biome_id = store_for_dimension(progress.dimension)
            .lock()
            .map(|s| s.biome_at_3d(px, py, pz))
            .unwrap_or(1);
        let label = crate::world::biome_id_name(biome_id);
        send_server_chat(
            peer_addr,
            &format!(
                "Bioma actual en {:?} ({}, {}, {}): {} (id={})",
                progress.dimension, px, py, pz, label, biome_id
            ),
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
            if !s.is_empty() && s.network_id == 266 {
                s.count -= 1;
                if s.count == 0 {
                    *s = crate::inventory::InvSlot::empty();
                }
                consumed_gold = true;
                break;
            }
        }
        if !consumed_gold {
            send_server_chat(peer_addr, "Necesitas 1 lingote de oro (266) para /barter.");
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
                progress.inventory.give_item(266, 1, 0);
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
        if peer_op_level(&current_world_base(), peer_addr)
            < crate::config::required_op_level_for_command("/reload")
        {
            send_server_chat(
                peer_addr,
                "Permiso denegado: se requiere operador nivel 4 (ops.json).",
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
pub(crate) fn handle_world_command(message: &str, peer_addr: SocketAddr) -> bool {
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
        || trimmed.starts_with("/weather")
        || trimmed.starts_with("/allowlist")
        || trimmed.starts_with("/lab");
    let req_lvl = crate::config::required_op_level_for_command(trimmed);
    if req_lvl > 0 && peer_op_level(&world_base, peer_addr) < req_lvl {
        send_server_chat(
            peer_addr,
            &format!(
                "Permiso denegado: requiere operador nivel {} (ops.json).",
                req_lvl
            ),
        );
        return true;
    }
    if is_admin_cmd && !is_peer_op(&world_base, peer_addr) {
        send_server_chat(
            peer_addr,
            "Permiso denegado: se requiere operador (ops.json).",
        );
        return true;
    }
    if let Some(rest) = trimmed.strip_prefix("/lab") {
        let wid = active_world_id_for_runtime();
        let op_lvl = peer_op_level(&world_base, peer_addr);
        let hw = current_hardware_profile();
        let reply = experimental_lab()
            .lock()
            .map(|mut lab| {
                lab.dispatch_lab_command(
                    &world_base,
                    &wid,
                    op_lvl,
                    rest,
                    hw,
                    crate::experimental::chat_bridge::Lang::Es,
                )
            })
            .unwrap_or_else(|_| "ExperimentalLab ocupado.".to_string());
        send_server_chat(peer_addr, &reply);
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
                invalidate_chunk_cache_block(0, x, z);
                crate::bridge::cross_play_bus().publish(crate::bridge::UnifiedEvent::BlockUpdate {
                    x,
                    y,
                    z,
                    bedrock_id: norm_id,
                    java_state_id: crate::bridge::bedrock_to_java_block(norm_id),
                    origin: crate::bridge::ClientEdition::Bedrock,
                    actor_entity_id: None,
                });
                broadcast_redstone_updates(rs_updates);
                invalidate_chunk_cache_block(0, x, z);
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
    if let Some(rest) = trimmed.strip_prefix("/tickingarea") {
        let parts: Vec<_> = rest.split_whitespace().collect();
        let reply = match parts.first().copied() {
            Some("add") if parts.len() >= 6 => {
                let name = parts[1];
                let cx1 = parts[2].parse::<i32>().unwrap_or(0).div_euclid(16);
                let cz1 = parts[3].parse::<i32>().unwrap_or(0).div_euclid(16);
                let cx2 = parts[4].parse::<i32>().unwrap_or(0).div_euclid(16);
                let cz2 = parts[5].parse::<i32>().unwrap_or(0).div_euclid(16);
                match ticking_areas().lock() {
                    Ok(mut mgr) => match mgr.add(name, 0, cx1, cz1, cx2, cz2) {
                        Ok(area) => format!(
                            "TickingArea '{}' agregada: chunks ({},{})..({},{})",
                            area.name, area.min_cx, area.min_cz, area.max_cx, area.max_cz
                        ),
                        Err(e) => e,
                    },
                    Err(_) => "Error accediendo a tickingareas.".to_string(),
                }
            }
            Some("remove") if parts.len() >= 2 => {
                let removed = ticking_areas()
                    .lock()
                    .map(|mut mgr| mgr.remove(parts[1]))
                    .unwrap_or(false);
                if removed {
                    format!("TickingArea '{}' eliminada.", parts[1])
                } else {
                    format!("No existe la TickingArea '{}'.", parts[1])
                }
            }
            Some("list") | None => match ticking_areas().lock() {
                Ok(mgr) => {
                    let areas = mgr.list();
                    if areas.is_empty() {
                        format!("Sin TickingAreas activas (máx {}).", mgr.max_areas())
                    } else {
                        let items: Vec<String> = areas
                            .iter()
                            .map(|a| {
                                format!(
                                    "{}[dim={},({},{})..({},{})]",
                                    a.name, a.dim_id, a.min_cx, a.min_cz, a.max_cx, a.max_cz
                                )
                            })
                            .collect();
                        format!(
                            "TickingAreas ({}/{}): {}",
                            areas.len(),
                            mgr.max_areas(),
                            items.join(", ")
                        )
                    }
                }
                Err(_) => "Error leyendo tickingareas.".to_string(),
            },
            _ => "Uso: /tickingarea <add <nombre> <x1> <z1> <x2> <z2> | remove <nombre> | list>"
                .to_string(),
        };
        send_server_chat(peer_addr, &reply);
        return true;
    }
    if let Some((w_kind, w_dur)) = crate::weather::WeatherState::parse_weather_command(message) {
        if let Ok(mut ws) = weather_state().lock() {
            for pkt in ws.set_weather(w_kind, w_dur) {
                publish_broadcast(pkt);
            }
        }
        send_server_chat(
            peer_addr,
            &format!("Clima actualizado a {}", w_kind.as_str()),
        );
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
    false
}
