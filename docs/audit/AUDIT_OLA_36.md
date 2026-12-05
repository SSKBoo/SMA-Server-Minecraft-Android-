# Auditoría — Ola 36 (Experimental · Base `/lab` y Supervivencia Móvil)

## Commit principal
- `2ce6665` — `feat(experimental): implement Olas 36-38 /lab isolation, BLAKE3 CAS, Vesta, RetroForge STUN/Ed25519/FEC, 2-bot QA harness, WFC, Tactical AI, rstar claims, LivingWorld, and PartyMode`

## Archivos implicados
- `rust-core/Cargo.toml` (`blake3 = "1.5"`, `aho-corasick = "1.1"`)
- `rust-core/src/storage.rs` (`experimental_world_dir`, `is_experimental_world_path`)
- `rust-core/src/lab.rs` (`LabEngine`, `PrebuiltTemplate`, `HibernationSnapshot`, `auto_sanitize_safe`)
- `rust-core/src/backup.rs` (`create_cas_backup`, `list_cas_snapshots`, `surgical_rollback`)
- `rust-core/src/vesta.rs` (`VestaFilter`)
- `rust-core/src/runtime.rs` (`LAB_MODE_ACTIVE`, `active_world_dir`, `/lab`, hook Vesta en `0x4d`/`0x09`, chequeo térmico cada 100 ticks)

## Cobertura implementada verificada
1. **Aislamiento estricto en `experimental_worlds/` (`storage.rs`, `lab.rs`, `runtime.rs`)**
   - Cuando `/lab` está activo (`LAB_MODE_ACTIVE = true`), `active_world_dir` enruta toda la lectura/escritura hacia `experimental_worlds/<level_name>`, protegiendo los mundos Vanilla almacenados en `worlds/`.
   - Verificado por `is_experimental_world_path`.
2. **Menú in-game `/lab` + construcciones prehechas + Undo (`lab.rs`, `runtime.rs`)**
   - Toggles interactivos de características experimentales (`ExperimentalFeature`), generación instantánea con `/lab build <PrebuiltTemplate>` y reversión exacta mediante diario de bloques `/lab undo`.
3. **Hibernación <50 ms (`lab.rs`)**
   - `HibernationSnapshot` comprime/serializa el estado crítico de runtime en memoria/disco midiendo latencia en microsegundos (`last_hibernation_us < 50_000` us).
4. **Guardián térmico `auto_sanitize_safe()` (`lab.rs`, `runtime.rs`)**
   - Lectura periódica térmica y poda progresiva segura (entidades ociosas, distancia de chunks, ticks secundarios) sin pérdida de estructuras del jugador.
5. **Backups CAS BLAKE3 + rollback quirúrgico (`backup.rs`, `lib.rs`)**
   - Deduplicación por hash `blake3` en almacén de objetos (`cas_backups/objects`) y manifiestos por snapshot.
   - `surgical_rollback` restaura selectivamente archivos por prefijo (`region/`, `entities/`, etc.) sin pisar el resto del mundo.
6. **Filtro Vesta (`vesta.rs`, `runtime.rs`)**
   - Detección multipatrón de caja lineal usando `aho-corasick` + rate limit por peer aplicado antes de difundir chat (`0x09`) y formularios/comandos (`0x4d`).

## Pruebas unitarias y QA
- `lab.rs`: tests de aislamiento `experimental_worlds/`, `/lab build` + `/lab undo`, hibernación y `auto_sanitize_safe()`.
- `backup.rs`: dedup BLAKE3 + `surgical_rollback`.
- `vesta.rs`: `vesta_detects_patterns_redacts_and_enforces_rate_limit`.
- `runtime.rs`: `ola36_37_38_lab_isolation_vesta_claims_and_party_mode_wire_cleanly`.
- `bin/qa_harness.rs`: verificación integrada en ejecución dual-bot NDJSON.
