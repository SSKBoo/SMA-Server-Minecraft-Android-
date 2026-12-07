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
- **Reproducibilidad con `Cargo.lock` en CI**: `rust-core/Cargo.lock` está versionado y el workflow ejecuta `cargo test --locked --lib`, `cargo deny check licenses advisories` y `cargo ndk -t arm64-v8a ... build --release --locked`.
- **Página de memoria 16 KB (Android 15/16)**: `-Wl,-z,max-page-size=16384` en `.cargo/config.toml` más verificación `llvm-readelf` (`0x4000`) y `useLegacyPackaging = false`.
- **JNI + R8/ProGuard**: Reglas `-keep` explícitas para `RustCoreBridge`.
- **Android 14–16 (`targetSdk = 36`) 24/7**: `foregroundServiceType="specialUse"` + `PARTIAL_WAKE_LOCK` + `WIFI_MODE_FULL_LOW_LATENCY` + `MulticastLock`.
- **Dos flavors (`server` y `client`)**: El artefacto `bedrockdroid-rs-apk` incluye las APK `arm64-v8a` de `server` y `client` en variantes `debug` y `release`.
- **Red Local + WAN**: Dual-stack IPv4/IPv6 (`[::]:19132`), anuncio mDNS con registro `A + AAAA`, `NetworkCallback`, SSDP/UPnP con cooldown y detector CGNAT vía `api.ipify.org`.
- **Diagnóstico Fase 1.5**: `LogBuffer` circular (2000 líneas), filtro anti-spam `INT32_MAX` (con modo `--verbose`), exportación `.log` con `FileProvider`.

## Matriz de versiones Bedrock soportadas (Protocol Match)
| Cliente Minecraft Bedrock | Protocolo | Estado en BedrockDroid RS | Notas |
|---|---|---|---|
| `1.26.60` / `26.60` | `2225` | Soportado (NetherNet WebRTC) | MOTD `1.26.60` + `GET/POST /v1/join` |
| `1.26.62` / `26.63` | `2225` | Soportado (`protocol-match`) | Aceptado aunque el semver difiera de `1.26.60` |
| `1.21.51` | `766` | Soportado | Selección desde Carriles / Ajustes |
| `1.21.44` | `748` | Compatibilidad legacy | Selección desde Carriles / Ajustes |
