# LOG PEND-02, PEND-03 y Firma Release — BedrockDroid RS

- **Fecha**: 2026-12-07
- **Repositorio**: `C:\IA\bedrockdroid-rs-android-arm64`
- **Rama**: `main`

---

## 1. Cambios Implementados

1. **`PEND-02` — Puerto Cliente Mesh persistente (`PanelScreen.kt` + `LauncherModels.kt`)**:
   - Se movió el puerto activo del Cliente Mesh de un `remember` local a `ServerRuntimeState.activeClientMeshPort` y se incorporó `resolveMeshPlayPort(...)`.
   - El botón **Jugar** y el banner de estado ahora derivan el puerto desde `meshStatusRaw` (`local_bedrock_port`), `ServerRuntimeState.activeClientMeshPort`, o el fallback `bedrockPort + 2` cuando el servidor local está encendido, conservando `19134` tras cambiar de pestaña.
2. **`PEND-02` — Hidratación y sincronización en `SettingsScreen.kt` (`+ WorldAdminModels.kt`)**:
   - Al entrar en `SettingsScreen`, `LaunchedEffect(laneDir)` consulta también `RustCoreBridge.getHardwareProfileJsonSafe()` e hidrata `selectedHwTier` mediante `parseConfiguredHardwareTier(...)` sin revertir a `Auto`.
   - Si ya existía `server.properties`, `mergeServerPropertiesIntoConfig(...)` sincroniza `server_name` y `java_port` hacia la configuración UI (`javaPort` bloqueado si `isRunning`).
   - Los cambios a `config.serverName` y `config.javaPort` en Ajustes se sincronizan automáticamente (debounce `400 ms`) hacia `server.properties` en Rust mediante `updateServerConfigJsonSafe(...)`, sin esperar al botón manual.
3. **`PEND-03` — Permiso `POST_NOTIFICATIONS` en Cliente Mesh (`MeshClientActivity.kt`)**:
   - En `onCreate`, Android 13+ (`Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU`) solicita `Manifest.permission.POST_NOTIFICATIONS` (`requestCode = 1002`).
   - En `MeshClientScreen`, se monitorea el permiso en `ON_RESUME` y, si falta, se muestra una tarjeta de aviso con acceso directo a `Settings.ACTION_APP_NOTIFICATION_SETTINGS`.
4. **Firma Release con Keystore Propio (fuera del repositorio)**:
   - Keystore PKCS12 RSA-4096 (validez `9,125` días / 25 años) generado fuera del repo en `C:\IA\keystore\bedrockdroid-release.jks` (`alias = bedrockdroid-release`), con script de variables `C:\IA\keystore\keystore.env.ps1` protegido por ACL NTFS para el usuario propietario.
   - Añadido `*.p12` a `.gitignore` (complementando `*.jks` y `*.keystore`).
   - Certificado público SHA-256: `1e:60:6e:74:a9:f8:fc:97:dc:0f:b7:21:a9:e6:88:6d:87:e2:bf:7b:08:68:96:13:3b:bc:7c:1d:a7:43:21:3c` (`CN=BedrockDroid RS, OU=Community Release, O=SSKBoo, L=Local, ST=NA, C=MX`).

---

## 2. Verificación Ejecutada

- **Gradle Offline Tests + Build**:
  - `gradle :app:testServerDebugUnitTest :app:testClientDebugUnitTest assembleDebug assembleRelease --offline --no-daemon` -> **`BUILD SUCCESSFUL` (`exit 0`, 180 tasks)**
  - **`serverDebugUnitTest`**: `18` tests, `0` failures, `0` errors, `0` skipped.
  - **`clientDebugUnitTest`**: `18` tests, `0` failures, `0` errors, `0` skipped.
- **Verificación de Firma (`apksigner verify --verbose --print-certs`)**:
  - `app-server-arm64-v8a-release.apk`: **`Verifies`** (APK Signature Scheme v2, mismo SHA-256 `1e606e74...213c`).
  - `app-client-arm64-v8a-release.apk`: **`Verifies`** (APK Signature Scheme v2, mismo SHA-256 `1e606e74...213c`).
- **Alineación 16 KB (`zipalign -c -P 16 4`)**:
  - `app-server-arm64-v8a-release.apk` (`9.31 MB`): **`OK (16KB)`**
  - `app-client-arm64-v8a-release.apk` (`8.92 MB`): **`OK (16KB)`**
  - `app-server-arm64-v8a-debug.apk` (`24.61 MB`): **`OK (16KB)`**
  - `app-client-arm64-v8a-debug.apk` (`24.65 MB`): **`OK (16KB)`**
- **Drive sincronizado**: copias actualizadas en `C:\IA\Mi-Unidad-Drive\BedrockDroid-*-v0.21.1*.apk`.

---

## 3. Política Biométrica Limpia (`BiometricAuthManager.kt` + `SettingsScreen.kt`)

5. **Bypass automático en Debug y bloqueo opcional en Release**:
   - `app/build.gradle.kts`: habilitado `buildFeatures { buildConfig = true }` para exponer `BuildConfig.DEBUG`.
   - `BiometricAuthManager.kt`: eliminado el bypass hardcoded temporal; `shouldBypassAuth(BuildConfig.DEBUG, isLockEnabled(activity), forcePrompt)` retorna `true` siempre en compilaciones `Debug` (bots/emuladores sin bloqueo) y `true` por defecto en `Release` mientras `"Bloqueo con huella/PIN"` (`biometricLockEnabled`) esté apagado (`false`).
   - `MainActivity.kt`: `onStart` solo re-bloquea tras 60 s en segundo plano cuando `BiometricAuthManager.isAuthRequired(this)` es `true`.
   - `SettingsScreen.kt`: tarjeta `"Seguridad"` con interruptor `"Bloqueo con huella/PIN"` apagado por defecto; en `Release` exige verificar la identidad (`forcePrompt = true`) antes de activarlo.
   - `SecureKeyStore.kt`: preservado sin `setUserAuthenticationRequired(true)` (solo `setUnlockedDeviceRequired(true)` en API 28+), manteniendo carga inmediata de la llave X25519 del Túnel Mesh.
   - Verificación post-cambio: `gradle :app:testServerDebugUnitTest :app:testClientDebugUnitTest assembleDebug assembleRelease --offline --no-daemon` -> **`BUILD SUCCESSFUL`** (`19` tests en `server` + `19` en `client`, `0 failures`, `0 errors`), `apksigner verify` `Verifies` (Scheme v2, SHA-256 `1e606e74...213c`) y `zipalign -c -P 16 4` `OK (16KB)` en los 4 APKs (`BedrockDroid-Server-v0.21.1.apk` `9.52 MB`, `BedrockDroid-MeshClient-v0.21.1.apk` `8.92 MB`, `BedrockDroid-Server-v0.21.1-debug.apk` `24.61 MB`, `BedrockDroid-MeshClient-v0.21.1-debug.apk` `24.67 MB`).

---

## 4. Exclusiones Preservadas

- `AUDITORIA_BEDROCKDROID_RS_2026-12-07.txt`: **intacto y sin commitear**.
