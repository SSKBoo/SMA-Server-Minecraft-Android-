#![allow(unused_crate_dependencies)]

#[cfg(feature = "server-full")]
pub mod addons;
#[cfg(feature = "server-full")]
pub mod advancements;
#[cfg(feature = "server-full")]
pub mod anvil;
#[cfg(feature = "server-full")]
pub mod auth_online;
#[cfg(feature = "server-full")]
pub mod backup;
#[cfg(feature = "server-full")]
pub mod bdpack;
#[cfg(feature = "server-full")]
pub mod block_catalog;
#[cfg(feature = "server-full")]
pub mod bosses;
#[cfg(feature = "server-full")]
pub mod brewing;
#[cfg(feature = "server-full")]
pub mod bridge;
#[cfg(feature = "server-full")]
pub mod combat_mobility;
#[cfg(feature = "server-full")]
pub mod command_blocks;
#[cfg(feature = "server-full")]
pub mod config;
#[cfg(feature = "server-full")]
pub mod containers;
#[cfg(feature = "server-full")]
pub mod copper_sculk;
#[cfg(feature = "server-full")]
pub mod crafting;
#[cfg(feature = "server-full")]
pub mod datapacks;
#[cfg(feature = "server-full")]
pub mod dimensions;
#[cfg(feature = "server-full")]
pub mod drops;
#[cfg(feature = "server-full")]
pub mod effects;
#[cfg(feature = "server-full")]
pub mod enchanting;
#[cfg(feature = "server-full")]
pub mod entities;
#[cfg(feature = "server-full")]
pub mod experimental;
#[cfg(feature = "server-full")]
pub mod falling_blocks;
#[cfg(feature = "server-full")]
pub mod farming;
#[cfg(feature = "server-full")]
pub mod fishing;
#[cfg(feature = "server-full")]
pub mod fluids;
#[cfg(feature = "server-full")]
pub mod inventory;
#[cfg(feature = "server-full")]
pub mod item_catalog;
#[cfg(feature = "server-full")]
pub mod java_proto;
#[cfg(feature = "server-full")]
pub mod json_packs;
#[cfg(feature = "server-full")]
pub mod leveldb_store;
#[cfg(feature = "server-full")]
pub mod lighting;
#[cfg(feature = "server-full")]
pub mod maps_books;
pub mod mesh_tunnel;
#[cfg(feature = "server-full")]
pub mod metrics;
pub mod net;
#[cfg(feature = "server-full")]
pub mod packs;
#[cfg(feature = "server-full")]
pub mod pathfinding;
#[cfg(feature = "server-full")]
pub mod perf;
#[cfg(feature = "server-full")]
pub mod physics;
#[cfg(feature = "server-full")]
pub mod plugins_wasm;
#[cfg(feature = "server-full")]
pub mod portals;
#[cfg(feature = "server-full")]
pub mod projectiles;
#[cfg(feature = "server-full")]
pub mod raids;
#[cfg(feature = "server-full")]
pub mod redstone;
#[cfg(feature = "server-full")]
pub mod runtime;
#[cfg(feature = "server-full")]
pub mod scheduler;
#[cfg(feature = "server-full")]
pub mod scoreboard;
#[cfg(feature = "server-full")]
pub mod script_engine;
#[cfg(feature = "server-full")]
pub mod storage;
#[cfg(feature = "server-full")]
pub mod structures;
#[cfg(feature = "server-full")]
pub mod survival;
#[cfg(feature = "server-full")]
pub mod tools;
#[cfg(feature = "server-full")]
pub mod trading;
#[cfg(feature = "server-full")]
pub mod vehicles;
#[cfg(feature = "server-full")]
pub mod weather;
#[cfg(feature = "server-full")]
pub mod world;

/// Protocolo Bedrock soportado por el motor (compartido entre server y cliente Mesh).
pub const TARGET_BEDROCK_PROTOCOL: u32 = 2225;

#[cfg(feature = "server-full")]
use jni::objects::{GlobalRef, JValue};
use jni::objects::{JByteArray, JClass, JObject, JString};
use jni::sys::{jboolean, jint, jstring, JNI_FALSE, JNI_TRUE, JNI_VERSION_1_6};
use jni::JNIEnv;
#[cfg(feature = "server-full")]
use std::path::PathBuf;
#[cfg(feature = "server-full")]
use std::sync::Arc;

