# BedrockDroid RS — Compilación directa en GitHub Actions

## Pasos para compilar tu APK sin instalar nada local
1. Descomprime este archivo `.zip` en una carpeta vacía.
2. Sube el contenido a un repositorio nuevo en GitHub:
   ```bash
   git init
   git add .
   git commit -m "BedrockDroid RS ARM64 inicial"
   git branch -M main
   git remote add origin https://github.com/TU_USUARIO/BedrockDroidRS.git
   git push -u origin main
   ```
3. En GitHub abre la pestaña **Actions** y selecciona el workflow **BedrockDroid RS Android + Rust CI**.
4. Al finalizar, descarga el artefacto **bedrockdroid-rs-apk** con los binarios nativos `libbedrock_android_core.so` ya incluidos.

## Correcciones integradas contra fallos comunes
- **Rust NDK puro sin warnings**: Sin `openssl-sys`, `zlib-ng-sys`, `rustls` ni `webpki-roots`; usa `flate2` (`rust_backend` / `miniz_oxide`).
- **Generación automática de `Cargo.lock` en CI**: `.gitignore` excluye `Cargo.lock` y el workflow ejecuta `cargo test --lib` y `cargo ndk ... build --release` sin `--locked` para regenerar dependencias desde cero en cada ejecución (si ya existía en un repo previo, ejecuta `git rm --cached rust-core/Cargo.lock`).
- **Página de memoria 16 KB (Android 15+)**: `-Wl,-z,max-page-size=16384` en `.cargo/config.toml`.
- **JNI + R8/ProGuard**: Reglas `-keep` explícitas para `RustCoreBridge`.
- **Android 14/15 24/7**: `foregroundServiceType="dataSync"` + `PARTIAL_WAKE_LOCK` + `WIFI_MODE_FULL_LOW_LATENCY` + `MulticastLock`.
- **Red Local + WAN**: Dual-stack IPv4/IPv6 (`[::]:19132`), anuncio mDNS con registro `A + AAAA`, `NetworkCallback`, SSDP/UPnP con cooldown y detector CGNAT vía `api.ipify.org`.
- **Multi-ABI nativo (`arm64-v8a`, `armeabi-v7a`, `x86_64`)**: Splits APK y `cargo ndk` configurados para los 3 ABIs sin dependencias C externas (crates Rust puros: `blake3`, `aho-corasick`, `rstar`, `ed25519-dalek`).
- **Olas 31–38 (Vanilla Completo + Experimental `/lab`)**:
  - Vanilla: Océanos/Waterlogging, Biomas/Clima/Mobs, Aldeas/Comercio, Jefes/Raids/Escudo/Elytra/Ballesta/Tridente, GUIs `0x93`, Redstone/Cobre/Sculk, Command Blocks y Scoreboard/Logros.
  - Experimental `/lab`: Aislamiento estricto en `experimental_worlds/`, hibernación <50 ms, guardián térmico, backups CAS BLAKE3 + rollback quirúrgico, filtro Vesta, RetroForge STUN/Ed25519/FEC, mazmorras WFC, `rstar` claims, Mundo Vivo y Modo Fiesta por acelerómetro.
  - QA offline 2 bots: `cargo run --bin qa_harness` en CI ejecuta la validación NDJSON de las Olas 36–38.
- **Biometría opcional**: El bloqueo biométrico al iniciar queda desactivado por defecto y puede activarse en Ajustes según la preferencia del usuario.
- **Diagnóstico Fase 1.5**: `LogBuffer` circular (2000 líneas), filtro anti-spam `INT32_MAX` (con modo `--verbose`), exportación `.log` con `FileProvider`.

## Matriz de versiones Bedrock soportadas (Protocol Match)
| Cliente Minecraft Bedrock | Protocolo | Estado en BedrockDroid RS | Notas |
|---|---|---|---|
| `1.26.60` / `26.60` | `2225` | Soportado (NetherNet WebRTC) | MOTD `1.26.60` + `GET/POST /v1/join` |
| `1.26.62` / `26.63` | `2225` | Soportado (`protocol-match`) | Aceptado aunque el semver difiera de `1.26.60` |
| `1.21.51` | `766` | Soportado | Selección desde Carriles / Ajustes |
| `1.21.44` | `748` | Compatibilidad legacy | Selección desde Carriles / Ajustes |
