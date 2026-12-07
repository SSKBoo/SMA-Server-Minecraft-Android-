package com.bedrockdroid.rs.model

enum class HardwareTierOption(
    val id: String,
    val label: String,
    val summary: String
) {
    AUTO("Auto", "Auto", "Detecta RAM y núcleos del dispositivo"),
    ECO("Eco", "Eco (Gama Baja)", "Simulación 2 chunks, tope 48 mobs, ticks fluidos 1/2"),
    STANDARD("Standard", "Standard (Media)", "Simulación 4 chunks, tope 120 mobs, balanceado"),
    FULL("Full", "Full (Gama Alta)", "Simulación 6 chunks, tope 256 mobs, máximo alcance");

    companion object {
        fun fromId(raw: String?): HardwareTierOption {
            val norm = raw?.trim()?.lowercase().orEmpty()
            return when (norm) {
                "eco", "low", "1" -> ECO
                "standard", "std", "mid", "medium", "2" -> STANDARD
                "full", "high", "ultra", "3" -> FULL
                else -> AUTO
            }
        }
    }
}

fun selectHardwareTier(raw: String?, ramMb: Int = 4096, cpuCores: Int = 4): HardwareTierOption {
    val chosen = HardwareTierOption.fromId(raw)
    if (chosen != HardwareTierOption.AUTO) return chosen
    return when {
        ramMb <= 4096 || cpuCores <= 4 -> HardwareTierOption.ECO
        ramMb <= 7168 || cpuCores <= 6 -> HardwareTierOption.STANDARD
        else -> HardwareTierOption.FULL
    }
}

fun hardwareRecommendationText(section: String, tier: HardwareTierOption): String {
    val tierAdvice = when (tier) {
        HardwareTierOption.ECO -> "Perfil Eco activo: mantén <=2 packs activos, evita mundos >250 MB y usa distancia de simulación 2."
        HardwareTierOption.STANDARD -> "Perfil Standard activo: soporta hasta 5 packs ligeros y multijugador fluido con 4 chunks."
        HardwareTierOption.FULL -> "Perfil Full activo: capacidad alta para packs pesados, 6 chunks de simulación y 256 mobs."
        HardwareTierOption.AUTO -> "Perfil Auto activo: se ajusta automáticamente según RAM y núcleos del SoC."
    }
    return when (section.lowercase()) {
        "mundos" -> "$tierAdvice\n\nAviso .mcworld: siempre pasa por Terr PlanGate (inspección previa) y crea backup automático si el mundo ya existe."
        "addons" -> "$tierAdvice\n\nConflictos: desactiva packs duplicados con el mismo UUID o behavior packs incompatibles antes de iniciar."
        "admin" -> "$tierAdvice\n\nNiveles OP (0..4): 0=Miembro, 1=Bypass Spawn, 2=GameMaster (/gamemode, /tp), 3=Admin (/kick, /ban), 4=Owner (/stop)."
        else -> tierAdvice
    }
}

data class McworldPlanUi(
    val valid: Boolean = false,
    val worldName: String = "",
    val targetWorldId: String = "",
    val chunksDetected: Int = 0,
    val sizeBytes: Long = 0L,
    val entryCount: Int = 0,
    val warnings: List<String> = emptyList(),
    val backupRequired: Boolean = false
)

data class WorldItemUi(
    val id: String,
    val name: String,
    val seed: Long,
    val gameType: Int,
    val sizeBytes: Long,
    val active: Boolean,
    val hasLevelDat: Boolean,
    val packsCount: Int
)

data class PackItemUi(
    val uuid: String,
    val name: String,
    val kind: String,
    val sizeBytes: Long,
    val enabled: Boolean
)

data class OpEntryUi(
    val name: String,
    val level: Int
)

data class OnlinePlayerUi(
    val entityId: Long,
    val name: String,
    val x: Double,
    val y: Double,
    val z: Double
)

fun requiredOpLevel(action: String): Int {
    val cmd = action.trim().lowercase().removePrefix("/")
    return when {
        cmd.startsWith("stop") || cmd.startsWith("save-all") || cmd.startsWith("op") || cmd.startsWith("deop") -> 4
        cmd.startsWith("kick") || cmd.startsWith("ban") || cmd.startsWith("allowlist") || cmd.startsWith("whitelist") -> 3
        cmd.startsWith("gamemode") || cmd.startsWith("tp") || cmd.startsWith("give") || cmd.startsWith("weather") || cmd.startsWith("time") -> 2
        cmd.startsWith("say") || cmd.startsWith("me") -> 1
        else -> 0
    }
}