#[no_mangle]
pub extern "system" fn JNI_OnLoad(
    _vm: *mut jni::sys::JavaVM,
    _reserved: *mut std::ffi::c_void,
) -> jint {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        #[cfg(feature = "server-full")]
        {
            runtime::init_android_logging();
            runtime::init_native_signal_handlers();
        }
        #[cfg(not(feature = "server-full"))]
        {
            init_client_logging();
        }
    }));
    JNI_VERSION_1_6
}

/// Logging minimo para el cliente Mesh (sin runtime.rs). Instala un panic hook que
/// solo escribe en logcat, sin tocar archivos ni callbacks del servidor.
#[cfg(not(feature = "server-full"))]
fn init_client_logging() {
    static INIT: std::sync::Once = std::sync::Once::new();
    INIT.call_once(|| {
        #[cfg(target_os = "android")]
        {
            android_logger::init_once(
                android_logger::Config::default()
                    .with_max_level(log::LevelFilter::Info)
                    .with_tag("BedrockDroidMesh"),
            );
        }
        std::panic::set_hook(Box::new(|panic_info| {
            log::error!("[RustPanic][mesh-client] {}", panic_info);
        }));
    });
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

#[cfg(not(feature = "server-full"))]
#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_registerCrashCallback(
    _env: JNIEnv,
    _class: JClass,
    _crash_log_path: JString,
    _listener: JObject,
) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        init_client_logging();
        log::info!(
            "[RustJNI] registerCrashCallback (mesh-client-only): sin captura nativa de panics"
        );
    }));
}

#[cfg(feature = "server-full")]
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

#[cfg(not(feature = "server-full"))]
#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_setCrashProtectionEnabled(
    _env: JNIEnv,
    _class: JClass,
    _enabled: jboolean,
) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        init_client_logging();
    }));
}

#[cfg(feature = "server-full")]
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

#[cfg(feature = "server-full")]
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

#[cfg(feature = "server-full")]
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

#[cfg(feature = "server-full")]
#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_getLastBlueprintParseWarning(
    env: JNIEnv,
    _class: JClass,
) -> jstring {
    let warning = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(
        storage::last_blueprint_parse_warning,
    )) {
        Ok(res) => res.unwrap_or_default(),
        Err(payload) => {
            let msg = format!(
                "[Rust Panic] JNI getLastBlueprintParseWarning: {}",
                runtime::panic_payload_to_string(payload)
            );
            runtime::report_rust_crash(&msg);
            String::new()
        }
    };
    into_jstring_or_null(&env, warning)
}

#[cfg(feature = "server-full")]
#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_reloadPacksAndWorld(
    mut env: JNIEnv,
    _class: JClass,
    engine_dir: JString,
) -> jstring {
    let dir = get_jstring_safe(&mut env, &engine_dir).unwrap_or_default();
    let json = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        runtime::reload_packs_and_world(&dir)
    })) {
        Ok(res) => res,
        Err(payload) => {
            let msg = format!(
                "[Rust Panic] JNI reloadPacksAndWorld: {}",
                runtime::panic_payload_to_string(payload)
            );
            runtime::report_rust_crash(&msg);
            r#"{"ok":false,"warning":"","packs_error":"panic","bdpacks_error":null}"#.to_string()
        }
    };
    into_jstring_or_null(&env, json)
}

