package com.bedrockdroid.rs.ui

import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.HelpOutline
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.bedrockdroid.rs.engine.EngineLaunchPlanner
import com.bedrockdroid.rs.model.*
import com.bedrockdroid.rs.nativebridge.RustCoreBridge
import com.bedrockdroid.rs.security.BiometricAuthManager
import androidx.fragment.app.FragmentActivity
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File

private enum class WorldsAdminSubTab(val label: String, val sectionKey: String) {
    WORLDS("Mundos", "mundos"),
    ADDONS("Add-ons", "addons"),
    ADMIN("Admin", "admin")
}

@Composable
fun WorldsAdminScreen(
    config: AndroidLauncherConfig,
    hardwareReport: HardwareScanReport?,
    modifier: Modifier = Modifier
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val laneDir = remember(config.activeLane) {
        EngineLaunchPlanner.laneDirectory(context.filesDir, config.activeLane).absolutePath
    }

    var subTab by remember { mutableStateOf(WorldsAdminSubTab.WORLDS) }
    var selectedTier by remember { mutableStateOf(HardwareTierOption.AUTO) }
    var helpSection by remember { mutableStateOf<String?>(null) }
    var statusBanner by remember { mutableStateOf("") }

    var worlds by remember { mutableStateOf<List<WorldItemUi>>(emptyList()) }
    var packs by remember { mutableStateOf<List<PackItemUi>>(emptyList()) }
    var ops by remember { mutableStateOf<List<OpEntryUi>>(emptyList()) }
    var onlinePlayers by remember { mutableStateOf<List<OnlinePlayerUi>>(emptyList()) }

    var newWorldName by remember { mutableStateOf("") }
    var newWorldSeed by remember { mutableStateOf("12345") }
    var newWorldGamemode by remember { mutableStateOf("survival") }
    var newWorldGenerator by remember { mutableStateOf("overworld") }
    var pendingMcworldPath by remember { mutableStateOf<String?>(null) }
    var pendingPlan by remember { mutableStateOf<McworldPlanUi?>(null) }
    var installedBdpacks by remember { mutableStateOf<List<org.json.JSONObject>>(emptyList()) }
    var pendingBdpackPath by remember { mutableStateOf<String?>(null) }
    var pendingBdpackPlan by remember { mutableStateOf<org.json.JSONObject?>(null) }
    var blueprintWarning by remember { mutableStateOf("") }

    var opPlayerInput by remember { mutableStateOf("") }
    var opLevelInput by remember { mutableIntStateOf(2) }
    var targetPlayerInput by remember { mutableStateOf("") }
    var activeAdminPreviewLevel by remember { mutableIntStateOf(4) }

    fun refreshAll() {
        scope.launch(Dispatchers.IO) {
            val w = parseWorldsListJson(RustCoreBridge.listWorldsJsonSafe(laneDir))
            val p = parseWorldPacksJson(RustCoreBridge.listWorldPacksJsonSafe(laneDir))
            val o = parseOpsListJson(RustCoreBridge.getOpsJsonSafe(laneDir))
            val pl = parseOnlinePlayersJson(RustCoreBridge.listOnlinePlayersJsonSafe())
            val warn = RustCoreBridge.getLastBlueprintParseWarningSafe()
            val bpArr = runCatching {
                val a = org.json.JSONArray(RustCoreBridge.listInstalledBdpacksJsonSafe(laneDir))
                List(a.length()) { a.getJSONObject(it) }
            }.getOrDefault(emptyList())
            withContext(Dispatchers.Main) {
                worlds = w
                packs = p
                ops = o
                onlinePlayers = pl
                installedBdpacks = bpArr
                blueprintWarning = warn
            }
        }
    }

    fun runDestructive(reason: String, action: () -> Unit) {
        val act = context as? FragmentActivity
        if (BiometricAuthManager.isAuthRequired(context) && act != null) {
            BiometricAuthManager.requireAuth(
                activity = act,
                title = "Confirmar acción crítica",
                subtitle = reason,
                onSuccess = action,
                onError = { statusBanner = "Auth cancelada/fallida: $it" }
            )
        } else {
            action()
        }
    }

    LaunchedEffect(laneDir) {
        refreshAll()
    }

    val mcworldPicker = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.OpenDocument()
    ) { uri: Uri? ->
        if (uri == null) return@rememberLauncherForActivityResult
        scope.launch(Dispatchers.IO) {
            val tmpFile = File(context.cacheDir, "terr_plangate_import.mcworld")
            val copied = runCatching {
                context.contentResolver.openInputStream(uri)?.use { input ->
                    tmpFile.outputStream().use { output -> input.copyTo(output) }
                }
                tmpFile.exists() && tmpFile.length() > 0L
            }.getOrDefault(false)

            if (!copied) {
                withContext(Dispatchers.Main) {
                    statusBanner = "No se pudo leer el archivo .mcworld seleccionado"
                }
                return@launch
            }
            val planRaw = RustCoreBridge.inspectMcworldPlanSafe(tmpFile.absolutePath, laneDir, "")
            val parsed = parseMcworldPlanJson(planRaw)
            withContext(Dispatchers.Main) {
                pendingMcworldPath = tmpFile.absolutePath
                pendingPlan = parsed
            }
        }
    }

    val bdpackPicker = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.OpenDocument()
    ) { uri: Uri? ->
        if (uri == null) return@rememberLauncherForActivityResult
        scope.launch(Dispatchers.IO) {
            val tmpFile = copyUriToTempFile(context, uri, "world_import.bdpack")
            if (tmpFile == null) {
                withContext(Dispatchers.Main) {
                    statusBanner = "No se pudo leer el archivo .bdpack seleccionado"
                }
                return@launch
            }
            val planRaw = RustCoreBridge.inspectBdpackPlanSafe(tmpFile.absolutePath)
            val parsed = runCatching { org.json.JSONObject(planRaw) }.getOrNull()
            withContext(Dispatchers.Main) {
                pendingBdpackPath = tmpFile.absolutePath
                pendingBdpackPlan = parsed
            }
        }
    }

    Column(
        modifier = modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(12.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp)
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween
        ) {
            SingleChoiceSegmentedButtonRow(modifier = Modifier.weight(1f)) {
                WorldsAdminSubTab.entries.forEachIndexed { idx, tab ->
                    SegmentedButton(
                        selected = subTab == tab,
                        onClick = { subTab = tab },
                        shape = SegmentedButtonDefaults.itemShape(idx, WorldsAdminSubTab.entries.size)
                    ) {
                        Text(tab.label)
                    }
                }
            }
            Spacer(modifier = Modifier.width(8.dp))
            IconButton(onClick = { helpSection = subTab.sectionKey }) {
                Icon(
                    imageVector = Icons.AutoMirrored.Filled.HelpOutline,
                    contentDescription = "Ayuda contextual"
                )
            }
        }

        if (statusBanner.isNotBlank()) {
            Card(colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.secondaryContainer)) {
                Text(
                    text = statusBanner,
                    modifier = Modifier.padding(10.dp),
                    style = MaterialTheme.typography.bodySmall
                )
            }
        }

        if (blueprintWarning.isNotBlank()) {
            Card(colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.errorContainer)) {
                Column(
                    modifier = Modifier.padding(10.dp),
                    verticalArrangement = Arrangement.spacedBy(4.dp)
                ) {
                    Text(
                        "Blueprint JSON inválido",
                        fontWeight = FontWeight.Bold,
                        color = MaterialTheme.colorScheme.onErrorContainer
                    )
                    Text(
                        blueprintWarning,
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onErrorContainer
                    )
                    TextButton(onClick = {
                        scope.launch(Dispatchers.IO) {
                            // Recarga con laneDir explicito: funciona tambien con el servidor detenido.
                            // Limpia el aviso una vez y relee packs + world stores sin pisarlo.
                            RustCoreBridge.reloadPacksAndWorldSafe(laneDir)
                            refreshAll()
                        }
                    }) { Text("Reintentar") }
                }
            }
        }

        when (subTab) {
            WorldsAdminSubTab.WORLDS -> {
                // Hardware Fallback Selector
                Card(modifier = Modifier.fillMaxWidth()) {
                    Column(modifier = Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text("Modo Hardware Fallback", fontWeight = FontWeight.Bold)
                        Text(selectedTier.summary, style = MaterialTheme.typography.bodySmall)
                        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            HardwareTierOption.entries.forEach { tier ->
                                FilterChip(
                                    selected = selectedTier == tier,
                                    onClick = {
                                        selectedTier = tier
                                        val ramMb = hardwareReport?.ramTotalMb ?: config.rustMaxRamMb
                                        scope.launch(Dispatchers.IO) {
                                            RustCoreBridge.setHardwareTierSafe(tier.id, ramMb)
                                            withContext(Dispatchers.Main) {
                                                statusBanner = "HardwareTier actualizado a ${tier.label}"
                                            }
                                        }
                                    },
                                    label = { Text(tier.id) }
                                )
                            }
                        }
                    }
                }

                // Blueprints de Mundo (.bdworld.json)
                Card(modifier = Modifier.fillMaxWidth()) {
                    Column(modifier = Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        JsonPackSelectorSection(
                            title = "Blueprints de Mundo (.bdworld.json)",
                            area = "worlds",
                            defaultExportName = "custom_world.bdworld.json",
                            showApplyButton = false
                        )
                        Text(
                            text = "Receta editable en texto plano (presets, capas, biomas, minerales). Al crear un mundo se congela dentro de worlds/<id>/world_blueprint.json para evitar cortes al cambiar el blueprint global.",
                            style = MaterialTheme.typography.bodySmall
                        )
                    }
                }

                // Paquetes de Mundo (.bdpack v1)
                Card(modifier = Modifier.fillMaxWidth()) {
                    Column(modifier = Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.SpaceBetween,
                            verticalAlignment = Alignment.CenterVertically
                        ) {
                            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                                Text("Paquetes de Mundo (.bdpack v1)", fontWeight = FontWeight.Bold)
                                HelpTooltipIcon(
                                    title = "Paquete .bdpack v1",
                                    explanation = "Contenedor ZIP validado por SHA-256 para repartir combos cerrados a la comunidad: registros V2225, blueprints .bdworld.json opcionales y packs."
                                )
                            }
                            OutlinedButton(onClick = { bdpackPicker.launch(arrayOf("*/*")) }) {
                                Text("Importar .bdpack", fontSize = 11.sp)
                            }
                        }
                        pendingBdpackPlan?.let { plan ->
                            val valid = plan.optBoolean("valid", false)
                            Card(colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceVariant)) {
                                Column(modifier = Modifier.padding(10.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                                    if (valid) {
                                        Text(
                                            "Previsualización .bdpack: ${plan.optString("pack_id")} (${plan.optString("kind")})",
                                            fontWeight = FontWeight.SemiBold,
                                            fontSize = 12.sp
                                        )
                                        Text(
                                            "Proto ${plan.optInt("target_protocol")} · ${(plan.optLong("size_bytes") / 1024)} KB · SHA-256 OK",
                                            style = MaterialTheme.typography.bodySmall
                                        )
                                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                            Button(onClick = {
                                                val p = pendingBdpackPath ?: return@Button
                                                runDestructive("Instalar ${plan.optString("pack_id")} (.bdpack)") {
                                                    scope.launch(Dispatchers.IO) {
                                                        val res = RustCoreBridge.importAndActivateBdpackSafe(p, laneDir, true)
                                                        withContext(Dispatchers.Main) {
                                                            pendingBdpackPath = null
                                                            pendingBdpackPlan = null
                                                            statusBanner = "Importación .bdpack: $res"
                                                        }
                                                        refreshAll()
                                                    }
                                                }
                                            }) { Text("Confirmar e Instalar") }
                                            OutlinedButton(onClick = {
                                                pendingBdpackPath = null
                                                pendingBdpackPlan = null
                                            }) { Text("Cancelar") }
                                        }
                                    } else {
                                        Text(
                                            "Archivo .bdpack inválido: ${plan.optString("error")}",
                                            color = MaterialTheme.colorScheme.error,
                                            fontSize = 12.sp
                                        )
                                        OutlinedButton(onClick = {
                                            pendingBdpackPath = null
                                            pendingBdpackPlan = null
                                        }) { Text("Cerrar") }
                                    }
                                }
                            }
                        }
                        if (installedBdpacks.isEmpty()) {
                            Text(
                                "Sin .bdpack externo instalado (usando registros embebidos de respaldo).",
                                style = MaterialTheme.typography.bodySmall
                            )
                        } else {
                            installedBdpacks.forEach { bp ->
                                val pid = bp.optString("pack_id")
                                val isAct = bp.optBoolean("active", false)
                                val sizeKb = bp.optLong("size_bytes") / 1024
                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    horizontalArrangement = Arrangement.SpaceBetween,
                                    verticalAlignment = Alignment.CenterVertically
                                ) {
                                    Column(modifier = Modifier.weight(1f)) {
                                        Text("$pid (${bp.optString("kind")})", fontWeight = FontWeight.Medium)
                                        Text(
                                            "Proto ${bp.optInt("target_protocol")} · $sizeKb KB · ${if (isAct) "ACTIVO" else "En espera"}",
                                            style = MaterialTheme.typography.bodySmall
                                        )
                                    }
                                    Switch(
                                        checked = isAct,
                                        onCheckedChange = { next ->
                                            scope.launch(Dispatchers.IO) {
                                                RustCoreBridge.setBdpackActiveSafe(laneDir, pid, next)
                                                refreshAll()
                                            }
                                        }
                                    )
                                }
                            }
                        }
                    }
                }

                // Create + Import .mcworld (Terr PlanGate)
                Card(modifier = Modifier.fillMaxWidth()) {
                    Column(modifier = Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text("Crear o Importar Mundo (Hermetic Bundle)", fontWeight = FontWeight.Bold)
                        OutlinedTextField(
                            value = newWorldName,
                            onValueChange = { newWorldName = it },
                            label = { Text("Nombre del mundo") },
                            singleLine = true,
                            modifier = Modifier.fillMaxWidth()
                        )
                        OutlinedTextField(
                            value = newWorldSeed,
                            onValueChange = { newWorldSeed = it },
                            label = { Text("Semilla") },
                            singleLine = true,
                            modifier = Modifier.fillMaxWidth()
                        )
                        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            listOf("survival" to 0, "creative" to 1, "adventure" to 2).forEach { (gm, _) ->
                                FilterChip(
                                    selected = newWorldGamemode == gm,
                                    onClick = { newWorldGamemode = gm },
                                    label = { Text(gm.replaceFirstChar { it.uppercase() }) }
                                )
                            }
                        }
                        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            listOf("overworld" to "Overworld", "flat" to "Plano").forEach { (g, lbl) ->
                                FilterChip(
                                    selected = newWorldGenerator == g,
                                    onClick = { newWorldGenerator = g },
                                    label = { Text(lbl) }
                                )
                            }
                        }
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            Button(
                                onClick = {
                                    val name = newWorldName.trim().ifEmpty { "Mundo_${worlds.size + 1}" }
                                    val seed = newWorldSeed.trim().toLongOrNull() ?: 12345L
                                    val gameTypeInt = when (newWorldGamemode) {
                                        "creative" -> 1
                                        "adventure" -> 2
                                        else -> 0
                                    }
                                    scope.launch(Dispatchers.IO) {
                                        RustCoreBridge.createWorldJsonSafe(laneDir, name, seed, gameTypeInt)
                                        val cfgRaw = RustCoreBridge.getServerConfigJsonSafe(laneDir)
                                        val cfgObj = runCatching { org.json.JSONObject(cfgRaw) }.getOrDefault(org.json.JSONObject())
                                        cfgObj.put("level_seed", seed)
                                        cfgObj.put("gamemode", newWorldGamemode)
                                        cfgObj.put("generator", newWorldGenerator)
                                        RustCoreBridge.updateServerConfigJsonSafe(laneDir, cfgObj.toString())
                                        withContext(Dispatchers.Main) {
                                            newWorldName = ""
                                            statusBanner = "Mundo '$name' creado ($newWorldGenerator · $newWorldGamemode)"
                                        }
                                        refreshAll()
                                    }
                                }
                            ) { Text("Crear Mundo") }

                            OutlinedButton(
                                onClick = { mcworldPicker.launch(arrayOf("*/*")) }
                            ) { Text("Importar .mcworld") }
                        }
                    }
                }

                // World list
                Card(modifier = Modifier.fillMaxWidth()) {
                    Column(modifier = Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text("Mundos Aislados (${worlds.size})", fontWeight = FontWeight.Bold)
                        if (worlds.isEmpty()) {
                            Text("Aún no hay mundos registrados en worlds/.", style = MaterialTheme.typography.bodySmall)
                        } else {
                            worlds.forEach { w ->
                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.SpaceBetween
                                ) {
                                    Column(modifier = Modifier.weight(1f)) {
                                        Text(
                                            text = if (w.active) "${w.name} (ACTIVO)" else w.name,
                                            fontWeight = if (w.active) FontWeight.Bold else FontWeight.Normal
                                        )
                                        Text(
                                            text = "ID: ${w.id} · Seed: ${w.seed} · Packs: ${w.packsCount} · ${w.sizeBytes / 1024} KB",
                                            style = MaterialTheme.typography.bodySmall
                                        )
                                    }
                                    if (!w.active) {
                                        TextButton(onClick = {
                                            scope.launch(Dispatchers.IO) {
                                                RustCoreBridge.selectActiveWorldSafe(laneDir, w.id)
                                                withContext(Dispatchers.Main) {
                                                    statusBanner = "Mundo activo cambiado a ${w.name}"
                                                }
                                                refreshAll()
                                            }
                                        }) { Text("Activar") }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            WorldsAdminSubTab.ADDONS -> {
                Card(modifier = Modifier.fillMaxWidth()) {
                    Column(modifier = Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.SpaceBetween,
                            verticalAlignment = Alignment.CenterVertically
                        ) {
                            Row(verticalAlignment = Alignment.CenterVertically) {
                                Text("Add-ons / Packs (${packs.size})", fontWeight = FontWeight.Bold)
                                HelpTooltipIcon(
                                    title = "Recarga en caliente (/reload)",
                                    explanation = "Vuelve a leer resource/behavior packs, JSON blueprints, .bdpack y server.properties sin reiniciar la app."
                                )
                            }
                            OutlinedButton(onClick = {
                                scope.launch(Dispatchers.IO) {
                                    val res = RustCoreBridge.executeServerConsoleCommandSafe("/reload")
                                    withContext(Dispatchers.Main) { statusBanner = res }
                                    refreshAll()
                                }
                            }) { Text("Recargar (/reload)", fontSize = 11.sp) }
                        }
                        if (packs.isEmpty()) {
                            Text(
                                "Coloca archivos .mcpack o .mcaddon en worlds/<id>/packs/ para gestionarlos aquí.",
                                style = MaterialTheme.typography.bodySmall
                            )
                        } else {
                            packs.forEach { pack ->
                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.SpaceBetween
                                ) {
                                    Column(modifier = Modifier.weight(1f)) {
                                        Text(pack.name, fontWeight = FontWeight.Medium)
                                        Text(
                                            "${pack.kind} · ${pack.sizeBytes / 1024} KB · ${pack.uuid.take(8)}",
                                            style = MaterialTheme.typography.bodySmall
                                        )
                                    }
                                    Switch(
                                        checked = pack.enabled,
                                        onCheckedChange = { next ->
                                            scope.launch(Dispatchers.IO) {
                                                RustCoreBridge.toggleWorldPackSafe(laneDir, pack.uuid, next)
                                                refreshAll()
                                            }
                                        }
                                    )
                                }
                            }
                        }
                    }
                }
            }

            WorldsAdminSubTab.ADMIN -> {
                // ops.json levels 0..=4
                Card(modifier = Modifier.fillMaxWidth()) {
                    Column(modifier = Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text("Operadores (ops.json · Niveles 0..4)", fontWeight = FontWeight.Bold)
                        OutlinedTextField(
                            value = opPlayerInput,
                            onValueChange = { opPlayerInput = it },
                            label = { Text("Jugador") },
                            singleLine = true,
                            modifier = Modifier.fillMaxWidth()
                        )
                        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            (0..4).forEach { lvl ->
                                FilterChip(
                                    selected = opLevelInput == lvl,
                                    onClick = { opLevelInput = lvl },
                                    label = { Text("N$lvl") }
                                )
                            }
                        }
                        Text(opLevelLabel(opLevelInput), style = MaterialTheme.typography.bodySmall)
                        Button(onClick = {
                            val name = opPlayerInput.trim()
                            if (name.isNotEmpty()) {
                                scope.launch(Dispatchers.IO) {
                                    RustCoreBridge.setOpLevelSafe(laneDir, name, opLevelInput)
                                    withContext(Dispatchers.Main) {
                                        opPlayerInput = ""
                                        statusBanner = "OP '$name' fijado en ${opLevelLabel(opLevelInput)}"
                                    }
                                    refreshAll()
                                }
                            }
                        }) { Text("Guardar OP") }

                        ops.forEach { entry ->
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.SpaceBetween,
                                verticalAlignment = Alignment.CenterVertically
                            ) {
                                Text("${entry.name} — ${opLevelLabel(entry.level)}")
                                TextButton(onClick = {
                                    scope.launch(Dispatchers.IO) {
                                        RustCoreBridge.setOpLevelSafe(laneDir, entry.name, 0)
                                        refreshAll()
                                    }
                                }) { Text("Revocar") }
                            }
                        }
                    }
                }

                // Connected players + GameMode + Whitelist/Bans + Quick actions
                Card(modifier = Modifier.fillMaxWidth()) {
                    Column(modifier = Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text("Jugadores Conectados y Acciones Admin", fontWeight = FontWeight.Bold)
                        OutlinedTextField(
                            value = targetPlayerInput,
                            onValueChange = { targetPlayerInput = it },
                            label = { Text("Jugador objetivo (GameMode / Whitelist / Kick)") },
                            singleLine = true,
                            modifier = Modifier.fillMaxWidth()
                        )
                        if (onlinePlayers.isNotEmpty()) {
                            onlinePlayers.forEach { p ->
                                TextButton(onClick = { targetPlayerInput = p.name }) {
                                    Text("${p.name} (${p.x.toInt()}, ${p.y.toInt()}, ${p.z.toInt()})")
                                }
                            }
                        }
                        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            listOf("survival", "creative", "adventure", "spectator").forEach { gm ->
                                OutlinedButton(
                                    enabled = isAdminActionAllowed(activeAdminPreviewLevel, "/gamemode $gm"),
                                    onClick = {
                                        val target = targetPlayerInput.trim()
                                        val cmd = if (target.isEmpty()) "/gamemode $gm" else "/gamemode $gm $target"
                                        scope.launch(Dispatchers.IO) {
                                            val out = RustCoreBridge.executeServerConsoleCommandSafe(cmd)
                                            withContext(Dispatchers.Main) { statusBanner = out }
                                        }
                                    }
                                ) { Text(gm.replaceFirstChar { it.uppercase() }) }
                            }
                        }
                        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            Button(
                                enabled = isAdminActionAllowed(activeAdminPreviewLevel, "/allowlist add"),
                                onClick = {
                                    val target = targetPlayerInput.trim()
                                    if (target.isNotEmpty()) {
                                        scope.launch(Dispatchers.IO) {
                                            val out = RustCoreBridge.executeServerConsoleCommandSafe("/allowlist add $target")
                                            withContext(Dispatchers.Main) { statusBanner = out }
                                        }
                                    }
                                }
                            ) { Text("Whitelist+") }
                            Button(
                                enabled = isAdminActionAllowed(activeAdminPreviewLevel, "/kick"),
                                onClick = {
                                    val target = targetPlayerInput.trim()
                                    if (target.isNotEmpty()) {
                                        scope.launch(Dispatchers.IO) {
                                            val out = RustCoreBridge.executeServerConsoleCommandSafe("/kick $target")
                                            withContext(Dispatchers.Main) { statusBanner = out }
                                        }
                                    }
                                }
                            ) { Text("Kick") }
                            OutlinedButton(
                                enabled = isAdminActionAllowed(activeAdminPreviewLevel, "/weather clear"),
                                onClick = {
                                    scope.launch(Dispatchers.IO) {
                                        val out = RustCoreBridge.executeServerConsoleCommandSafe("/weather clear")
                                        withContext(Dispatchers.Main) { statusBanner = out }
                                    }
                                }
                            ) { Text("Despejar") }
                        }
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Text("Nivel activo panel: ", style = MaterialTheme.typography.bodySmall)
                            (0..4).forEach { lvl ->
                                FilterChip(
                                    selected = activeAdminPreviewLevel == lvl,
                                    onClick = { activeAdminPreviewLevel = lvl },
                                    label = { Text("$lvl") }
                                )
                            }
                        }
                    }
                }
            }
        }
    }

    // Terr PlanGate Confirmation Dialog
    val plan = pendingPlan
    val srcPath = pendingMcworldPath
    if (plan != null && srcPath != null) {
        AlertDialog(
            onDismissRequest = {
                pendingPlan = null
                pendingMcworldPath = null
            },
            title = { Text("Terr PlanGate · Confirmar Importación") },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    Text("Mundo: ${plan.worldName.ifEmpty { "(desconocido)" }}")
                    Text("ID destino: ${plan.targetWorldId}")
                    Text("Chunks/tablas detectadas: ${plan.chunksDetected} · Entradas: ${plan.entryCount}")
                    Text("Tamaño descomprimido: ${plan.sizeBytes / 1024} KB")
                    Text("Backup previo automático: ${if (plan.backupRequired) "SÍ (mundo existente)" else "No requerido"}")
                    if (plan.warnings.isNotEmpty()) {
                        Spacer(modifier = Modifier.height(4.dp))
                        Text("Avisos:", fontWeight = FontWeight.Bold)
                        plan.warnings.forEach { w -> Text("• $w", style = MaterialTheme.typography.bodySmall) }
                    }
                }
            },
            confirmButton = {
                Button(
                    enabled = plan.valid,
                    onClick = {
                        pendingPlan = null
                        pendingMcworldPath = null
                        runDestructive("Importar y sobrescribir el mundo ${plan.targetWorldId}") {
                            scope.launch(Dispatchers.IO) {
                                val res = RustCoreBridge.applyMcworldImportSafe(srcPath, laneDir, "", true)
                                withContext(Dispatchers.Main) {
                                    statusBanner = "Importación .mcworld completada: $res"
                                }
                                refreshAll()
                            }
                        }
                    }
                ) { Text("Confirmar e Importar") }
            },
            dismissButton = {
                TextButton(onClick = {
                    pendingPlan = null
                    pendingMcworldPath = null
                }) { Text("Cancelar") }
            }
        )
    }

    // Contextual '?' Help Dialog
    val hSec = helpSection
    if (hSec != null) {
        val effectiveTier = selectHardwareTier(
            selectedTier.id,
            hardwareReport?.ramTotalMb ?: config.rustMaxRamMb,
            Runtime.getRuntime().availableProcessors()
        )
        AlertDialog(
            onDismissRequest = { helpSection = null },
            title = { Text("Ayuda Contextual (${effectiveTier.label})") },
            text = { Text(hardwareRecommendationText(hSec, effectiveTier)) },
            confirmButton = {
                TextButton(onClick = { helpSection = null }) { Text("Entendido") }
            }
        )
    }
}