fun isAdminActionAllowed(opLevel: Int, action: String): Boolean {
    val clamped = opLevel.coerceIn(0, 4)
    return clamped >= requiredOpLevel(action)
}

fun opLevelLabel(level: Int): String = when (level.coerceIn(0, 4)) {
    0 -> "0 · Miembro"
    1 -> "1 · Moderador"
    2 -> "2 · GameMaster"
    3 -> "3 · Admin"
    else -> "4 · Owner"
}

// --- Pure Kotlin lightweight JSON parser (JVM unit-test safe without Android org.json stubs) ---

internal object SimpleJson {
    fun parse(input: String): Any? {
        val s = input.trim()
        if (s.isEmpty()) return null
        return Parser(s).parseValue()
    }

    private class Parser(private val s: String) {
        private var pos = 0

        private fun skipWs() {
            while (pos < s.length && s[pos].isWhitespace()) pos++
        }

        fun parseValue(): Any? {
            skipWs()
            if (pos >= s.length) return null
            return when (s[pos]) {
                '{' -> parseObject()
                '[' -> parseArray()
                '"' -> parseString()
                't' -> {
                    if (s.startsWith("true", pos)) {
                        pos += 4
                        true
                    } else null
                }
                'f' -> {
                    if (s.startsWith("false", pos)) {
                        pos += 5
                        false
                    } else null
                }
                'n' -> {
                    if (s.startsWith("null", pos)) {
                        pos += 4
                        null
                    } else null
                }
                else -> parseNumber()
            }
        }

        private fun parseObject(): Map<String, Any?> {
            pos++ // '{'
            val map = LinkedHashMap<String, Any?>()
            skipWs()
            if (pos < s.length && s[pos] == '}') {
                pos++
                return map
            }
            while (pos < s.length) {
                skipWs()
                if (pos >= s.length || s[pos] != '"') break
                val key = parseString()
                skipWs()
                if (pos < s.length && s[pos] == ':') pos++
                val value = parseValue()
                map[key] = value
                skipWs()
                if (pos < s.length && s[pos] == ',') {
                    pos++
                } else {
                    if (pos < s.length && s[pos] == '}') pos++
                    break
                }
            }
            return map
        }

        private fun parseArray(): List<Any?> {
            pos++ // '['
            val list = ArrayList<Any?>()
            skipWs()
            if (pos < s.length && s[pos] == ']') {
                pos++
                return list
            }
            while (pos < s.length) {
                list.add(parseValue())
                skipWs()
                if (pos < s.length && s[pos] == ',') {
                    pos++
                } else {
                    if (pos < s.length && s[pos] == ']') pos++
                    break
                }
            }
            return list
        }

        private fun parseString(): String {
            pos++ // '"'
            val sb = StringBuilder()
            while (pos < s.length) {
                val c = s[pos++]
                if (c == '"') break
                if (c == '\\' && pos < s.length) {
                    when (val esc = s[pos++]) {
                        '"', '\\', '/' -> sb.append(esc)
                        'b' -> sb.append('\b')
                        'f' -> sb.append('\u000C')
                        'n' -> sb.append('\n')
                        'r' -> sb.append('\r')
                        't' -> sb.append('\t')
                        'u' -> {
                            if (pos + 4 <= s.length) {
                                val code = s.substring(pos, pos + 4).toIntOrNull(16)
                                if (code != null) sb.append(code.toChar())
                                pos += 4
                            }
                        }
                        else -> sb.append(esc)
                    }
                } else {
                    sb.append(c)
                }
            }
            return sb.toString()
        }

        private fun parseNumber(): Number? {
            val start = pos
            while (pos < s.length && (s[pos].isDigit() || s[pos] in "-+.eE")) pos++
            val raw = s.substring(start, pos)
            if (raw.isEmpty()) return null
            return if (raw.contains('.') || raw.contains('e') || raw.contains('E')) {
                raw.toDoubleOrNull()
            } else {
                raw.toLongOrNull() ?: raw.toDoubleOrNull()
            }
        }
    }
}

@Suppress("UNCHECKED_CAST")
fun parseMcworldPlanJson(raw: String): McworldPlanUi {
    val obj = SimpleJson.parse(raw) as? Map<String, Any?> ?: return McworldPlanUi()
    val warnings = (obj["warnings"] as? List<*>)?.mapNotNull { it?.toString() } ?: emptyList()
    return McworldPlanUi(
        valid = obj["valid"] as? Boolean ?: false,
        worldName = obj["world_name"]?.toString().orEmpty(),
        targetWorldId = obj["target_world_id"]?.toString().orEmpty(),
        chunksDetected = (obj["chunks_detected"] as? Number)?.toInt() ?: 0,
        sizeBytes = (obj["size_bytes"] as? Number)?.toLong() ?: 0L,
        entryCount = (obj["entry_count"] as? Number)?.toInt() ?: 0,
        warnings = warnings,
        backupRequired = obj["backup_required"] as? Boolean ?: false
    )
}