#[cfg(feature = "server-full")]
#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_initRuntime(
    mut env: JNIEnv,
    _class: JClass,
    engine_dir: JString,
    server_name: JString,
    lane_name: JString,
    bedrock_port: jint,
    java_port: jint,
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
        let dir = match get_jstring_safe(&mut env, &engine_dir) {
            Some(raw) if !raw.trim().is_empty() => raw.trim().to_string(),
            _ => return "ERR: engine_dir vacío".to_string(),
        };

        let motd_name = get_jstring_safe(&mut env, &server_name)
            .unwrap_or_else(|| "BedrockDroid RS".to_string());

        let lane = get_jstring_safe(&mut env, &lane_name).unwrap_or_else(|| "BEDROCK".to_string());

        let udp_port = if bedrock_port <= 0 || bedrock_port > 65535 {
            19132
        } else {
            bedrock_port as u16
        };

        let tcp_java_port = if !(1024..=65535).contains(&java_port) {
            25565
        } else {
            java_port as u16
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

        match runtime::start_async_engine(&dir, &motd_name, &lane, udp_port, tcp_java_port, rust_ram_mb, threads, net_cfg) {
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

#[cfg(feature = "server-full")]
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

#[cfg(feature = "server-full")]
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

#[cfg(feature = "server-full")]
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

#[cfg(not(feature = "server-full"))]
#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_shutdownRuntime(
    _env: JNIEnv,
    _class: JClass,
) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = mesh_tunnel::set_mesh_role_json("{\"role\":\"off\"}");
        let _ = mesh_tunnel::stop_embedded_relay_json();
    }));
}

#[cfg(feature = "server-full")]
#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_shutdownRuntime(
    _env: JNIEnv,
    _class: JClass,
) {
    if let Err(payload) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        runtime::stop_async_engine();
        runtime::set_crash_event_hook(None);
        runtime::set_player_event_hook(None);
    })) {
        let panic_msg = format!(
            "[Rust Panic] JNI shutdownRuntime: {}",
            runtime::panic_payload_to_string(payload)
        );
        runtime::report_rust_crash(&panic_msg);
    }
}

#[cfg(not(feature = "server-full"))]
#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_unregisterCallbacks(
    _env: JNIEnv,
    _class: JClass,
) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        init_client_logging();
        log::info!("[RustJNI] unregisterCallbacks (mesh-client-only): no-op");
    }));
}

#[cfg(feature = "server-full")]
#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_unregisterCallbacks(
    _env: JNIEnv,
    _class: JClass,
) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        runtime::set_crash_event_hook(None);
        runtime::set_player_event_hook(None);
    }));
}

#[cfg(feature = "server-full")]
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

#[cfg(feature = "server-full")]
#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_executeServerConsoleCommand(
    mut env: JNIEnv,
    _class: JClass,
    cmd: JString,
) -> jstring {
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let cmd_str = get_jstring_safe(&mut env, &cmd).unwrap_or_default();
        runtime::execute_console_command(&cmd_str)
    }))
    .unwrap_or_else(|_| "Error ejecutando comando".to_string());
    into_jstring_or_null(&env, res)
}

#[cfg(feature = "server-full")]
#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_createWorldBackup(
    mut env: JNIEnv,
    _class: JClass,
    label: JString,
) -> jstring {
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let lbl = get_jstring_safe(&mut env, &label).unwrap_or_else(|| "manual".to_string());
        runtime::create_world_backup(&lbl)
    }))
    .unwrap_or_else(|_| "{\"error\":\"panic\"}".to_string());
    into_jstring_or_null(&env, res)
}

#[cfg(feature = "server-full")]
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

#[cfg(feature = "server-full")]
#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_restoreWorldBackup(
    mut env: JNIEnv,
    _class: JClass,
    filename: JString,
) -> jstring {
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let fname = get_jstring_safe(&mut env, &filename).unwrap_or_default();
        runtime::restore_world_backup(&fname)
    }))
    .unwrap_or_else(|_| "{\"error\":\"panic\"}".to_string());
    into_jstring_or_null(&env, res)
}

#[cfg(feature = "server-full")]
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

#[cfg(feature = "server-full")]
#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_addScheduledTask(
    mut env: JNIEnv,
    _class: JClass,
    name: JString,
    interval_secs: jni::sys::jlong,
    action_kind: JString,
    arg: JString,
) -> jstring {
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let n = get_jstring_safe(&mut env, &name).unwrap_or_else(|| "Task".to_string());
        let k = get_jstring_safe(&mut env, &action_kind).unwrap_or_else(|| "say".to_string());
        let a = get_jstring_safe(&mut env, &arg).unwrap_or_default();
        let secs = if interval_secs < 5 {
            5
        } else {
            interval_secs as u64
        };
        runtime::add_scheduled_task(&n, secs, &k, &a)
    }))
    .unwrap_or_else(|_| "{\"id\":0}".to_string());
    into_jstring_or_null(&env, res)
}

