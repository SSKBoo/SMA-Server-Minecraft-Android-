# LOG OLA 49 - Cliente Mesh slim y cierre de hallazgos

- **Fecha**: 2026-12-07
- **Repo**: `C:\IA\bedrockdroid-rs-android-arm64` (main)
- **Base**: `43cf829` (Ola 49) + correcciones de revision
- **Modo**: offline (`CARGO_NET_OFFLINE=true`, gradle `--offline`, `--locked`)
- **Target Rust**: `%TEMP%\bdr-target` (sin `rust-core/target`)
- **NDK**: 27.2.12479018

---

## 1. Features finales (`rust-core/Cargo.toml`)

```
default = ["server-full"]
mesh-client-only = []
server-full = [
  protocol-core, transport-nethernet, embedded-registries,
  dep:acacia-nethernet, dep:acacia-session, dep:p384, dep:sha1, dep:sha2,
  dep:aes, dep:ctr, dep:crc32fast, dep:uuid, dep:bytes, dep:flate2, dep:backtrace
]
full-server = ["server-full", "auth-xbl", "world-level"]
```

- `auth-xbl` (`bedrock/auth-ureq`) y `world-level` (`bedrock/level`) salen del default:
  el servidor usa `auth_online.rs` y `leveldb_store.rs` propios y no referencia
  `bedrock_auth`/`bedrock_level`/`leveldb::`.
- `bdpack-tool`, `dev_server`, `examples/bedrock_ref.rs` y
  `tests/multi_bot_village_house_e2e.rs` quedan con `required-features = ["server-full"]`
  para que `--all-targets` funcione en ambos perfiles.
- `tokio += "signal"` (lo usa el CLI Mesh; `signal-hook-registry` ya estaba en el lock).

## 2. Defensas en `lib.rs` (rama mesh-client-only)

- `setMeshRoleJson` serializa errores con `serde_json::json!({ "error": e })`
  (antes `format!("{{:?}}")`, que podia emitir `\u{e1}` invalido para JSON).
- `registerCrashCallback`, `setCrashProtectionEnabled` y `unregisterCallbacks`
  envueltos en `std::panic::catch_unwind(AssertUnwindSafe(...))`, igual que el resto
  de exports JNI.

## 3. CI y README

- `.github/workflows/android-rust-ci.yml`:
  - `checks`: clippy/test con `--no-default-features --features mesh-client-only`.
  - `build-rust`: limpia `jniLibs` (evita heredar `libleveldb.so` viejo), compila
    server-full -> `src/server/jniLibs` y mesh-client-only -> `src/client/jniLibs`,
    verifica 4x `LOAD 0x4000` en ambos y falla si el `.so` cliente >= 4 MB.
  - `build-apk`: descarga en `app/src/` y verifica ambos jniLibs.
- `README.md`: estado "Fases 1-9 + Ola 49", comandos duales y nota de que no existe
  `app/src/main/jniLibs`.

## 4. Compuerta Rust (final)

```
cargo fmt --check                                                     -> 0
cargo clippy --offline --lib --all-targets -- -D warnings             -> 0
cargo clippy --offline --lib --no-default-features \
             --features mesh-client-only --all-targets -- -D warnings -> 0
cargo test --offline --lib -- --test-threads=12                       -> 253 passed; 0 failed; 2 ignored
cargo test --offline --lib --no-default-features \
             --features mesh-client-only                              -> 12 passed; 0 failed
cargo test --offline --test multi_bot_village_house_e2e               -> 1 passed; 0 failed
cargo deny --offline check licenses                                   -> licenses ok
```

## 5. `.so` ARM64

| Perfil | Archivo | Bytes | MiB | LOAD 0x4000 |
|---|---|---:|---:|---|
| server-full | `app/src/server/jniLibs/arm64-v8a/libbedrock_android_core.so` | 7,974,576 | 7.61 | 4/4 |
| mesh-client-only | `app/src/client/jniLibs/arm64-v8a/libbedrock_android_core.so` | 1,221,152 | 1.16 | 4/4 |

- `NEEDED` en ambos: solo `liblog`, `libdl`, `libm`, `libc` (sin `libleveldb`).
- Retirado `libleveldb.so` stale de `app/src/server/jniLibs` (ya no se genera al no
  usar `bedrock/level` y no hay simbolos `leveldb` en el `.so`).

## 6. APKs (firmados, 16 KB)

```
gradle :app:testServerDebugUnitTest :app:testClientDebugUnitTest assembleDebug assembleRelease
  -> BUILD SUCCESSFUL
Kotlin tests server/client -> 21 + 21, 0 failures
```

| APK | Bytes | MiB |
|---|---:|---:|
| `app-server-arm64-v8a-release.apk` | 10,061,616 | 9.60 |
| `app-client-arm64-v8a-release.apk` | 2,663,522 | 2.54 |
| `app-server-arm64-v8a-debug.apk` | 33,816,933 | 32.25 |
| `app-client-arm64-v8a-debug.apk` | 25,902,909 | 24.70 |

- Servidor recuperado: 10,498,233 B -> 10,061,616 B (-436,617 B, ~426 KiB) al sacar
  auth-xbl/world-level y el `libleveldb.so` stale (~334 KiB).
- Cliente: 2.66 MB (release), `.so` 1.16 MB.
- Contenido nativo: cliente solo `libbedrock_android_core.so`; servidor solo
  `libbedrock_android_core.so` (sin LevelDB).
- `apksigner verify` server/client -> Verifies (v2).
- `zipalign -c -P 16 4`: client-debug 0, client-release 0, server-debug 0,
  server-release 0.

## 7. Drive (solo Release)

| Archivo | SHA-256 |
|---|---|
| `BedrockDroid-Server-v0.21.1.apk` | `DDBB7F92421A1B9FC97988B933AF3FB325E7DF15C35BA750C66AA8E145B07CDB` |
| `BedrockDroid-MeshClient-v0.21.1.apk` | `90154C2C186ABB532D81315C5FBEA3D29692EE4F6247BF17674C6F2AE4FD0B77` |

APKs Debug no se copian.

## 8. Smoke test del cliente slim (emulador)

- AVD `nexomesh_test3` (x86_64 + libndk_translation, abilist arm64-v8a).
- Instalacion OK; `nativeloader` carga `libbedrock_android_core.so` arm64-v8a.
- 0 `UnsatisfiedLinkError`, 0 `JNI DETECTED ERROR`, 0 FATAL, 0 ANR.
- Invite sintetica valida -> `setMeshSecretKey` + `setMeshRoleJson(client)` OK
  (UI "Conectando...", Sala smoke); "Desconectar" -> role off y servicio detenido.
- Sin host no se completa P2P real (esperado).

## 9. Pendiente fuera del repo

- `NOTA_MAESTRA_BEDROCKDROID_RS_PRODUCCION` es un puntero a Google Doc
  (no editable desde el repo). Debe actualizarse manualmente con:
  tests 253 (server) / 12 (client), `.so` 7.61/1.16 MiB, APKs 9.60/2.54 MiB y los
  SHA-256 de la seccion 7.
- `LOG_FASE_09...` conserva los tamanos/hashes historicos de su fecha; este log es
  el vigente para Ola 49.
