# Auditoría — Ola 33 (Vanilla · Aldeas y Aldeanos Vivos)

## Commit principal
- `f1ead0e` — `feat(vanilla): implement Olas 33-35 living villages, bosses, raids, GUIs, copper/sculk, and gameplay triggers`

## Archivos implicados
- `rust-core/src/structures.rs`
- `rust-core/src/trading.rs`
- `rust-core/src/entities.rs`
- `rust-core/src/runtime.rs`

## Cobertura implementada verificada
1. **Aldeas multi-casa adaptadas al terreno y por bioma (`structures.rs`)**
   - Generación adaptada al heightmap con casas diferenciadas por bioma, plaza con campana (`bell`), caminos de tierra apisonada (`dirt_path`), herrería, cultivos comunales, y spawn de Iron Golem y gatos de aldea.
2. **Ventana nativa de comercio y profesiones (`trading.rs`, `runtime.rs`)**
   - Al interactuar con el aldeano (`Interact`), apertura del UI `UpdateTrade` con ofertas según `VillagerProfession` vinculada a su mesa de trabajo (`from_workstation`) y nivel (`VillagerLevel`: Novato → Maestro).
3. **Rutinas día/noche, reproducción, curación y restock (`trading.rs`, `entities.rs`, `runtime.rs`)**
   - `VillagerScheduleActivity` (`villager_activity_for_time`) coordinando desplazamiento real mediante `EntityWorld::step_toward_target` (trabajo, reunión en campana, sueño en cama).
   - Reproducción por comida/camas, curación de aldeano zombi con manzana dorada + poción de debilidad otorgando descuento permanente (`trade_with_hero_discount` / descuento de curación), y restock real hasta dos veces por día (`restock_if_due`).

## Pruebas unitarias
- `trading.rs`: `trade_validates_funds_and_max_uses`, `villager_restocks_twice_per_day_and_levels_up`, `villager_professions_schedule_cure_discount_and_trade_packet_work`
- `runtime.rs`: `ola33_villager_village_trade_and_curing_wire_cleanly`