#[cfg(feature = "server-full")]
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

#[cfg(feature = "server-full")]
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

#[cfg(feature = "server-full")]
#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_setHardwareTier(
    mut env: JNIEnv,
    _class: JClass,
    tier: JString,
    ram_mb: jint,
) -> jstring {
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let t = get_jstring_safe(&mut env, &tier).unwrap_or_else(|| "Auto".to_string());
        runtime::set_hardware_tier(&t, ram_mb.max(0) as u32)
    }))
    .unwrap_or_else(|_| "{}".to_string());
    into_jstring_or_null(&env, res)
}

#[cfg(feature = "server-full")]
#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_getHardwareProfileJson(
    env: JNIEnv,
    _class: JClass,
) -> jstring {
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
        runtime::get_hardware_profile_json,
    ))
    .unwrap_or_else(|_| "{}".to_string());
    into_jstring_or_null(&env, res)
}

#[cfg(feature = "server-full")]
#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_listWorldsJson(
    mut env: JNIEnv,
    _class: JClass,
    world_base: JString,
) -> jstring {
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let wb = get_jstring_safe(&mut env, &world_base).unwrap_or_default();
        if !wb.trim().is_empty() {
            packs::set_active_packs_engine_dir(&wb);
        }
        runtime::list_worlds_json(&wb)
    }))
    .unwrap_or_else(|_| "[]".to_string());
    into_jstring_or_null(&env, res)
}

#[cfg(feature = "server-full")]
#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_createWorldJson(
    mut env: JNIEnv,
    _class: JClass,
    world_base: JString,
    name: JString,
    seed: jni::sys::jlong,
    game_type: jint,
) -> jstring {
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let wb = get_jstring_safe(&mut env, &world_base).unwrap_or_default();
        let n = get_jstring_safe(&mut env, &name).unwrap_or_else(|| "NuevoMundo".to_string());
        runtime::create_world_json(&wb, &n, seed, game_type)
    }))
    .unwrap_or_else(|_| "{\"error\":\"panic\"}".to_string());
    into_jstring_or_null(&env, res)
}

#[cfg(feature = "server-full")]
#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_selectActiveWorld(
    mut env: JNIEnv,
    _class: JClass,
    world_base: JString,
    world_id: JString,
) -> jstring {
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let wb = get_jstring_safe(&mut env, &world_base).unwrap_or_default();
        let wid = get_jstring_safe(&mut env, &world_id).unwrap_or_default();
        runtime::select_active_world(&wb, &wid)
    }))
    .unwrap_or_else(|_| "{\"ok\":false}".to_string());
    into_jstring_or_null(&env, res)
}

#[cfg(feature = "server-full")]
#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_inspectMcworldPlan(
    mut env: JNIEnv,
    _class: JClass,
    src_path: JString,
    world_base: JString,
    override_name: JString,
) -> jstring {
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let sp = get_jstring_safe(&mut env, &src_path).unwrap_or_default();
        let wb = get_jstring_safe(&mut env, &world_base).unwrap_or_default();
        let ov = get_jstring_safe(&mut env, &override_name).unwrap_or_default();
        runtime::inspect_mcworld_plan_json(&sp, &wb, &ov)
    }))
    .unwrap_or_else(|_| "{\"valid\":false,\"warnings\":[\"panic\"]}".to_string());
    into_jstring_or_null(&env, res)
}

#[cfg(feature = "server-full")]
#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_applyMcworldImport(
    mut env: JNIEnv,
    _class: JClass,
    src_path: JString,
    world_base: JString,
    override_name: JString,
    confirmed: jboolean,
) -> jstring {
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let sp = get_jstring_safe(&mut env, &src_path).unwrap_or_default();
        let wb = get_jstring_safe(&mut env, &world_base).unwrap_or_default();
        let ov = get_jstring_safe(&mut env, &override_name).unwrap_or_default();
        runtime::apply_mcworld_import_json(&sp, &wb, &ov, confirmed == JNI_TRUE)
    }))
    .unwrap_or_else(|_| "{\"ok\":false,\"error\":\"panic\"}".to_string());
    into_jstring_or_null(&env, res)
}

