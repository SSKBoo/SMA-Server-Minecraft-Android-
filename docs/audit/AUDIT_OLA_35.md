# Auditoría — Ola 35 (Vanilla · GUIs `0x93`, Redstone y Cableado Final)

## Commit principal
- `f1ead0e` — `feat(vanilla): implement Olas 33-35 living villages, bosses, raids, GUIs, copper/sculk, and gameplay triggers`

## Archivos implicados
- `rust-core/src/inventory.rs`
- `rust-core/src/redstone.rs`
- `rust-core/src/copper_sculk.rs`
- `rust-core/src/scoreboard.rs`
- `rust-core/src/runtime.rs`

## Cobertura implementada verificada
1. **GUIs nativas `ItemStackRequest` (`0x93`) (`inventory.rs`, `runtime.rs`)**
   - Manejo completo en `handle_item_stack_request_bytes_with_gui` para: Yunque (reparación/renombrado con coste de XP), Destilador (`BrewingStand`), Cortapiedras (`Stonecutter`), Mesa de Herrería (`SmithingTable` + templates), Shulker Box (persistencia de contenido dentro del ítem al romper/colocar) y Ender Chest (almacenamiento personal persistente por jugador).
   - Validación única sin doble invocación en la rama Ender Chest.
2. **Redstone funcional (`redstone.rs`, `runtime.rs`)**
   - Propagación de señal 0..15, pistones normales y pegajosos (empuje/retracción de bloques incluyendo bloque de redstone), repetidores con delay, comparadores (comparación y resta, lectura de inventarios), observadores (pulso de 2 ticks ante cambios), dispensadores/soltadores, palancas, botones, placas de presión, tolvas y puertas/trampillas/vallas.
3. **Cobre, Sculk y Cableado Final (`copper_sculk.rs`, `scoreboard.rs`, `runtime.rs`)**
   - Etapas de oxidación de cobre (`CopperOxidationStage`), encerado con honeycomb (`wax`), raspado con hacha (`scrape_with_axe`) y toggle de Copper Bulb por pulso redstone.
   - Sensores Sculk (`SculkSensor`) con frecuencia calibrada y oclusión por bloques de lana (`is_occluded_by_wool`), más `ShriekerState` disparando advertencias hasta invocar al Warden.
   - Command Blocks ejecutables en runtime, Mapas y Libros editables (`BookEdit`), y triggers automáticos de Scoreboard y Logros (al matar mobs, minar, comerciar y completar raids).

## Pruebas unitarias
- `inventory.rs`: `item_stack_request_gui_anvil_smithing_and_stonecutter_work`
- `redstone.rs`: 8 tests de redstone (`r1_lever_...`, `r2_repeater_...`, `r3_sticky_piston_...`, `hopper_...`, etc.)
- `copper_sculk.rs`: `copper_oxidation_wax_scrape_and_bulb_toggle_work`, `sculk_sensor_calibrated_frequency_and_wool_occlusion_work`
- `scoreboard.rs`: `scoreboard_objectives_scores_packets_and_persistence_work`
- `runtime.rs`: `ola35_guis_shulker_copper_sculk_and_triggers_wire_cleanly`
