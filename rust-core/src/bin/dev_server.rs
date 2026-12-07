use bedrock_android_core::net::low_latency::LowLatencyConfig;
use bedrock_android_core::runtime::{
    create_mesh_invite, init_android_logging, set_mesh_role_json, start_async_engine,
};

/// Servidor de desarrollo NetherNet para probar desde la PC sin compilar la APK.
/// Uso:
///   dev_server [data_dir] [port] [--mesh-host <mesh_port>]
///   dev_server --mesh-client <invite_b64> <be_port> <je_port>
fn main() {
    init_android_logging();
    std::panic::set_hook(Box::new(|info| eprintln!("DEV_SERVER PANIC: {}", info)));

    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--mesh-client") {
        let invite = args.get(2).cloned().unwrap_or_default();
        let be_port: u16 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(19141);
        let je_port: u16 = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(25566);
        let cfg_json = serde_json::json!({
            "role": "client",
            "local_bedrock_port": be_port,
            "local_java_port": je_port,
            "invite_b64": invite,
        })
        .to_string();
        let res = set_mesh_role_json(&cfg_json);
        println!("MESH_CLIENT_READY: {}", res);
        loop {
            std::thread::sleep(std::time::Duration::from_secs(3600));
        }
    }

    let mesh_host_port: Option<u16> = args
        .windows(2)
        .find(|w| w[0] == "--mesh-host")
        .and_then(|w| w[1].parse().ok());

    let data_dir = args
        .get(1)
        .filter(|s| !s.starts_with("--"))
        .cloned()
        .unwrap_or_else(|| {
            std::env::temp_dir()
                .join("bedrockdroid_dev_world")
                .to_string_lossy()
                .into_owned()
        });
    let port: u16 = args
        .get(2)
        .filter(|s| !s.starts_with("--"))
        .and_then(|s| s.parse().ok())
        .unwrap_or(19140);

    let cfg = LowLatencyConfig {
        local_fast_path: true,
        tcp_no_delay: true,
        ip_tos_low_delay: true,
        local_jitter_ms: 0,
        wan_mtu_bytes: 1400,
    };

    match start_async_engine(
        &data_dir,
        "BedrockDroid Dev",
        "BEDROCK",
        port,
        25565,
        4096,
        4,
        cfg,
    ) {
        Ok(status) => println!("DEV_SERVER listo: {}", status),
        Err(e) => {
            eprintln!("DEV_SERVER ERROR: {}", e);
            std::process::exit(1);
        }
    }

    if let Some(mport) = mesh_host_port {
        let mcfg = serde_json::json!({
            "role": "host",
            "mesh_port": mport,
            "local_bedrock_port": port,
            "local_java_port": 25565,
        })
        .to_string();
        let mres = set_mesh_role_json(&mcfg);
        let inv = create_mesh_invite(&format!("127.0.0.1:{}", mport), "", "ola8-room");
        println!("MESH_HOST_READY: {}", mres);
        println!("MESH_INVITE={}", inv);
    }

    loop {
        std::thread::sleep(std::time::Duration::from_secs(3600));
    }
}
