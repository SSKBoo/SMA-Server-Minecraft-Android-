use bedrock_android_core::backup::{create_cas_backup, surgical_rollback};
use bedrock_android_core::block_catalog::block_state_hash_nbtx;
use bedrock_android_core::claims_rstar::{ClaimsIndex, ZoneKind};
use bedrock_android_core::containers::ContainerStore;
use bedrock_android_core::drops::DropWorld;
use bedrock_android_core::entities::EntityWorld;
use bedrock_android_core::lab::{auto_sanitize_safe, LabEngine, PrebuiltTemplate};
use bedrock_android_core::living_world::LivingWorldState;
use bedrock_android_core::mesh_tunnel::{
    MeshKeypair, MuxFrame, NoiseTunnelSession, FRAME_KIND_FEC_SHARD,
};
use bedrock_android_core::party_mode::PartyModeEngine;
use bedrock_android_core::retroforge::{
    build_stun_binding_request, build_stun_binding_response, encode_fec_xor_group,
    generate_ed25519_identity, parse_stun_binding_response, sign_disco, verify_disco,
    FecXorDecoder, FecXorPacket, HelperRole, HostWorldPolicy,
};
use bedrock_android_core::tactical_ai::{TacticalSquadCoordinator, TacticalUnitContext};
use bedrock_android_core::vesta::VestaFilter;
use bedrock_android_core::wfc_dungeons::{generate_wfc_dungeon, stamp_wfc_dungeon};
use bedrock_android_core::world::ChunkStore;
use std::net::SocketAddr;
use std::time::{SystemTime, UNIX_EPOCH};

fn emit_ndjson(step: &str, bot: &str, ok: bool, detail: &str) {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let line = serde_json::json!({
        "ts_ms": ts,
        "step": step,
        "bot": bot,
        "ok": ok,
        "detail": detail,
    });
    println!("{}", line);
}

