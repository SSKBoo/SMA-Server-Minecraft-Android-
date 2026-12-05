#![allow(unused_crate_dependencies)]

pub mod addons;
pub mod advancements;
pub mod anvil;
pub mod auth_online;
pub mod backup;
pub mod block_catalog;
pub mod bosses;
pub mod brewing;
pub mod bridge;
pub mod claims_rstar;
pub mod combat_mobility;
pub mod command_blocks;
pub mod config;
pub mod containers;
pub mod copper_sculk;
pub mod crafting;
pub mod datapacks;
pub mod dimensions;
pub mod drops;
pub mod effects;
pub mod enchanting;
pub mod entities;
pub mod exp_action_fx;
pub mod exp_bosses_plus;
pub mod exp_decor_villagers;
pub mod exp_dynamic_lights;
pub mod exp_farming_chef;
pub mod exp_hostiles_plus;
pub mod exp_living_skies;
pub mod exp_parkour_builder;
pub mod exp_protectors;
pub mod exp_wildlife_flora;
pub mod falling_blocks;
pub mod farming;
pub mod fishing;
pub mod fluids;
pub mod inventory;
pub mod item_catalog;
pub mod java_proto;
pub mod lab;
pub mod leveldb_store;
pub mod lighting;
pub mod living_world;
pub mod maps_books;
pub mod mesh_tunnel;
pub mod metrics;
pub mod net;
pub mod packs;
pub mod party_mode;
pub mod pathfinding;
pub mod perf;
pub mod physics;
pub mod plugins_wasm;
pub mod portals;
pub mod projectiles;
pub mod raids;
pub mod redstone;
pub mod retroforge;
pub mod runtime;
pub mod scheduler;
pub mod scoreboard;
pub mod script_engine;
pub mod storage;
pub mod structures;
pub mod survival;
pub mod tactical_ai;
pub mod tools;
pub mod trading;
pub mod vehicles;
pub mod vesta;
pub mod weather;
pub mod wfc_dungeons;
pub mod world;

use jni::objects::{GlobalRef, JByteArray, JClass, JObject, JString, JValue};
use jni::sys::{jboolean, jint, jstring, JNI_FALSE, JNI_TRUE, JNI_VERSION_1_6};
use jni::JNIEnv;
use std::path::PathBuf;
use std::sync::Arc;

#[no_mangle]
pub extern "system" fn JNI_OnLoad(
    _vm: *mut jni::sys::JavaVM,
    _reserved: *mut std::ffi::c_void,
) -> jint {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        runtime::init_android_logging();
        runtime::init_native_signal_handlers();
    }));
    JNI_VERSION_1_6
}

fn into_jstring_or_null(env: &JNIEnv, text: String) -> jstring {
    env.new_string(text)
        .map(JString::into_raw)
        .unwrap_or(std::ptr::null_mut())
}

fn get_jstring_safe(env: &mut JNIEnv, s: &JString) -> Option<String> {
    if s.is_null() {
        return None;
    }
    env.get_string(s).ok().map(Into::into)
}

/// Copia segura de `JByteArray` desde ART a `Vec<u8>` mediante `get_byte_array_region`.
/// Nunca usar `Vec::from_raw_parts` sobre punteros JNI de `get_array_elements`: ART es dueño
/// de esa memoria y llamar `free()` desde Rust dispara `SIGABRT`.
#[allow(dead_code)]
pub fn copy_jbyte_array_safe(env: &JNIEnv, array: &JByteArray) -> Result<Vec<u8>, String> {
    let len = env
        .get_array_length(array)
        .map_err(|e| format!("JNI get_array_length error: {}", e))?;
    if len <= 0 {
        return Ok(Vec::new());
    }
    let mut raw = vec![0i8; len as usize];
    env.get_byte_array_region(array, 0, &mut raw)
        .map_err(|e| format!("JNI get_byte_array_region error: {}", e))?;
    Ok(raw.into_iter().map(|b| b as u8).collect())
}

