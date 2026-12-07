# Dependencias Git y Forks Fijados (`Cargo.toml`)

Este documento registra por qué `rust-core/Cargo.toml` fija revisiones específicas de `bedrock-rs` y aplica `[patch.crates-io]` sobre los forks de primera parte `SSKBoo/nbtx-SD` y `SSKBoo/facet-SD` (auditoría `R-09`).

## Inventario de dependencias fijadas

| Crate / Grupo | Origen fijado | Revisión (`rev`) | Licencia | Motivo del pin / parche |
|---|---|---|---|---|
| `bedrock` (+ subcrates `bedrock_*`) | `https://github.com/bedrock-crustaceans/bedrock-rs.git` | `a730b6bbf28c80dee37ff82d2275f1db9078c03e` | Apache-2.0 (`LICENSE` raíz; aclarado en `rust-core/deny.toml`) | Mantiene compatibilidad estable con protocolo V2225 sin la reestructuración multi-crate posterior. |
| `nbtx` | `https://github.com/SSKBoo/nbtx-SD.git` | `956fe5425c57c918087cfb8ef0e556004d97e892` | MIT / Apache-2.0 | Unifica `nbtx` para `bedrock` y `[patch.crates-io]` evitando resolución a `^4.0` en crates.io. |
| `facet`, `facet-core`, `facet-reflect`, `facet-macros`, `facet-macros-impl` | `https://github.com/SSKBoo/facet-SD.git` | `58a4b2daa0f522257b96fc9ce70bd395596c2e3b` | MIT / Apache-2.0 | Evita duplicidad de `facet-core` en el grafo de compilación y unifica macros/reflexión en el mismo commit. |

## Compuertas automáticas y mantenimiento

1. **Verificación de licencias y advisories**:
   ```bash
   cd rust-core
   cargo deny check licenses advisories
   ```
   Ejecutado en CI (`.github/workflows/android-rust-ci.yml`) y respaldado localmente por `rust-core/deny.toml` (LicenseGuard P0).

2. **Rebase / actualización controlada de un fork o pin**:
   - Actualizar el `rev` exacto en `rust-core/Cargo.toml` (nunca usar ramas flotantes como `main`).
   - Regenerar `rust-core/Cargo.lock` con `cargo check --lib` y verificar con:
     - `cargo clippy --locked --lib -- -D warnings`
     - `cargo test --locked --lib`
     - `cargo deny check licenses advisories`
   - Si cambia el `LICENSE` de `bedrock-rs`, actualizar el `hash` correspondiente en `rust-core/deny.toml`.