fn main() {
    let mut failures = 0usize;

    // 1. Handshake Noise + verify_disco Ed25519 + STUN + HostWorldPolicy entre BotAlpha (Host) y BotBeta (Helper/Client)
    let k_alpha = MeshKeypair::generate();
    let k_beta = MeshKeypair::generate();
    let psk = [0x77u8; 32];
    let tunnel_ok = NoiseTunnelSession::handshake_pair_for_test(&k_beta, &k_alpha, &psk).is_ok();
    if !tunnel_ok {
        failures += 1;
    }
    emit_ndjson(
        "noise_handshake",
        "BotAlpha<->BotBeta",
        tunnel_ok,
        "Noise_IKpsk2 transport",
    );

    let tx = [0xAAu8; 12];
    let _req = build_stun_binding_request(tx);
    let mapped: SocketAddr = "203.0.113.10:19150".parse().unwrap();
    let stun_resp = build_stun_binding_response(tx, mapped);
    let stun_ok = parse_stun_binding_response(&stun_resp, &tx) == Some(mapped);
    if !stun_ok {
        failures += 1;
    }
    emit_ndjson("retroforge_stun", "BotBeta", stun_ok, &mapped.to_string());

    let sk_beta = generate_ed25519_identity();
    let now_s = 1_750_000_000u64;
    let beacon = sign_disco(
        &sk_beta,
        "BotBeta",
        "lab_qa_world",
        vec![mapped.to_string()],
        HelperRole::ChunkHelper,
        now_s,
    );
    let disco_ok = verify_disco(&beacon, now_s + 2).is_ok()
        && HostWorldPolicy::default()
            .evaluate_join(&beacon, 1, now_s + 2)
            .is_ok();
    if !disco_ok {
        failures += 1;
    }
    emit_ndjson(
        "retroforge_verify_disco",
        "BotAlpha",
        disco_ok,
        "Ed25519 ChunkHelper verified",
    );

    // 2. FEC XOR recovery over encrypted stream
    let (mut s_beta, mut s_alpha) =
        NoiseTunnelSession::handshake_pair_for_test(&k_beta, &k_alpha, &psk).unwrap();
    let batch: [&[u8]; 3] = [b"chunk(0,0)", b"chunk(0,1)", b"chunk(1,0)"];
    let shards = encode_fec_xor_group(1, &batch);
    let mut dec = FecXorDecoder::default();
    let mut recovered_all = false;
    for s in [&shards[0], &shards[2], &shards[3]] {
        let enc = s_beta
            .encrypt_frame(
                &MuxFrame {
                    kind: FRAME_KIND_FEC_SHARD,
                    flags: 0,
                    stream_id: 1,
                    payload: s.encode(),
                }
                .encode(),
            )
            .unwrap();
        let dec_frame = MuxFrame::decode(&s_alpha.decrypt_frame(&enc).unwrap()).unwrap();
        let fec_pkt = FecXorPacket::decode(&dec_frame.payload).unwrap();
        if let Some(out) = dec.push(fec_pkt) {
            recovered_all = out.len() == 3 && out[1] == batch[1];
        }
    }
    if !recovered_all {
        failures += 1;
    }
    emit_ndjson(
        "retroforge_fec_xor",
        "BotBeta->BotAlpha",
        recovered_all,
        "Recovered lost shard #1",
    );

    // 3. Vesta aho-corasick + /lab build/undo + Hibernation <50 ms + CAS BLAKE3 + thermal watchdog
    let mut vesta = VestaFilter::default();
    let v_ok = vesta.inspect_text(None, "Hola BotAlpha!").allowed
        && !vesta.inspect_text(None, "${jndi:ldap://x}").allowed;
    if !v_ok {
        failures += 1;
    }
    emit_ndjson("vesta_filter", "BotBeta", v_ok, "Blocked payload injection");

    let tmp = std::env::temp_dir().join(format!("bdr_qa_harness_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let mut store = ChunkStore::flat_for_test(0, 1, 2);
    let mut lab = LabEngine::new();
    lab.experimental_enabled = true;
    let placed = lab.build_prebuilt(&mut store, PrebuiltTemplate::Arena, 0, 64, 0);
    let undo_ok = !placed.is_empty() && lab.undo_last(&mut store).is_some();
    store.set_block(2, 64, 2, block_state_hash_nbtx("minecraft:gold_block"));
    let hib = lab
        .hibernate_world(tmp.to_str().unwrap(), "qa_exp", 6000, &store)
        .unwrap();
    let hib_ok = hib.capture_us < 50_000;

    let exp_dir = LabEngine::resolve_lab_world_dir(tmp.to_str().unwrap(), "qa_exp").unwrap();
    std::fs::create_dir_all(&exp_dir).unwrap();
    std::fs::write(exp_dir.join("region.dat"), b"QA_REGION_V1").unwrap();
    let cas_dir = exp_dir.join("cas");
    let m1 = create_cas_backup(&exp_dir, &cas_dir, "qa1").unwrap();
    std::fs::write(exp_dir.join("region.dat"), b"CORRUPTED").unwrap();
    let rb = surgical_rollback(&cas_dir, &m1.snapshot_id, &exp_dir, &["region.dat"]).unwrap();
    let cas_ok = rb.verified_blake3 == 1
        && std::fs::read(exp_dir.join("region.dat")).unwrap() == b"QA_REGION_V1";
    let mut ew = EntityWorld::new();
    for i in 0..25 {
        let _ = ew.spawn_mob("minecraft:zombie", i as f32, 64.0, 0.0);
    }
    let mut dw = DropWorld::default();
    let therm = auto_sanitize_safe(85.0, 75, &mut ew, &mut dw);
    let lab_ok = undo_ok && hib_ok && cas_ok && therm.culled_mobs > 0;
    if !lab_ok {
        failures += 1;
    }
    emit_ndjson(
        "lab_hibernation_cas_thermal",
        "BotAlpha",
        lab_ok,
        &format!("hib_us={}, culled={}", hib.capture_us, therm.culled_mobs),
    );

    // 4. Ola 38: WFC Dungeon + Tactical AI + rstar Claims + LivingWorld + PartyMode
    let mut cs = ContainerStore::new();
    let layout = generate_wfc_dungeon(5, 5, 42);
    let (wfc_blocks, chests) = stamp_wfc_dungeon(&mut store, &mut cs, &layout, (40, 40, 40));
    let mut claims = ClaimsIndex::new();
    claims
        .create_claim(
            "BotAlpha",
            ZoneKind::PlayerClaim,
            0,
            [-16, 0, -16],
            [16, 255, 16],
        )
        .unwrap();
    let claims_ok = !claims.can_modify_block("BotBeta", 0, 0, 64, 0)
        && claims.can_modify_block("BotAlpha", 0, 0, 64, 0);
    let mut squad = TacticalSquadCoordinator::default();
    let (_act, vx, vz) = squad.decide_unit_vector(
        &TacticalUnitContext {
            runtime_id: 10,
            hp_ratio: 0.9,
            dist_to_target: 5.0,
            nearby_allies: 2,
            has_ranged: false,
            target_blocking: true,
        },
        0.0,
        0.0,
        5.0,
        0.0,
    );
    let mut lw = LivingWorldState::default();
    let season_msg = lw.on_day_advance(7).unwrap_or_default();
    let mut pm = PartyModeEngine::default();
    pm.enabled = true;
    let party_trig = pm.push_accelerometer(16.0, 14.0, 4.0, 5_000).triggered;

    let ola38_ok = wfc_blocks > 200
        && !chests.is_empty()
        && claims_ok
        && (vx * vx + vz * vz) > 0.1
        && season_msg.contains("Summer")
        && party_trig;
    if !ola38_ok {
        failures += 1;
    }
    emit_ndjson(
        "ola38_wfc_claims_ai_party",
        "BotAlpha+BotBeta",
        ola38_ok,
        &format!("wfc_blocks={}, chests={}", wfc_blocks, chests.len()),
    );

    let _ = std::fs::remove_dir_all(&tmp);
    emit_ndjson(
        "qa_summary",
        "Harness",
        failures == 0,
        &format!("failures={}", failures),
    );
    if failures > 0 {
        std::process::exit(1);
    }
}