#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_registerCrashCallback(
    mut env: JNIEnv,
    _class: JClass,
    crash_log_path: JString,
    listener: JObject,
) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        runtime::init_android_logging();
        let path_str = get_jstring_safe(&mut env, &crash_log_path).unwrap_or_default();
        if !path_str.trim().is_empty() {
            runtime::set_crash_log_path(Some(PathBuf::from(path_str)));
        }

        if listener.is_null() {
            runtime::set_crash_event_hook(None);
            return;
        }
        let vm = match env.get_java_vm() {
            Ok(vm) => vm,
            Err(err) => {
                log::warn!(
                    "[RustJNI] No se pudo obtener JavaVM para callback de crash: {}",
                    err
                );
                return;
            }
        };
        let global_listener: GlobalRef = match env.new_global_ref(&listener) {
            Ok(r) => r,
            Err(err) => {
                log::warn!(
                    "[RustJNI] No se pudo fijar GlobalRef para listener de crash: {}",
                    err
                );
                return;
            }
        };
        runtime::set_crash_event_hook(Some(Arc::new(move |error_msg: &str| {
            if let Ok(mut attach_env) = vm.attach_current_thread() {
                let _ = attach_env.with_local_frame(8, |frame_env| -> jni::errors::Result<()> {
                    if let Ok(jerr) = frame_env.new_string(error_msg) {
                        let jerr_obj: JObject = jerr.into();
                        let call_res = frame_env.call_method(
                            global_listener.as_obj(),
                            "onRustCrash",
                            "(Ljava/lang/String;)V",
                            &[JValue::Object(&jerr_obj)],
                        );
                        if let Err(err) = call_res {
                            log::warn!(
                                "[RustJNI] Fallo invocando CrashHandler.onRustCrash: {}",
                                err
                            );
                        }
                        if frame_env.exception_check().unwrap_or(false) {
                            let _ = frame_env.exception_clear();
                        }
                    }
                    Ok(())
                });
            }
        })));
    }));
}

#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_setCrashProtectionEnabled(
    _env: JNIEnv,
    _class: JClass,
    enabled: jboolean,
) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        runtime::set_crash_protection_enabled(enabled == JNI_TRUE);
    }));
}

#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_registerPlayerCallback(
    env: JNIEnv,
    _class: JClass,
    listener: JObject,
) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if listener.is_null() {
            runtime::set_player_event_hook(None);
            return;
        }
        let vm = match env.get_java_vm() {
            Ok(vm) => vm,
            Err(err) => {
                log::warn!(
                    "[RustJNI] No se pudo obtener JavaVM para callback de jugadores: {}",
                    err
                );
                return;
            }
        };
        let global_listener: GlobalRef = match env.new_global_ref(&listener) {
            Ok(r) => r,
            Err(err) => {
                log::warn!(
                    "[RustJNI] No se pudo fijar GlobalRef para listener de jugadores: {}",
                    err
                );
                return;
            }
        };
        runtime::set_player_event_hook(Some(Arc::new(
            move |player_name: &str, connected_count: usize, connected: bool| {
                if let Ok(mut attach_env) = vm.attach_current_thread() {
                    let _ =
                        attach_env.with_local_frame(8, |frame_env| -> jni::errors::Result<()> {
                            if let Ok(jname) = frame_env.new_string(player_name) {
                                let jname_obj: JObject = jname.into();
                                let count_arg = connected_count.min(i32::MAX as usize) as jint;
                                let connected_arg: jboolean =
                                    if connected { JNI_TRUE } else { JNI_FALSE };
                                let call_res = frame_env.call_method(
                                    global_listener.as_obj(),
                                    "onPlayerLoginStateChanged",
                                    "(Ljava/lang/String;IZ)V",
                                    &[
                                        JValue::Object(&jname_obj),
                                        JValue::Int(count_arg),
                                        JValue::Bool(connected_arg),
                                    ],
                                );
                                if let Err(err) = call_res {
                                    log::warn!(
                                        "[RustJNI] Fallo invocando onPlayerLoginStateChanged: {}",
                                        err
                                    );
                                }
                                if frame_env.exception_check().unwrap_or(false) {
                                    let _ = frame_env.exception_clear();
                                }
                            }
                            Ok(())
                        });
                }
            },
        )));
    }));
}