#[cfg(feature = "server-full")]
#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_listWorldPacksJson(
    mut env: JNIEnv,
    _class: JClass,
    world_base: JString,
) -> jstring {
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let wb = get_jstring_safe(&mut env, &world_base).unwrap_or_default();
        runtime::list_world_packs_json(&wb)
    }))
    .unwrap_or_else(|_| "[]".to_string());
    into_jstring_or_null(&env, res)
}

#[cfg(feature = "server-full")]
#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_toggleWorldPack(
    mut env: JNIEnv,
    _class: JClass,
    world_base: JString,
    pack_uuid: JString,
    enabled: jboolean,
) -> jboolean {
    let ok = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let wb = get_jstring_safe(&mut env, &world_base).unwrap_or_default();
        let uuid = get_jstring_safe(&mut env, &pack_uuid).unwrap_or_default();
        runtime::toggle_world_pack(&wb, &uuid, enabled == JNI_TRUE)
    }))
    .unwrap_or(false);
    if ok {
        JNI_TRUE
    } else {
        JNI_FALSE
    }
}

#[cfg(feature = "server-full")]
#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_getOpsJson(
    mut env: JNIEnv,
    _class: JClass,
    world_base: JString,
) -> jstring {
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let wb = get_jstring_safe(&mut env, &world_base).unwrap_or_default();
        runtime::get_ops_json(&wb)
    }))
    .unwrap_or_else(|_| "[]".to_string());
    into_jstring_or_null(&env, res)
}

#[cfg(feature = "server-full")]
#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_setOpLevel(
    mut env: JNIEnv,
    _class: JClass,
    world_base: JString,
    player_name: JString,
    level: jint,
) -> jboolean {
    let ok = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let wb = get_jstring_safe(&mut env, &world_base).unwrap_or_default();
        let name = get_jstring_safe(&mut env, &player_name).unwrap_or_default();
        runtime::set_op_level(&wb, &name, level.clamp(0, 4) as u8)
    }))
    .unwrap_or(false);
    if ok {
        JNI_TRUE
    } else {
        JNI_FALSE
    }
}

#[cfg(feature = "server-full")]
#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_listOnlinePlayersJson(
    env: JNIEnv,
    _class: JClass,
) -> jstring {
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
        runtime::list_online_players_json,
    ))
    .unwrap_or_else(|_| "[]".to_string());
    into_jstring_or_null(&env, res)
}

#[cfg(not(feature = "server-full"))]
#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_setMeshRoleJson(
    mut env: JNIEnv,
    _class: JClass,
    config_json: JString,
) -> jstring {
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let cfg = get_jstring_safe(&mut env, &config_json).unwrap_or_default();
        match mesh_tunnel::set_mesh_role_json(&cfg) {
            Ok(snap) => serde_json::to_string(&snap).unwrap_or_else(|_| "{}".to_string()),
            Err(e) => serde_json::json!({ "error": e }).to_string(),
        }
    }))
    .unwrap_or_else(|_| "{\"error\":\"panic\"}".to_string());
    into_jstring_or_null(&env, res)
}

#[cfg(feature = "server-full")]
#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_setMeshRoleJson(
    mut env: JNIEnv,
    _class: JClass,
    config_json: JString,
) -> jstring {
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let cfg = get_jstring_safe(&mut env, &config_json).unwrap_or_default();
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
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        mesh_tunnel::mesh_manager()
            .lock()
            .map(|m| serde_json::to_string(&m.status()).unwrap_or_else(|_| "{}".to_string()))
            .unwrap_or_else(|_| "{}".to_string())
    }))
    .unwrap_or_else(|_| "{}".to_string());
    into_jstring_or_null(&env, res)
}

#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_startEmbeddedRelayJson(
    env: JNIEnv,
    _class: JClass,
    port: jint,
) -> jstring {
    let p = if port <= 0 || port > 65535 {
        19151u16
    } else {
        port as u16
    };
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        mesh_tunnel::start_embedded_relay_json(p)
    }))
    .unwrap_or_else(|_| "{\"error\":\"panic\"}".to_string());
    into_jstring_or_null(&env, res)
}

