use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!(
            "Uso:\n  bdpack-tool build <salida.bdpack> [pack_id]\n  bdpack-tool inspect <entrada.bdpack>"
        );
        std::process::exit(2);
    }

    match args[1].as_str() {
        "build" => {
            let out_path = PathBuf::from(&args[2]);
            let pack_id = args
                .get(3)
                .map(String::as_str)
                .unwrap_or("vanilla_core_26_60");
            let entries = bedrock_android_core::runtime::export_embedded_bdpack_entries();
            match bedrock_android_core::bdpack::write_bdpack_v1(
                &out_path,
                pack_id,
                "world_core",
                &entries,
            ) {
                Ok(ins) => {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&ins).unwrap_or_else(|_| "{}".to_string())
                    );
                    if !ins.valid {
                        std::process::exit(1);
                    }
                }
                Err(e) => {
                    eprintln!("Error creando .bdpack: {}", e);
                    std::process::exit(1);
                }
            }
        }
        "inspect" => {
            let src_path = PathBuf::from(&args[2]);
            let ins = bedrock_android_core::bdpack::inspect_bdpack_plan(&src_path);
            println!(
                "{}",
                serde_json::to_string_pretty(&ins).unwrap_or_else(|_| "{}".to_string())
            );
            if !ins.valid {
                std::process::exit(1);
            }
        }
        other => {
            eprintln!("Subcomando desconocido: {}", other);
            std::process::exit(2);
        }
    }
}
