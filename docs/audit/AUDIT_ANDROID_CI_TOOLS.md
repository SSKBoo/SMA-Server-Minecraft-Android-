# Auditoría — Android Launcher, Gradle, CI y Herramientas (Olas 31–38)

## Commit principal
- `196bfdc` — `feat(android,ci,tools): wire Olas 36-38 JNI, optional biometrics, multi-ABI APK, accelerometer sensor, and QA CI`

## Archivos modificados o creados (13 archivos, +368 / -24)
1. **Gradle & Manifest (`app/build.gradle.kts`, `app/src/main/AndroidManifest.xml`)**
   - Ampliados los ABI splits a `"arm64-v8a"`, `"armeabi-v7a"` y `"x86_64"` para coincidir 1:1 con `cargo ndk` del CI.
   - `versionCode = 14`, `versionName = "0.38.0"`.
   - Declarado `<uses-feature android:name="android.hardware.sensor.accelerometer" android:required="false" />`.
2. **Puente JNI Kotlin ↔ Rust (`RustCoreBridge.kt` vs `rust-core/src/lib.rs`)**
   - Paridad exacta **30/30** (`0` discrepancias) añadiendo los 7 nuevos métodos `*Safe` y `@JvmStatic external fun`:
     - `setExperimentalLabMode(Boolean): Boolean`
     - `getExperimentalLabStatusJson(): String`
     - `pushSensorTelemetry(Float, Float, Float, Long): String`
     - `createCasBackup(String): String`
     - `surgicalRollback(String, String): String`
     - `getRetroForgePolicyJson(): String`
     - `setRetroForgePolicyJson(String): Boolean`
3. **Biometría Opcional & Preferencias (`MainActivity.kt`, `LauncherModels.kt`, `SettingsScreen.kt`)**
   - Añadidos `biometricLockEnabled: Boolean = false`, `experimentalLabEnabled: Boolean = false` y `partyModeSensorEnabled: Boolean = false` en `AndroidLauncherConfig` + persistencia en `LauncherPrefs`.
   - `MainActivity.kt` no bloquea el arranque ni tras 60s en segundo plano a menos que `biometricLockEnabled` esté activado; inicializa `SecureKeyStore` en segundo plano silenciosamente.
   - Nueva tarjeta en `SettingsScreen.kt` para activar/desactivar biometría opcional, modo `/lab` aislado (`experimental_worlds/`), Modo Fiesta por acelerómetro y disparar backups CAS BLAKE3.
4. **SensorManager & Servicio 24/7 (`AccelerometerPartySensor.kt`, `ServerForegroundService.kt`, `EngineLaunchPlanner.kt`)**
   - `AccelerometerPartySensor` escucha `Sensor.TYPE_ACCELEROMETER` en `HandlerThread` dedicado con throttling cada 100 ms y envía telemetría a `RustCoreBridge.pushSensorTelemetrySafe`.
   - `ServerForegroundService` sincroniza `setExperimentalLabModeSafe` al arrancar carriles `BEDROCK`/`HYBRID` y libera limpiamente el sensor en `onTimeout()` / `onDestroy()`.
   - `EngineLaunchPlanner.kt` añade soporte CLI para `cas backup`, `cas rollback` y reenvío de `/lab`, `/claim` y comandos slash hacia `executeServerConsoleCommandSafe`.
5. **CI y Scripts Host (`android-rust-ci.yml`, `README_COMPILAR_GITHUB.md`, `tools/bedrock_lan_relay.py`, `tools/start-test-session.ps1`)**
   - Removidas banderas `--locked` de `cargo clippy`, `cargo test` y `cargo ndk` dado que `Cargo.lock` se regenera en cada ejecución de CI; clave de caché corregida a `hashFiles('rust-core/Cargo.toml')`.
   - Añadido paso `cargo run --bin qa_harness` en el job `checks` para validar las Olas 36–38.
   - `bedrock_lan_relay.py` admite puerto opcional `[be4|le4|raw] [udp_port]` y `start-test-session.ps1` agrega `-RunQaHarness`.