@Suppress("UNCHECKED_CAST")
fun parseWorldsListJson(raw: String): List<WorldItemUi> {
    val arr = SimpleJson.parse(raw) as? List<*> ?: return emptyList()
    return arr.mapNotNull { item ->
        val o = item as? Map<String, Any?> ?: return@mapNotNull null
        WorldItemUi(
            id = o["id"]?.toString().orEmpty(),
            name = o["name"]?.toString().orEmpty(),
            seed = (o["seed"] as? Number)?.toLong() ?: 12345L,
            gameType = (o["game_type"] as? Number)?.toInt() ?: 0,
            sizeBytes = (o["size_bytes"] as? Number)?.toLong() ?: 0L,
            active = o["active"] as? Boolean ?: false,
            hasLevelDat = o["has_level_dat"] as? Boolean ?: false,
            packsCount = (o["packs_count"] as? Number)?.toInt() ?: 0
        )
    }
}

@Suppress("UNCHECKED_CAST")
fun parseWorldPacksJson(raw: String): List<PackItemUi> {
    val arr = SimpleJson.parse(raw) as? List<*> ?: return emptyList()
    return arr.mapNotNull { item ->
        val o = item as? Map<String, Any?> ?: return@mapNotNull null
        PackItemUi(
            uuid = o["uuid"]?.toString().orEmpty(),
            name = o["name"]?.toString().orEmpty(),
            kind = o["kind"]?.toString().orEmpty(),
            sizeBytes = (o["size_bytes"] as? Number)?.toLong() ?: 0L,
            enabled = o["enabled"] as? Boolean ?: true
        )
    }
}

@Suppress("UNCHECKED_CAST")
fun parseOpsListJson(raw: String): List<OpEntryUi> {
    val arr = SimpleJson.parse(raw) as? List<*> ?: return emptyList()
    return arr.mapNotNull { item ->
        val o = item as? Map<String, Any?> ?: return@mapNotNull null
        OpEntryUi(
            name = o["name"]?.toString().orEmpty(),
            level = ((o["level"] as? Number)?.toInt() ?: 0).coerceIn(0, 4)
        )
    }
}

@Suppress("UNCHECKED_CAST")
fun parseOnlinePlayersJson(raw: String): List<OnlinePlayerUi> {
    val arr = SimpleJson.parse(raw) as? List<*> ?: return emptyList()
    return arr.mapNotNull { item ->
        val o = item as? Map<String, Any?> ?: return@mapNotNull null
        OnlinePlayerUi(
            entityId = (o["entity_id"] as? Number)?.toLong() ?: 0L,
            name = o["name"]?.toString().orEmpty(),
            x = (o["x"] as? Number)?.toDouble() ?: 0.0,
            y = (o["y"] as? Number)?.toDouble() ?: 64.0,
            z = (o["z"] as? Number)?.toDouble() ?: 0.0
        )
    }
}

@Suppress("UNCHECKED_CAST")
fun parseConfiguredHardwareTier(rawJson: String): HardwareTierOption? {
    val obj = SimpleJson.parse(rawJson) as? Map<String, Any?> ?: return null
    val configured = (obj["configured_tier"] as? String)?.trim().orEmpty()
    val effective = (obj["effective_tier"] as? String)?.trim().orEmpty()
    val candidate = configured.ifBlank { effective }
    return if (candidate.isBlank()) null else HardwareTierOption.fromId(candidate)
}

@Suppress("UNCHECKED_CAST")
fun mergeServerPropertiesIntoConfig(
    current: AndroidLauncherConfig,
    propsJson: String,
    allowJavaPortUpdate: Boolean = true
): AndroidLauncherConfig {
    val obj = SimpleJson.parse(propsJson) as? Map<String, Any?> ?: return current
    val rawName = (obj["server_name"] as? String)?.trim().orEmpty()
    val rawJavaPort = (obj["java_port"] as? Number)?.toInt()
    val nextName = if (rawName.isNotEmpty()) rawName else current.serverName
    val nextJavaPort = if (allowJavaPortUpdate && rawJavaPort != null && rawJavaPort in 1024..65535) {
        rawJavaPort
    } else {
        current.javaPort
    }
    return current.copy(serverName = nextName, javaPort = nextJavaPort)
}