#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_pollConnectedPlayerStatus(
    env: JNIEnv,
    _class: JClass,
) -> jstring {
    let json = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(
        runtime::current_connected_player_status_json,
    )) {
        Ok(res) => res,
        Err(payload) => {
            let msg = format!(
                "[Rust Panic] JNI pollConnectedPlayerStatus: {}",
                runtime::panic_payload_to_string(payload)
            );
            runtime::report_rust_crash(&msg);
            r#"{"connected":false,"count":0,"player":"","worldSpawnSent":false,"chunksSent":0}"#
                .to_string()
        }
    };
    into_jstring_or_null(&env, json)
}

#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_initRuntime(
    mut env: JNIEnv,
    _class: JClass,
    engine_dir: JString,
    server_name: JString,
    lane_name: JString,
    bedrock_port: jint,
    max_ram_mb: jint,
    blocking_threads: jint,
    local_fast_path: jboolean,
    tcp_no_delay: jboolean,
    ip_tos_low_delay: jboolean,
    local_jitter_ms: jint,
    wan_mtu_bytes: jint,
    snapdragon_pinning: jboolean,
    io_prio_be: jboolean,
    thermal_guard_c: jint,
) -> jstring {
    runtime::init_android_logging();

    let result_msg = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let dir = get_jstring_safe(&mut env, &engine_dir)
            .unwrap_or_else(|| "/data/local/tmp".to_string());

        let motd_name = get_jstring_safe(&mut env, &server_name)
            .unwrap_or_else(|| "BedrockDroid RS".to_string());

        let lane = get_jstring_safe(&mut env, &lane_name).unwrap_or_else(|| "BEDROCK".to_string());

        let udp_port = if bedrock_port <= 0 || bedrock_port > 65535 {
            19132
        } else {
            bedrock_port as u16
        };

        let rust_ram_mb = if max_ram_mb <= 0 {
            4096u32
        } else {
            max_ram_mb as u32
        };

        let threads = if blocking_threads <= 0 {
            ((rust_ram_mb / 1024).clamp(4, 32)) as usize
        } else {
            (blocking_threads as usize).clamp(1, 64)
        };

        let net_cfg = net::low_latency::LowLatencyConfig {
            local_fast_path: local_fast_path == JNI_TRUE,
            tcp_no_delay: tcp_no_delay == JNI_TRUE,
            ip_tos_low_delay: ip_tos_low_delay == JNI_TRUE,
            local_jitter_ms: local_jitter_ms.max(0) as u32,
            wan_mtu_bytes: wan_mtu_bytes.clamp(1200, 1492) as u16,
        };

        let aff = perf::affinity::apply_runtime_tuning(
            snapdragon_pinning == JNI_TRUE,
            io_prio_be == JNI_TRUE,
            thermal_guard_c,
        );

        match runtime::start_async_engine(&dir, &motd_name, &lane, udp_port, rust_ram_mb, threads, net_cfg) {
            Ok(summary) => format!(
                "OK bedrock={} motd={} proto={} {} max_ram={}MB blocking_threads={} dir={} fast_path={} nodelay={} jitter={}ms mtu={} {}",
                runtime::TARGET_BEDROCK_VERSION,
                runtime::MOTD_ADVERTISED_VERSION,
                runtime::TARGET_BEDROCK_PROTOCOL,
                summary,
                rust_ram_mb,
                threads,
                dir,
                net_cfg.local_fast_path,
                net_cfg.tcp_no_delay,
                net_cfg.local_jitter_ms,
                net_cfg.wan_mtu_bytes,
                aff
            ),
            Err(err) => format!("ERR engine_err={}", err),
        }
    }));

    let msg = match result_msg {
        Ok(m) => m,
        Err(payload) => {
            let panic_msg = format!(
                "[Rust Panic] JNI initRuntime: {}",
                runtime::panic_payload_to_string(payload)
            );
            runtime::report_rust_crash(&panic_msg);
            format!("ERR {}", panic_msg)
        }
    };
    into_jstring_or_null(&env, msg)
}