#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_stopEmbeddedRelayJson(
    env: JNIEnv,
    _class: JClass,
) -> jstring {
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
        mesh_tunnel::stop_embedded_relay_json,
    ))
    .unwrap_or_else(|_| "{}".to_string());
    into_jstring_or_null(&env, res)
}

#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_getEmbeddedRelayStatusJson(
    env: JNIEnv,
    _class: JClass,
) -> jstring {
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
        mesh_tunnel::get_embedded_relay_status_json,
    ))
    .unwrap_or_else(|_| "{}".to_string());
    into_jstring_or_null(&env, res)
}

#[cfg(feature = "server-full")]
#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_listJsonPacksJson(
    mut env: JNIEnv,
    _class: JClass,
    area: JString,
) -> jstring {
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let area_str = get_jstring_safe(&mut env, &area).unwrap_or_else(|| "worlds".to_string());
        let dir = packs::current_packs_engine_dir();
        if dir.is_empty() {
            return "[]".to_string();
        }
        match packs::list_packs(&dir, &area_str) {
            Ok(list) => serde_json::to_string(&list).unwrap_or_else(|_| "[]".to_string()),
            Err(e) => serde_json::json!({ "error": e }).to_string(),
        }
    }))
    .unwrap_or_else(|_| "[]".to_string());
    into_jstring_or_null(&env, res)
}

#[cfg(feature = "server-full")]
#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_readJsonPack(
    mut env: JNIEnv,
    _class: JClass,
    area: JString,
    filename: JString,
) -> jstring {
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let area_str = get_jstring_safe(&mut env, &area).unwrap_or_default();
        let file_str = get_jstring_safe(&mut env, &filename).unwrap_or_default();
        let dir = packs::current_packs_engine_dir();
        match packs::read_pack(&dir, &area_str, &file_str) {
            Ok(txt) => txt,
            Err(e) => serde_json::json!({ "error": e }).to_string(),
        }
    }))
    .unwrap_or_else(|_| "{\"error\":\"panic\"}".to_string());
    into_jstring_or_null(&env, res)
}

#[cfg(feature = "server-full")]
#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_saveJsonPack(
    mut env: JNIEnv,
    _class: JClass,
    area: JString,
    filename: JString,
    content: JString,
) -> jstring {
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let area_str = get_jstring_safe(&mut env, &area).unwrap_or_default();
        let file_str = get_jstring_safe(&mut env, &filename).unwrap_or_default();
        let body_str = get_jstring_safe(&mut env, &content).unwrap_or_default();
        let dir = packs::current_packs_engine_dir();
        match packs::save_pack(&dir, &area_str, &file_str, &body_str) {
            Ok(saved) => serde_json::json!({ "ok": true, "filename": saved }).to_string(),
            Err(e) => serde_json::json!({ "error": e }).to_string(),
        }
    }))
    .unwrap_or_else(|_| "{\"error\":\"panic\"}".to_string());
    into_jstring_or_null(&env, res)
}

#[cfg(feature = "server-full")]
#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_selectActiveJsonPack(
    mut env: JNIEnv,
    _class: JClass,
    area: JString,
    filename: JString,
) -> jstring {
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let area_str = get_jstring_safe(&mut env, &area).unwrap_or_default();
        let file_str = get_jstring_safe(&mut env, &filename).unwrap_or_default();
        let dir = packs::current_packs_engine_dir();
        match packs::select_active_pack(&dir, &area_str, &file_str) {
            Ok(sel) => serde_json::json!({ "ok": true, "active": sel }).to_string(),
            Err(e) => serde_json::json!({ "error": e }).to_string(),
        }
    }))
    .unwrap_or_else(|_| "{\"error\":\"panic\"}".to_string());
    into_jstring_or_null(&env, res)
}

#[cfg(feature = "server-full")]
#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_reloadJsonPacks(
    env: JNIEnv,
    _class: JClass,
) -> jstring {
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let dir = packs::current_packs_engine_dir();
        runtime::reload_json_packs(&dir)
    }))
    .unwrap_or_else(|_| "{\"error\":\"panic\"}".to_string());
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
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let d = get_jstring_safe(&mut env, &direct_addr).unwrap_or_default();
        let r = get_jstring_safe(&mut env, &relay_url).unwrap_or_default();
        let room = get_jstring_safe(&mut env, &room_id).unwrap_or_default();
        mesh_tunnel::mesh_manager()
            .lock()
            .map(|m| match m.create_invite(&d, &r, &room) {
                Ok(inv) => inv,
                Err(e) => format!("ERR:{}", e),
            })
            .unwrap_or_else(|_| "ERR:mutex".to_string())
    }))
    .unwrap_or_else(|_| "ERR:panic".to_string());
    into_jstring_or_null(&env, res)
}

