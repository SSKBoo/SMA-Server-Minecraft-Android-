# BedrockDroid RS

Servidor y cliente Mesh de Minecraft Bedrock nativo para Android `arm64-v8a` (Rust + Kotlin/Compose), con transporte NetherNet (protocolo `2225`, cliente `1.26.60` / `26.60+`) y puente cifrado Noise `IKpsk2`.

## Estado actual (Fases 1-10 + Ola 49)

- **Android API 36 & 16 KB**: `targetSdk = 36`, Predictive Back (`enableOnBackInvokedCallback`), binarios ELF `arm64-v8a` alineados a `0x4000` (16 KB) y `useLegacyPackaging = false`.
- **Dos flavors con `.so` propio (`server` y `client`)**:
  - `server` (`com.bedrockdroid.rs`, perfil `server-full`, APK ~9.6 MiB, `.so` ~7.6 MiB): servidor Bedrock nativo con foreground service `specialUse`, exportación/respaldo de mundo y consola admin.
  - `client` (`com.bedrockdroid.rs.client`, perfil `mesh-client-only`, APK ~2.5 MiB, `.so` ~1.2 MiB): cliente Mesh slim (`MeshClientActivity` / `MeshClientService`) con validación de deep-links `bedrockdroid://mesh?invite=...` y QR.
- **Motor y mundo (Rust)**:
  - Transporte NetherNet + señalización HTTP `/v1/join` dual-stack IPv4/IPv6.
  - Spawn multichunk estable, física multi-dimensión con `PartialAabbCache`, colisiones/step-up y parser completo `PlayerAuthInput (0x90)` v2225.
  - Persistencia real en LevelDB (`0x31` contenedores, biomas 3D, `LightEngine` incremental, Redstone 26.x, inventario y crafteo) con almacén propio en Rust (sin `libleveldb.so` externo).
  - Paquetes `.bdpack` y runtime WASM experimental; comandos de servidor (`/save`, `/setblock`, `/tp`, `/gamemode`, `/time`, consola).
- **ABI**: `arm64-v8a` (`splits.abi.include("arm64-v8a")` en `app/build.gradle.kts`).

## Compilar

### Requisitos
- JDK 17 (Temurin recomendado)
- Android SDK (`platforms;android-36`, `build-tools;36.0.0`; `app/build.gradle.kts` admite fallback local a API 35 si no está instalada la plataforma 36) y NDK `27.2.12479018`
- Rust MSRV `1.98` (CI fijado en `1.100.0`) con target `aarch64-linux-android`
- Gradle `8.10.2` y `cargo-ndk` (`cargo-deny` recomendado para validar licencias/advisories)

### Librería nativa (`arm64-v8a`, dos perfiles)
```bash
cd rust-core
cargo fmt --check
cargo clippy --locked --lib -- -D warnings
cargo clippy --locked --lib --no-default-features --features mesh-client-only -- -D warnings
cargo test --locked --lib
cargo test --locked --lib --no-default-features --features mesh-client-only
cargo deny check licenses advisories

# Servidor completo (runtime/world/storage)
cargo ndk -t arm64-v8a -o ../app/src/server/jniLibs build --release --locked

# Cliente Mesh slim (solo túnel Noise/relay y hooks JNI del cliente)
cargo ndk -t arm64-v8a -o ../app/src/client/jniLibs build --release --locked \
  --no-default-features --features mesh-client-only
```

Cada flavor empaqueta su propio `libbedrock_android_core.so`: `app/src/server/jniLibs` (`server-full`, con almacén LevelDB propio en Rust, sin `libleveldb.so` externo)
y `app/src/client/jniLibs` (`mesh-client-only`, solo túnel Noise/relay y hooks JNI del cliente).
No hay `app/src/main/jniLibs`.

### Tests Kotlin y APKs (flavors `server` y `client`)
```bash
gradle :app:testServerDebugUnitTest :app:testClientDebugUnitTest --no-daemon
gradle assembleDebug assembleRelease --no-daemon
```

Rutas de salida generadas (firma Release via variables `BDROID_*`):
- `app/build/outputs/apk/server/debug/app-server-arm64-v8a-debug.apk`
- `app/build/outputs/apk/server/release/app-server-arm64-v8a-release.apk`
- `app/build/outputs/apk/client/debug/app-client-arm64-v8a-debug.apk`
- `app/build/outputs/apk/client/release/app-client-arm64-v8a-release.apk`

> En CI (sin keystore) el artefacto Release se publica como `*-release-unsigned.apk`.

### Distribución a la comunidad

- A la comunidad **solo se distribuyen los APKs Release firmados** (`app-server-arm64-v8a-release.apk` y `app-client-arm64-v8a-release.apk`).
- **Nunca** se distribuye la APK Debug: mantiene el bypass automático de biometría para pruebas QA/bots (`BuildConfig.DEBUG`) y no debe salir del laboratorio.
- Antes de publicar: `apksigner verify --verbose --print-certs` y `zipalign -c -P 16 4` sobre ambos Release.

## Probar en emulador (`arm64-v8a`)

El AVD usa NAT: el cliente de PC no puede entrar por UDP directamente. Para pruebas locales en emulador:

1. `adb -s emulator-5554 forward tcp:19132 tcp:19132` (señalización TCP NetherNet).
2. Instalar la APK `arm64-v8a`:
   `adb -s emulator-5554 install -r app/build/outputs/apk/server/debug/app-server-arm64-v8a-debug.apk`
3. Arrancar la app y pulsar **Iniciar servidor**.

En el PC: Minecraft Bedrock → Servidores → Agregar servidor → `127.0.0.1:19132`.

Para servir en LAN desde un emulador en Windows existe el helper **exclusivamente de desarrollo** `tools/lan-emulator.ps1` (abre reglas de firewall en perfil `Private` y crea una tarea programada de relay):

```powershell
# PowerShell como administrador, solo para entorno de desarrollo local
powershell -ExecutionPolicy Bypass -File tools\lan-emulator.ps1
```

## Comandos del servidor

| Comando | Efecto |
|---|---|
| `/save` | Guarda los cambios del mundo en almacenamiento persistente. |
| `/setblock <x> <y> <z> <id>` | Coloca/modifica un bloque (`0` = aire) y sincroniza chunk/iluminación. |

> Los comandos que empiezan con `/` llegan como `CommandRequest (0x4d)`, no como `Text (0x09)`.

## CI

GitHub Actions (`.github/workflows/android-rust-ci.yml`) ejecuta 3 jobs:
1. `checks`: `rustfmt`, `clippy --locked`, `cargo test --locked --lib` y `cargo deny check licenses advisories`.
2. `build-rust`: compilación `cargo ndk -t arm64-v8a --locked` y verificación ELF de alineación 16 KB (`LOAD ... 0x4000`).
3. `build-apk`: `:app:testServerDebugUnitTest`, `:app:testClientDebugUnitTest`, `assembleDebug`, `assembleRelease` y publicación del artefacto `bedrockdroid-rs-apk`.

## Documentación y licencias

- `LICENSE` / `NOTICE`: Apache-2.0 y atribuciones de dependencias permisivas.
- `docs/PATCHES_FORKS.md`: justificación y trazabilidad de pins git y forks `SSKBoo/nbtx-SD` y `SSKBoo/facet-SD`.
- `docs/gap-analysis-bds-1.26.66.md`: comparativa actualizada frente a BDS `1.26.66.1`.
- `docs/plan.md`, `docs/testing/`, `docs/protocol/`, `docs/world/persistence.md`.