#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_probeNetworkAndUpnp(
    env: JNIEnv,
    _class: JClass,
    bedrock_port: jint,
    java_port: jint,
    enable_upnp: jboolean,
    dual_stack_ipv6: jboolean,
) -> jstring {
    let report = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let b_port = if (1..=65535).contains(&bedrock_port) {
            bedrock_port as u16
        } else {
            19132
        };
        let j_port = if (1..=65535).contains(&java_port) {
            java_port as u16
        } else {
            25565
        };
        let active_bind =
            runtime::current_bind_report().map(|b| (b.bind_v4, b.bind_v6, b.ipv6_v6only));
        net::upnp_nat::probe_local_and_wan_with_bind(
            b_port,
            j_port,
            enable_upnp == JNI_TRUE,
            dual_stack_ipv6 == JNI_TRUE,
            active_bind,
            true,
        )
    })) {
        Ok(r) => r,
        Err(payload) => {
            let panic_msg = format!(
                "[Rust Panic] JNI probeNetworkAndUpnp: {}",
                runtime::panic_payload_to_string(payload)
            );
            runtime::report_rust_crash(&panic_msg);
            r#"{"error":"rust_panic"}"#.to_string()
        }
    };
    into_jstring_or_null(&env, report)
}

#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_readSoCTopologyJson(
    env: JNIEnv,
    _class: JClass,
) -> jstring {
    let json = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(
        perf::affinity::inspect_cpu_topology_json,
    )) {
        Ok(j) => j,
        Err(payload) => {
            let panic_msg = format!(
                "[Rust Panic] JNI readSoCTopologyJson: {}",
                runtime::panic_payload_to_string(payload)
            );
            runtime::report_rust_crash(&panic_msg);
            "{}".to_string()
        }
    };
    into_jstring_or_null(&env, json)
}

#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_sendPingCommand(
    env: JNIEnv,
    _class: JClass,
    bedrock_port: jint,
) -> jstring {
    runtime::init_android_logging();
    let result = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let udp_port = if bedrock_port <= 0 || bedrock_port > 65535 {
            19132
        } else {
            bedrock_port as u16
        };
        runtime::send_ping_command(udp_port)
    })) {
        Ok(r) => r,
        Err(payload) => {
            let panic_msg = format!(
                "[Rust Panic] JNI sendPingCommand: {}",
                runtime::panic_payload_to_string(payload)
            );
            runtime::report_rust_crash(&panic_msg);
            format!("[PING] ERR {}", panic_msg)
        }
    };
    into_jstring_or_null(&env, result)
}

#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_shutdownRuntime(
    _env: JNIEnv,
    _class: JClass,
) {
    if let Err(payload) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        runtime::stop_async_engine();
    })) {
        let panic_msg = format!(
            "[Rust Panic] JNI shutdownRuntime: {}",
            runtime::panic_payload_to_string(payload)
        );
        runtime::report_rust_crash(&panic_msg);
    }
}

#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_pollServerMetricsJson(
    env: JNIEnv,
    _class: JClass,
) -> jstring {
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
        runtime::poll_server_metrics_json,
    ))
    .unwrap_or_else(|_| "{}".to_string());
    into_jstring_or_null(&env, res)
}

#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_executeServerConsoleCommand(
    mut env: JNIEnv,
    _class: JClass,
    cmd: JString,
) -> jstring {
    let cmd_str = get_jstring_safe(&mut env, &cmd).unwrap_or_default();
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        runtime::execute_console_command(&cmd_str)
    }))
    .unwrap_or_else(|_| "Error ejecutando comando".to_string());
    into_jstring_or_null(&env, res)
}

#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_createWorldBackup(
    mut env: JNIEnv,
    _class: JClass,
    label: JString,
) -> jstring {
    let lbl = get_jstring_safe(&mut env, &label).unwrap_or_else(|| "manual".to_string());
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        runtime::create_world_backup(&lbl)
    }))
    .unwrap_or_else(|_| "{\"error\":\"panic\"}".to_string());
    into_jstring_or_null(&env, res)
}

