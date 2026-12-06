use bedrock_android_core::mesh_tunnel::{
    mesh_manager, set_mesh_role_json, validate_invite_b64, MeshRole, MeshRoute,
};
use std::io::{self, BufRead, Write};
use std::time::Duration;

fn parse_args() -> Result<(String, u16, u16, bool), String> {
    let mut args = std::env::args().skip(1);
    let mut invite = String::new();
    let mut bedrock_port: u16 = 19132;
    let mut java_port: u16 = 25565;
    let mut lan_bridge = true;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--invite" => {
                invite = args
                    .next()
                    .ok_or_else(|| "Falta el valor después de --invite".to_string())?;
            }
            "--bedrock-port" => {
                let raw = args
                    .next()
                    .ok_or_else(|| "Falta el puerto después de --bedrock-port".to_string())?;
                bedrock_port = raw
                    .parse::<u16>()
                    .map_err(|_| format!("Puerto Bedrock inválido: {}", raw))?;
            }
            "--java-port" => {
                let raw = args
                    .next()
                    .ok_or_else(|| "Falta el puerto después de --java-port".to_string())?;
                java_port = raw
                    .parse::<u16>()
                    .map_err(|_| format!("Puerto Java inválido: {}", raw))?;
            }
            "--lan-bridge" => {
                lan_bridge = true;
            }
            "--local-only" => {
                lan_bridge = false;
            }
            "--help" | "-h" => {
                return Err(
                    "Uso: bedrockdroid-mesh-client [--invite <B64>] [--bedrock-port 19132] [--java-port 25565] [--lan-bridge | --local-only]"
                        .to_string(),
                );
            }
            other => {
                return Err(format!("Argumento desconocido: {}", other));
            }
        }
    }

    if invite.trim().is_empty() {
        print!("Pega la invitación Mesh (Base64): ");
        let _ = io::stdout().flush();
        let mut line = String::new();
        io::stdin()
            .lock()
            .read_line(&mut line)
            .map_err(|e| format!("Error leyendo stdin: {}", e))?;
        invite = line.trim().to_string();
    }

    Ok((invite, bedrock_port, java_port, lan_bridge))
}

fn main() -> std::process::ExitCode {
    let (invite, bedrock_port, java_port, lan_bridge) = match parse_args() {
        Ok(v) => v,
        Err(msg) => {
            eprintln!("{}", msg);
            return std::process::ExitCode::from(2);
        }
    };

    let parsed = match validate_invite_b64(&invite) {
        Ok(v) => v,
        Err(err) => {
            eprintln!("Invitación inválida: {}", err);
            return std::process::ExitCode::from(1);
        }
    };

    let cfg = serde_json::json!({
        "role": "client",
        "local_bedrock_port": bedrock_port,
        "local_java_port": java_port,
        "invite_b64": invite.trim(),
        "room_id": parsed.room_id,
        "lan_bridge": lan_bridge,
    });

    if let Err(err) = set_mesh_role_json(&cfg.to_string()) {
        eprintln!("Error iniciando cliente Mesh: {}", err);
        return std::process::ExitCode::from(1);
    }

    println!(
        "BedrockDroid Mesh Client activo — Sala: {} | LAN Consolas: {} | Bedrock UDP/TCP: {} | Java TCP: {}",
        parsed.room_id,
        if lan_bridge { "ON (0.0.0.0)" } else { "OFF (127.0.0.1)" },
        bedrock_port,
        java_port
    );
    if lan_bridge {
        println!("Consolas Xbox/PS/Switch en el mismo Wi-Fi: Amigos -> Partidas LAN");
    } else {
        println!(
            "Conexión local: Bedrock 127.0.0.1:{} | Java 127.0.0.1:{}",
            bedrock_port, java_port
        );
    }
    println!("Presiona Ctrl+C para desconectar.");

    let rt = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(r) => r,
        Err(err) => {
            eprintln!("Error inicializando runtime: {}", err);
            let _ = set_mesh_role_json(r#"{"role":"off"}"#);
            return std::process::ExitCode::from(1);
        }
    };

    rt.block_on(async {
        let mut ticker = tokio::time::interval(Duration::from_secs(2));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let ctrl_c = tokio::signal::ctrl_c();
        tokio::pin!(ctrl_c);
        loop {
            tokio::select! {
                _ = &mut ctrl_c => {
                    println!("\nDesconectando cliente Mesh...");
                    break;
                }
                _ = ticker.tick() => {
                    if let Ok(mgr) = mesh_manager().lock() {
                        let st = mgr.status();
                        if st.role == MeshRole::Off {
                            break;
                        }
                        let route_label = match st.route {
                            MeshRoute::DirectP2p => "Direct P2P",
                            MeshRoute::DerpNm2 => "Relay NM2",
                        };
                        println!(
                            "[Mesh] Sala={} | Ruta={} | RTT={} ms | LAN Consolas={} | Puertos BE:{} JE:{}",
                            st.room_id,
                            route_label,
                            st.rtt_ms,
                            if lan_bridge { "ON" } else { "OFF" },
                            bedrock_port,
                            java_port
                        );
                    }
                }
            }
        }
    });

    let _ = set_mesh_role_json(r#"{"role":"off"}"#);
    println!("Cliente Mesh detenido limpiamente.");
    std::process::ExitCode::SUCCESS
}