#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_rotateMeshKeypair(
    env: JNIEnv,
    _class: JClass,
) -> jstring {
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        mesh_tunnel::mesh_manager()
            .lock()
            .map(|mut m| m.rotate_keypair())
            .unwrap_or_default()
    }))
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
                return mesh_tunnel::mesh_manager()
                    .lock()
                    .map(|mut m| {
                        m.set_secret_key(arr);
                        true
                    })
                    .unwrap_or(false);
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

#[cfg(feature = "server-full")]
#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_getExperimentalPacksJson(
    mut env: JNIEnv,
    _class: JClass,
    world_id: JString,
) -> jstring {
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let wid = get_jstring_safe(&mut env, &world_id).unwrap_or_else(|| "LabDefault".to_string());
        runtime::get_experimental_packs_json(&wid)
    }))
    .unwrap_or_else(|_| "[]".to_string());
    into_jstring_or_null(&env, res)
}

#[cfg(feature = "server-full")]
#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_setExperimentalPackEnabled(
    mut env: JNIEnv,
    _class: JClass,
    world_id: JString,
    pack_id: JString,
    enabled: jboolean,
) -> jboolean {
    let ok = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let wid = get_jstring_safe(&mut env, &world_id).unwrap_or_else(|| "LabDefault".to_string());
        let pid = get_jstring_safe(&mut env, &pack_id).unwrap_or_default();
        runtime::set_experimental_pack_enabled(&wid, &pid, enabled == JNI_TRUE)
    }))
    .unwrap_or(false);
    if ok {
        JNI_TRUE
    } else {
        JNI_FALSE
    }
}

#[cfg(feature = "server-full")]
#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_getOptionalAssetCatalogJson(
    mut env: JNIEnv,
    _class: JClass,
    world_id: JString,
) -> jstring {
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let wid = get_jstring_safe(&mut env, &world_id).unwrap_or_else(|| "LabDefault".to_string());
        runtime::get_optional_asset_catalog_json(&wid)
    }))
    .unwrap_or_else(|_| "[]".to_string());
    into_jstring_or_null(&env, res)
}

#[cfg(feature = "server-full")]
#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_registerOptionalAssetPack(
    mut env: JNIEnv,
    _class: JClass,
    world_id: JString,
    pack_id: JString,
    local_path: JString,
) -> jstring {
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let wid = get_jstring_safe(&mut env, &world_id).unwrap_or_else(|| "LabDefault".to_string());
        let pid = get_jstring_safe(&mut env, &pack_id).unwrap_or_default();
        let lp = get_jstring_safe(&mut env, &local_path).unwrap_or_default();
        runtime::register_optional_asset_pack(&wid, &pid, &lp)
    }))
    .unwrap_or_else(|_| "{\"ok\":false,\"error\":\"panic\"}".to_string());
    into_jstring_or_null(&env, res)
}

#[cfg(feature = "server-full")]
#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_removeOptionalAssetPack(
    mut env: JNIEnv,
    _class: JClass,
    world_id: JString,
    pack_id: JString,
) -> jboolean {
    let ok = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let wid = get_jstring_safe(&mut env, &world_id).unwrap_or_else(|| "LabDefault".to_string());
        let pid = get_jstring_safe(&mut env, &pack_id).unwrap_or_default();
        runtime::remove_optional_asset_pack(&wid, &pid)
    }))
    .unwrap_or(false);
    if ok {
        JNI_TRUE
    } else {
        JNI_FALSE
    }
}