#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_listWorldBackupsJson(
    env: JNIEnv,
    _class: JClass,
) -> jstring {
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
        runtime::list_world_backups_json,
    ))
    .unwrap_or_else(|_| "[]".to_string());
    into_jstring_or_null(&env, res)
}

#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_restoreWorldBackup(
    mut env: JNIEnv,
    _class: JClass,
    filename: JString,
) -> jstring {
    let fname = get_jstring_safe(&mut env, &filename).unwrap_or_default();
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        runtime::restore_world_backup(&fname)
    }))
    .unwrap_or_else(|_| "{\"error\":\"panic\"}".to_string());
    into_jstring_or_null(&env, res)
}

#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_listScheduledTasksJson(
    env: JNIEnv,
    _class: JClass,
) -> jstring {
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
        runtime::list_scheduled_tasks_json,
    ))
    .unwrap_or_else(|_| "[]".to_string());
    into_jstring_or_null(&env, res)
}

#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_addScheduledTask(
    mut env: JNIEnv,
    _class: JClass,
    name: JString,
    interval_secs: jni::sys::jlong,
    action_kind: JString,
    arg: JString,
) -> jstring {
    let n = get_jstring_safe(&mut env, &name).unwrap_or_else(|| "Task".to_string());
    let k = get_jstring_safe(&mut env, &action_kind).unwrap_or_else(|| "say".to_string());
    let a = get_jstring_safe(&mut env, &arg).unwrap_or_default();
    let secs = if interval_secs < 5 {
        5
    } else {
        interval_secs as u64
    };
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        runtime::add_scheduled_task(&n, secs, &k, &a)
    }))
    .unwrap_or_else(|_| "{\"id\":0}".to_string());
    into_jstring_or_null(&env, res)
}

#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_toggleScheduledTask(
    _env: JNIEnv,
    _class: JClass,
    id: jni::sys::jlong,
    enabled: jboolean,
) -> jboolean {
    let ok = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        runtime::toggle_scheduled_task(id.max(0) as u64, enabled == JNI_TRUE)
    }))
    .unwrap_or(false);
    if ok {
        JNI_TRUE
    } else {
        JNI_FALSE
    }
}

#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_deleteScheduledTask(
    _env: JNIEnv,
    _class: JClass,
    id: jni::sys::jlong,
) -> jboolean {
    let ok = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        runtime::delete_scheduled_task(id.max(0) as u64)
    }))
    .unwrap_or(false);
    if ok {
        JNI_TRUE
    } else {
        JNI_FALSE
    }
}

#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_setMeshRoleJson(
    mut env: JNIEnv,
    _class: JClass,
    config_json: JString,
) -> jstring {
    let cfg = get_jstring_safe(&mut env, &config_json).unwrap_or_default();
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        runtime::set_mesh_role_json(&cfg)
    }))
    .unwrap_or_else(|_| "{\"error\":\"panic\"}".to_string());
    into_jstring_or_null(&env, res)
}

#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_getMeshStatusJson(
    env: JNIEnv,
    _class: JClass,
) -> jstring {
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(runtime::get_mesh_status_json))
        .unwrap_or_else(|_| "{}".to_string());
    into_jstring_or_null(&env, res)
}

#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_createMeshInvite(
    mut env: JNIEnv,
    _class: JClass,
    direct_addr: JString,
    relay_url: JString,
    room_id: JString,
) -> jstring {
    let d = get_jstring_safe(&mut env, &direct_addr).unwrap_or_default();
    let r = get_jstring_safe(&mut env, &relay_url).unwrap_or_default();
    let room = get_jstring_safe(&mut env, &room_id).unwrap_or_default();
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        runtime::create_mesh_invite(&d, &r, &room)
    }))
    .unwrap_or_else(|_| "ERR:panic".to_string());
    into_jstring_or_null(&env, res)
}

