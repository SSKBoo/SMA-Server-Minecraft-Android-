# Análisis de brechas: BedrockDroid RS vs BDS oficial

**Fecha original:** 2026-11-22 · **Última actualización:** 2026-12-07 (Fases 1–6 cerradas) · **Referencia:** API oficial `net-secondary.web.minecraft-services.net/api/v1.0/download/links`

| Canal | Versión | Protocolo |
|---|---|---|
| BDS estable (Windows/Linux) | **1.26.66.1** | 2225 |
| BDS preview | 1.26.70.26 | 2259 |
| Nuestro servidor (`bedrock_android_core`) | protocolo 2225 (anuncia 1.26.60, `protocol-match`) | 2225 |

Conclusión: protocolo `2225` activo y brechas núcleo (`P0`–`P2`) implementadas en Rust a lo largo de las Fases 1–6; únicamente quedan fuera de alcance las integraciones propietarias de nube/scripting de Mojang.

## Matriz de funcionalidades (estado al cierre de Fase 6)

| Área | BDS 1.26.66 | BedrockDroid RS | Estado / Notas |
|---|---|---|---|
| Transporte NetherNet + señalización `/v1/join` + Mesh Noise `IKpsk2` | ✅ | ✅ | Dual-stack IPv4/IPv6 + flavors `server` y `client` |
| Login / spawn / chunks | ✅ | ✅ | Multichunk 3D con biomas 3D e iluminación incremental (`LightEngine`) |
| Movimiento (cliente autoritativo, sin eco al emisor) | ✅ | ✅ | Broadcast sin eco + física multi-dimensión con `PartialAabbCache` y step-up |
| Abrir inventario (`Interact` OpenInventory → `ContainerOpen`) | ✅ | ✅ | Guardia anti-duplicado y ciclo `ContainerOpen`/`ContainerClose` |
| Rotura y colocación de bloques (`PlayerAuthInput 0x90` v2225) | ✅ | ✅ | Parser completo v2225, `PredictDestroyBlock` y `UseItem` |
| Ver a otros jugadores (`PlayerList` + `AddPlayer`, IDs únicos) | ✅ | ✅ | Runtime ID único por sesión y difusión multijugador |
| ItemStackRequest/Response (inventario server-auth, creativo) | ✅ | ✅ | Implementado con registros embebidos |
| Mundo real (LevelDB, biomas 3D, subchunks, Redstone 26.x) | ✅ | ✅ | Persistencia LevelDB consolidada (`0x31` contenedores, deduplicación en arranque) |
| Entidades/mobs, IA básica, física servidor | ✅ | 🟡 Parcial | Motor base de entidades y colisiones operativo; paridad completa de IA vanilla sigue en evolución |
| Crafteo, recetas, contenedores (cofres, hornos) | ✅ | ✅ | Redstone 26.x, contenedores y crafteo validados en Fase 3–4 |
| Comandos vanilla / consola admin | ✅ | 🟡 Parcial | `/tp`, `/gamemode`, `/time`, `/setblock`, `/save` y consola JNI |
| Autenticación Xbox Live (`serveridentity`) | ✅ | ❌ Fuera de alcance P0/P2 | Feature `auth-xbl` opcional; LAN y Mesh usan identidad local / Noise PSK |
| `.bdpack` / Add-ons / WASM experimental | ✅ (Script API Mojang) | 🟡 Experimental | Carga `.bdpack` y runtime WASM propio (`plugins_wasm.rs`); sin Script API propietario |

## Fuentes reutilizables (licencia y commits concretos)

| Proyecto | Licencia | Commit de referencia | Qué tomamos |
|---|---|---|---|
| `Mojang/bedrock-protocol-docs` | docs oficiales | `d011926b` (1.26.66), `b0c990c8` (1.26.65) | Esquema de paquetes 2225; solo consulta. |
| `df-mc/dragonfly` | MIT | `0f9a3a57` (2026-11-07); `server/session/handler_interact.go`, `handler_player_auth_input.go` | Lógica: `OpenInventory` → `ContainerOpen{window 0, type 0xff, entity -1}` con guardia anti-duplicado; `handleBlockActions` → `PredictDestroyBlock`. |
| `Sandertv/gophertunnel` | MIT | `d7725bfc` (2026-11-22); `packet/player_auth_input.go`, `protocol/input_flags.go`, `protocol/player.go` | Wire format 2225: `InputFlagList` (varuint count + varint ids), opcionales con prefijo `bool`, `PlayerBlockAction{varint action, BlockPos, varint face}`, enumeraciones de flags/acciones. |
| `bedrock-crustaceans/bedrock-rs` | Apache-2.0 | fijado `a730b6bb`; HEAD `3584b7e8` (+17 commits) | Ya incluye `InteractPacket` (v898), `ContainerOpenPacket` (v662), `AddPlayerPacket` (v2225). Los 17 commits nuevos son un **refactor de crates** (`35b4c506` "one crate per protocol version"), sin paquetes nuevos: **no actualizar ahora**. |
| `CloudburstMC/Protocol` | Apache-2.0 | `17a89ac1` (v2225 diagnostics) | Contraste de codec 2225 para P1/P2. |
| `pmmp/BedrockData` | CC0-1.0 | `bdb44a48` (1.26.30) | Datos de recetas/ítems creativos para P1 (requiere ajustar a 1.26.6x). |
| `GeyserMC/Geyser` | MIT | `cb04ea8a` (colisiones 26.60+), `2a2f5afd` (26.66) | Referencia para colisiones y mapeos en P2. |
| `df-mc/goleveldb` | BSD-2 | — | Referencia de formato LevelDB para P2. |

**Hugging Face:** no hay repositorios con código de servidor ni capturas de protocolo 2225 aprovechables
(solo datasets de bloques/imágenes y trayectorias de agentes). No se usa.

> Regla aplicada: se reimplementa en Rust a partir de la especificación y de la lógica observada en proyectos
> con licencia permisiva (MIT/Apache/CC0); no se copia código ni datos propietarios de Mojang.

## Resumen de cierre P0–P2

Las iteraciones P0 (`MovePlayer` sin eco, `ContainerOpen`/`ContainerClose`, parser propio de `PlayerAuthInput 0x90`), P1 (`ItemStackRequest`, inventario, colocación de bloques, jugadores múltiples) y P2 (LevelDB, biomas 3D, `LightEngine`, Redstone, contenedores/crafteo) quedaron implementadas y verificadas en el núcleo Rust antes del cierre de la Fase 6. Ver [CHANGELOG.md](../CHANGELOG.md) y `Logs_Detallados/`.