#[cfg(feature = "server-full")]
#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_setCicadaLanguage(
    mut env: JNIEnv,
    _class: JClass,
    player_id: JString,
    lang: JString,
    opt_in: jboolean,
) -> jboolean {
    let ok = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let pid = get_jstring_safe(&mut env, &player_id).unwrap_or_default();
        let l = get_jstring_safe(&mut env, &lang).unwrap_or_else(|| "es".to_string());
        runtime::set_cicada_language(&pid, &l, opt_in == JNI_TRUE)
    }))
    .unwrap_or(false);
    if ok {
        JNI_TRUE
    } else {
        JNI_FALSE
    }
}

#[cfg(feature = "server-full")]
#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_purgeVoiceConsent(
    mut env: JNIEnv,
    _class: JClass,
    player_id: JString,
) -> jboolean {
    let ok = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let pid = get_jstring_safe(&mut env, &player_id).unwrap_or_default();
        runtime::purge_voice_consent(&pid)
    }))
    .unwrap_or(false);
    if ok {
        JNI_TRUE
    } else {
        JNI_FALSE
    }
}

#[cfg(feature = "server-full")]
#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_getServerConfigJson(
    mut env: JNIEnv,
    _class: JClass,
    world_base: JString,
) -> jstring {
    let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let wb = get_jstring_safe(&mut env, &world_base).unwrap_or_default();
        runtime::get_server_config_json(&wb)
    }))
    .unwrap_or_else(|_| "{}".to_string());
    into_jstring_or_null(&env, out)
}

#[cfg(feature = "server-full")]
#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_updateServerConfigJson(
    mut env: JNIEnv,
    _class: JClass,
    world_base: JString,
    config_json: JString,
) -> jstring {
    let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let wb = get_jstring_safe(&mut env, &world_base).unwrap_or_default();
        let cj = get_jstring_safe(&mut env, &config_json).unwrap_or_default();
        runtime::update_server_config_json(&wb, &cj)
    }))
    .unwrap_or_else(|_| r#"{"ok":false,"error":"panic"}"#.to_string());
    into_jstring_or_null(&env, out)
}

#[cfg(feature = "server-full")]
#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_inspectBdpackPlan(
    mut env: JNIEnv,
    _class: JClass,
    src_path: JString,
) -> jstring {
    let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let sp = get_jstring_safe(&mut env, &src_path).unwrap_or_default();
        runtime::inspect_bdpack_plan_json(&sp)
    }))
    .unwrap_or_else(|_| r#"{"valid":false,"error":"panic"}"#.to_string());
    into_jstring_or_null(&env, out)
}

#[cfg(feature = "server-full")]
#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_importAndActivateBdpack(
    mut env: JNIEnv,
    _class: JClass,
    src_path: JString,
    engine_dir: JString,
    auto_activate: jboolean,
) -> jstring {
    let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let sp = get_jstring_safe(&mut env, &src_path).unwrap_or_default();
        let ed = get_jstring_safe(&mut env, &engine_dir).unwrap_or_default();
        runtime::import_and_activate_bdpack_json(&sp, &ed, auto_activate == JNI_TRUE)
    }))
    .unwrap_or_else(|_| r#"{"ok":false,"error":"panic"}"#.to_string());
    into_jstring_or_null(&env, out)
}

#[cfg(feature = "server-full")]
#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_listInstalledBdpacksJson(
    mut env: JNIEnv,
    _class: JClass,
    engine_dir: JString,
) -> jstring {
    let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let ed = get_jstring_safe(&mut env, &engine_dir).unwrap_or_default();
        runtime::list_installed_bdpacks_json(&ed)
    }))
    .unwrap_or_else(|_| "[]".to_string());
    into_jstring_or_null(&env, out)
}

#[cfg(feature = "server-full")]
#[no_mangle]
pub extern "system" fn Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_setBdpackActive(
    mut env: JNIEnv,
    _class: JClass,
    engine_dir: JString,
    pack_id: JString,
    active: jboolean,
) -> jboolean {
    let ok = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let ed = get_jstring_safe(&mut env, &engine_dir).unwrap_or_default();
        let pid = get_jstring_safe(&mut env, &pack_id).unwrap_or_default();
        runtime::set_bdpack_active(&ed, &pid, active == JNI_TRUE)
    }))
    .unwrap_or(false);
    if ok {
        JNI_TRUE
    } else {
        JNI_FALSE
    }
}