#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_rotateMeshKeypair(
    env: JNIEnv,
    _class: JClass,
) -> jstring {
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(runtime::rotate_mesh_keypair))
        .unwrap_or_default();
    into_jstring_or_null(&env, res)
}

#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_setMeshSecretKey(
    env: JNIEnv,
    _class: JClass,
    secret: JByteArray,
) -> jboolean {
    let ok = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if let Ok(bytes) = copy_jbyte_array_safe(&env, &secret) {
            if let Ok(arr) = <[u8; 32]>::try_from(bytes.as_slice()) {
                return runtime::set_mesh_secret_key(arr);
            }
        }
        false
    }))
    .unwrap_or(false);
    if ok {
        JNI_TRUE
    } else {
        JNI_FALSE
    }
}

#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_setExperimentalLabMode(
    _env: JNIEnv,
    _class: JClass,
    enabled: jboolean,
) -> jboolean {
    let active = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        runtime::set_experimental_lab_mode(enabled == JNI_TRUE)
    }))
    .unwrap_or(false);
    if active {
        JNI_TRUE
    } else {
        JNI_FALSE
    }
}

#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_toggleExperimentalFeature(
    mut env: JNIEnv,
    _class: JClass,
    feature_name: JString,
) -> jstring {
    let fname = get_jstring_safe(&mut env, &feature_name).unwrap_or_default();
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        runtime::toggle_experimental_feature(&fname)
    }))
    .unwrap_or_else(|_| "{\"ok\":false}".to_string());
    into_jstring_or_null(&env, res)
}

#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_getExperimentalLabStatusJson(
    env: JNIEnv,
    _class: JClass,
) -> jstring {
    let json = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
        runtime::get_experimental_lab_status_json,
    ))
    .unwrap_or_else(|_| "{}".to_string());
    into_jstring_or_null(&env, json)
}

#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_pushSensorTelemetry(
    env: JNIEnv,
    _class: JClass,
    ax: jni::sys::jfloat,
    ay: jni::sys::jfloat,
    az: jni::sys::jfloat,
    timestamp_ms: jni::sys::jlong,
) -> jstring {
    let ts = if timestamp_ms < 0 {
        0
    } else {
        timestamp_ms as u64
    };
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        runtime::push_sensor_telemetry(ax, ay, az, ts)
    }))
    .unwrap_or_else(|_| "{\"triggered\":false}".to_string());
    into_jstring_or_null(&env, res)
}

#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_createCasBackup(
    mut env: JNIEnv,
    _class: JClass,
    label: JString,
) -> jstring {
    let lbl = get_jstring_safe(&mut env, &label).unwrap_or_else(|| "cas".to_string());
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        runtime::create_cas_world_backup(&lbl)
    }))
    .unwrap_or_else(|_| "{\"error\":\"panic\"}".to_string());
    into_jstring_or_null(&env, res)
}

#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_surgicalRollback(
    mut env: JNIEnv,
    _class: JClass,
    snapshot_id: JString,
    prefix: JString,
) -> jstring {
    let sid = get_jstring_safe(&mut env, &snapshot_id).unwrap_or_default();
    let pref = get_jstring_safe(&mut env, &prefix).unwrap_or_default();
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        runtime::surgical_rollback_world(&sid, &pref)
    }))
    .unwrap_or_else(|_| "{\"error\":\"panic\"}".to_string());
    into_jstring_or_null(&env, res)
}

#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_getRetroForgePolicyJson(
    env: JNIEnv,
    _class: JClass,
) -> jstring {
    let json = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
        runtime::get_retroforge_policy_json,
    ))
    .unwrap_or_else(|_| "{}".to_string());
    into_jstring_or_null(&env, json)
}

#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_setRetroForgePolicyJson(
    mut env: JNIEnv,
    _class: JClass,
    policy_json: JString,
) -> jboolean {
    let raw = get_jstring_safe(&mut env, &policy_json).unwrap_or_default();
    let ok = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        runtime::set_retroforge_policy_json(&raw)
    }))
    .unwrap_or(false);
    if ok {
        JNI_TRUE
    } else {
        JNI_FALSE
    }
}
