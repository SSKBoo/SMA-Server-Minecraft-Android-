# LOG REMEDIACIÓN AUDITORÍA — `AUDITORIA_BEDROCKDROID_RS_2026-12-07.txt`

- **Fecha**: 2026-12-07
- **Repositorio**: `C:\IA\bedrockdroid-rs-android-arm64`
- **Rama**: `main`
- **Commit principal de remediación**: `c6d4e6a`

---

## 1. Contraste de Auditoría vs Código Real

| Ítem / Área | Veredicto en código real | Acción tomada |
| --- | --- | --- |
| **`R-03` (`POST_NOTIFICATIONS`)** | **Falso positivo parcial**: `MainActivity.kt` (`server`) **sí** solicita `POST_NOTIFICATIONS` en Android 13+; solo aplica a `MeshClientActivity.kt` (`client`). | Preservado `MeshClientActivity.kt` sin tocar por alcance acordado. |
| **`R-16` (`.gdoc` trackeados)** | **Falso positivo**: `git ls-files "*.gdoc"` devolvió `0` archivos (`*.gdoc` ya estaba en `.gitignore`). | Sin cambios requeridos. |
| **`R-11` (PSK en QR/invite)** | **Sin fuga activa**: ni `MeshInviteValidator.kt` ni `mesh_tunnel.rs` registran el PSK en logs o errores. | Validado limpio; sin cambios de código. |
| **Bug extra CI (`upload-artifact`)** | **Real (no detectado en auditoría)**: `.github/workflows/android-rust-ci.yml` apuntaba a `app/build/outputs/apk/debug/*.apk` y `release/*.apk` con `if-no-files-found: error`, fallando con `productFlavors` (`server`/`client`). | Corregido a `app/build/outputs/apk/**/*.apk`. |
| **`R-01`, `R-02`, `R-04`, `R-08`, `R-09` (CI + `deny.toml`)** | **Reales** | SDK 36 en CI, `arm64-v8a` único + check `llvm-readelf` (`0x4000`), Rust toolchain `"1.100.0"`, `cargo deny check licenses advisories`, `:app:testServerDebugUnitTest` y `:app:testClientDebugUnitTest`, `[advisories]` en `rust-core/deny.toml`. |
| **`R-04` (Tests Kotlin duplicados)** | **Real** | Consolidados en `ui/QrCodeEncoderTest.kt` y `model/MeshInviteValidatorTest.kt`; eliminados duplicados de raíz de test. |
| **`R-15` (Icono adaptativo launcher)** | **Real** | Añadidos `ic_launcher_background.xml`, `ic_launcher_foreground.xml`, `mipmap-anydpi-v26/ic_launcher*.xml` y referencias en `AndroidManifest.xml`. |
| **`R-09`, `R-12`, `R-13`, `R-14` (Docs y Licencias)** | **Reales** | Creados `LICENSE` (Apache-2.0), `NOTICE` y `docs/PATCHES_FORKS.md`; añadida advertencia `SOLO DESARROLLO` en `tools/lan-emulator.ps1`; actualizados `README.md`, `README_COMPILAR_GITHUB.md` y `docs/gap-analysis-bds-1.26.66.md`. |

---

## 2. Verificación Técnica Ejecutada

1. **`cargo deny --offline check licenses`** (`rust-core`):
   - Resultado: **`licenses ok`** (`exit 0`). *(Nota: `advisories` se verifica con red en CI).*
2. **Pruebas unitarias Kotlin (`server` + `client`) + APKs**:
   - Comando: `gradle :app:testServerDebugUnitTest :app:testClientDebugUnitTest assembleDebug assembleRelease --offline --no-daemon`
   - Resultado: **`BUILD SUCCESSFUL`** (`exit 0`, `178 actionable tasks`).
   - Tests ejecutados: **15/15 PASS** en `serverDebugUnitTest` + **15/15 PASS** en `clientDebugUnitTest` (`0 failures`, `0 errors`, `0 skipped`), incluyendo `ui.QrCodeEncoderTest` (`2`) y `model.MeshInviteValidatorTest` (`3`).
3. **Alineación 16 KB ZIP (`zipalign -c -P 16 4`) en los 4 APKs regenerados**:
   - `app/build/outputs/apk/client/debug/app-client-arm64-v8a-debug.apk`: **`24.65 MB` — `OK (16KB)`**
   - `app/build/outputs/apk/client/release/app-client-arm64-v8a-release-unsigned.apk`: **`8.91 MB` — `OK (16KB)`**
   - `app/build/outputs/apk/server/debug/app-server-arm64-v8a-debug.apk`: **`24.61 MB` — `OK (16KB)`**
   - `app/build/outputs/apk/server/release/app-server-arm64-v8a-release-unsigned.apk`: **`9.3 MB` — `OK (16KB)`**
   - Copias sincronizadas en `C:\IA\Mi-Unidad-Drive\BedrockDroid-*-v0.21.1*.apk`.

---

## 3. Exclusiones Preservadas

- `app/src/main/java/com/bedrockdroid/rs/security/BiometricAuthManager.kt`: **intacto y sin commitear** (bypass temporal de biometría para bots preservado por orden del usuario).
- `app/src/client/java/com/bedrockdroid/rs/client/MeshClientActivity.kt` y `MeshClientService.kt`: **no modificados**.
- `AUDITORIA_BEDROCKDROID_RS_2026-12-07.txt`: **intacto y sin commitear**.
