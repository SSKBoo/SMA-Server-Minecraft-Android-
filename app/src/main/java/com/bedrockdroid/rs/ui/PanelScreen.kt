package com.bedrockdroid.rs.ui

import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.PowerManager
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.ContentCopy
import androidx.compose.material.icons.filled.ContentPaste
import androidx.compose.material.icons.filled.Hub
import androidx.compose.material.icons.filled.PhoneAndroid
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Public
import androidx.compose.material.icons.filled.QrCode2
import androidx.compose.material.icons.filled.Router
import androidx.compose.material.icons.filled.SportsEsports
import androidx.compose.material.icons.filled.Stop
import androidx.compose.material.icons.filled.VpnKey
import androidx.compose.material.icons.filled.Wifi
import androidx.compose.material.icons.filled.WifiOff
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.ClipEntry
import androidx.compose.ui.platform.LocalClipboard
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.fragment.app.FragmentActivity
import com.bedrockdroid.rs.model.ServerRuntimeState
import com.bedrockdroid.rs.model.AndroidLauncherConfig
import com.bedrockdroid.rs.model.EngineLane
import com.bedrockdroid.rs.model.LauncherPrefs
import com.bedrockdroid.rs.model.MeshInviteValidator
import com.bedrockdroid.rs.model.NetworkStateKind
import com.bedrockdroid.rs.model.resolveMeshPlayPort
import com.bedrockdroid.rs.nativebridge.RustCoreBridge
import com.bedrockdroid.rs.security.BiometricAuthManager
import com.bedrockdroid.rs.security.SecureKeyStore
import com.bedrockdroid.rs.ui.theme.MinecraftThemeKind
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject

private data class PanelMetricsUi(
    val tps: Double = 20.0,
    val mspt: Double = 0.0,
    val onlinePlayers: Int = 0,
    val entityCount: Int = 0,
    val dropCount: Int = 0,
    val worldTime: Int = 6000,
    val rssMb: Double = 0.0,
    val uptimeSecs: Long = 0L
)

private data class BackupItemUi(
    val filename: String,
    val sizeBytes: Long
)

private data class ScheduledTaskUi(
    val id: Long,
    val name: String,
    val intervalSecs: Long,
    val enabled: Boolean,
    val actionLabel: String
)

private fun parseMetrics(raw: String): PanelMetricsUi = runCatching {
    val o = JSONObject(raw)
    PanelMetricsUi(
        tps = o.optDouble("tps", 20.0),
        mspt = o.optDouble("mspt", 0.0),
        onlinePlayers = o.optInt("online_players", 0),
        entityCount = o.optInt("entity_count", 0),
        dropCount = o.optInt("drop_count", 0),
        worldTime = o.optInt("world_time", 6000),
        rssMb = o.optDouble("rss_mb", 0.0),
        uptimeSecs = o.optLong("uptime_secs", 0L)
    )
}.getOrDefault(PanelMetricsUi())

private fun parseBackups(raw: String): List<BackupItemUi> = runCatching {
    val arr = JSONArray(raw)
    List(arr.length()) { i ->
        val o = arr.getJSONObject(i)
        BackupItemUi(
            filename = o.optString("filename"),
            sizeBytes = o.optLong("size_bytes", 0L)
        )
    }
}.getOrDefault(emptyList())

private fun parseTasks(raw: String): List<ScheduledTaskUi> = runCatching {
    val arr = JSONArray(raw)
    List(arr.length()) { i ->
        val o = arr.getJSONObject(i)
        ScheduledTaskUi(
            id = o.optLong("id", 0L),
            name = o.optString("name", "Tarea"),
            intervalSecs = o.optLong("interval_secs", 60L),
            enabled = o.optBoolean("enabled", true),
            actionLabel = o.opt("action")?.toString() ?: ""
        )
    }
}.getOrDefault(emptyList())

@Composable
fun PanelScreen(
    selectedTheme: MinecraftThemeKind = MinecraftThemeKind.OVERWORLD,
    onSelectTheme: (MinecraftThemeKind) -> Unit = {},
    config: AndroidLauncherConfig = LauncherPrefs.defaultConfig(),
    isRunning: Boolean = false,
    onUpdateConfig: (AndroidLauncherConfig) -> Unit = {},
    onStartOrStop: () -> Unit = {},
    modifier: Modifier = Modifier
) {
    val context = LocalContext.current
    val activity = context as? FragmentActivity
    val clipboard = LocalClipboard.current
    val scope = rememberCoroutineScope()
    val laneDir = remember(config.activeLane) {
        com.bedrockdroid.rs.engine.EngineLaunchPlanner.laneDirectory(context.filesDir, config.activeLane).absolutePath
    }
    var metrics by remember { mutableStateOf(PanelMetricsUi()) }
    var backups by remember { mutableStateOf<List<BackupItemUi>>(emptyList()) }
    var tasks by remember { mutableStateOf<List<ScheduledTaskUi>>(emptyList()) }
    var cmdInput by remember { mutableStateOf("") }
    var cmdOutput by remember { mutableStateOf("") }
    var statusMsg by remember { mutableStateOf("") }
    var statusIsError by remember { mutableStateOf(false) }
    var meshStatusRaw by remember { mutableStateOf("{}") }
    var relayStatusRaw by remember { mutableStateOf("{}") }
    var meshInviteInput by remember { mutableStateOf("") }
    var revealedInvite by remember { mutableStateOf("") }
    var activeBdpackLabel by remember { mutableStateOf<String?>(null) }
    var activeWorldLabel by remember { mutableStateOf(config.serverName) }
    var showPlayersDialog by remember { mutableStateOf(false) }
    var onlinePlayersJson by remember { mutableStateOf("[]") }
    var showNewTaskDialog by remember { mutableStateOf(false) }
    val storedClientMeshPort by ServerRuntimeState.activeClientMeshPort.collectAsState()

    suspend fun refreshBdpackAndWorld() {
        val (bpRaw, worldsRaw) = withContext(Dispatchers.IO) {
            RustCoreBridge.listInstalledBdpacksJsonSafe(laneDir) to RustCoreBridge.listWorldsJsonSafe(laneDir)
        }
        val bpLabel = runCatching {
            val arr = JSONArray(bpRaw)
            (0 until arr.length())
                .map { arr.getJSONObject(it) }
                .firstOrNull { it.optBoolean("active", false) }
                ?.let {
                    val pid = it.optString("pack_id", "core")
                    val mb = it.optLong("size_bytes", 0L) / (1024.0 * 1024.0)
                    String.format("%s · %.2f MB", pid, mb)
                }
        }.getOrNull()
        val wLabel = runCatching {
            val arr = JSONArray(worldsRaw)
            (0 until arr.length())
                .map { arr.getJSONObject(it) }
                .firstOrNull { it.optBoolean("active", false) }
                ?.optString("name", "")
                ?.takeIf { it.isNotBlank() }
        }.getOrNull()
        activeBdpackLabel = bpLabel
        if (wLabel != null) activeWorldLabel = wLabel
    }

    val bdpackPanelPicker = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.OpenDocument()
    ) { uri: Uri? ->
        if (uri == null) return@rememberLauncherForActivityResult
        scope.launch(Dispatchers.IO) {
            val tmp = copyUriToTempFile(context, uri, "panel_import.bdpack")
            if (tmp == null) {
                withContext(Dispatchers.Main) {
                    statusIsError = true
                    statusMsg = "No se pudo leer el archivo .bdpack seleccionado."
                }
                return@launch
            }
            val resRaw = RustCoreBridge.importAndActivateBdpackSafe(tmp.absolutePath, laneDir, true)
            val ok = runCatching { JSONObject(resRaw).optBoolean("ok", false) }.getOrDefault(false)
            withContext(Dispatchers.Main) {
                statusIsError = !ok
                statusMsg = if (ok) {
                    "Paquete .bdpack importado y activado correctamente."
                } else {
                    "Error .bdpack: ${runCatching { JSONObject(resRaw).optString("error") }.getOrDefault(resRaw)}"
                }
            }
            refreshBdpackAndWorld()
        }
    }

    var pendingDestructive by remember { mutableStateOf<Pair<String, () -> Unit>?>(null) }

    fun withStepUpAuth(reason: String, action: () -> Unit) {
        if (!BiometricAuthManager.isAuthRequired(context)) {
            // Release sin bloqueo (o Debug con bypass): confirmacion explicita en pantalla.
            pendingDestructive = reason to action
            return
        }
        val act = activity
        if (act == null) {
            statusMsg = "Error: FragmentActivity requerida para autenticación."
            return
        }
        BiometricAuthManager.requireAuth(
            activity = act,
            title = "Confirmar acción crítica",
            subtitle = reason,
            onSuccess = action,
            onError = { err -> statusMsg = "Auth cancelada/fallida: $err" }
        )
    }

    suspend fun refreshLists() {
        val (bRaw, tRaw) = withContext(Dispatchers.IO) {
            RustCoreBridge.listWorldBackupsJsonSafe() to RustCoreBridge.listScheduledTasksJsonSafe()
        }
        backups = parseBackups(bRaw)
        tasks = parseTasks(tRaw)
    }

    LaunchedEffect(laneDir) {
        refreshLists()
        refreshBdpackAndWorld()
        while (true) {
            val (mRaw, meshRaw, relRaw) = withContext(Dispatchers.IO) {
                Triple(
                    RustCoreBridge.pollServerMetricsJsonSafe(),
                    RustCoreBridge.getMeshStatusJsonSafe(),
                    RustCoreBridge.getEmbeddedRelayStatusJsonSafe()
                )
            }
            metrics = parseMetrics(mRaw)
            meshStatusRaw = meshRaw
            relayStatusRaw = relRaw
            delay(1000L)
        }
    }

    Column(
        modifier = modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp)
    ) {
        Text("Panel del Servidor", fontSize = 20.sp, fontWeight = FontWeight.Bold)

        pendingDestructive?.let { (reason, action) ->
            AlertDialog(
                onDismissRequest = { pendingDestructive = null },
                title = { Text("Confirmar acción destructiva") },
                text = { Text(reason) },
                confirmButton = {
                    TextButton(onClick = {
                        pendingDestructive = null
                        action()
                    }) { Text("Confirmar") }
                },
                dismissButton = {
                    TextButton(onClick = { pendingDestructive = null }) { Text("Cancelar") }
                }
            )
        }

        // Control Principal + Chips de Estado Real
        val activeDisplayPort = if (config.activeLane == EngineLane.JAVA) config.javaPort else config.bedrockPort
        val isBatteryIgnored = remember(metrics.uptimeSecs) {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M) {
                val pm = context.getSystemService(Context.POWER_SERVICE) as? PowerManager
                pm?.isIgnoringBatteryOptimizations(context.packageName) == true
            } else {
                true
            }
        }
        Card(
            shape = RoundedCornerShape(14.dp),
            border = BorderStroke(1.dp, if (isRunning) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.outline)
        ) {
            Column(modifier = Modifier.fillMaxWidth().padding(14.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Column(modifier = Modifier.weight(1f)) {
                        Text(
                            text = if (isRunning) "Servidor ACTIVO" else "Servidor DETENIDO",
                            fontWeight = FontWeight.Bold,
                            fontSize = 16.sp,
                            color = if (isRunning) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface
                        )
                        Text(
                            text = "Carril: ${config.activeLane.label} · Puerto: $activeDisplayPort · Mundo: $activeWorldLabel",
                            fontSize = 11.sp,
                            fontFamily = FontFamily.Monospace,
                            color = MaterialTheme.colorScheme.onSurfaceVariant
                        )
                    }
                    Button(
                        onClick = onStartOrStop,
                        colors = ButtonDefaults.buttonColors(
                            containerColor = if (isRunning) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.primary
                        )
                    ) {
                        Icon(
                            imageVector = if (isRunning) Icons.Default.Stop else Icons.Default.PlayArrow,
                            contentDescription = if (isRunning) "Detener Servidor" else "Iniciar Servidor",
                            modifier = Modifier.size(18.dp)
                        )
                        Spacer(Modifier.width(6.dp))
                        Text(if (isRunning) "Detener" else "Iniciar")
                    }
                }
                Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    StatusBadge(
                        text = if (isRunning) "ON" else "OFF",
                        containerColor = if (isRunning) Color(0xFF064E3B) else Color(0xFF334155),
                        contentColor = if (isRunning) Color(0xFF6EE7B7) else Color(0xFFCBD5E1)
                    )
                    StatusBadge(
                        text = if (config.activeLane == EngineLane.HYBRID) "UDP ${config.bedrockPort} + TCP ${config.javaPort}" else "${config.activeLane.label} :$activeDisplayPort",
                        containerColor = MaterialTheme.colorScheme.surface,
                        contentColor = MaterialTheme.colorScheme.primary
                    )
                    StatusBadge(
                        text = if (isBatteryIgnored) "24/7 OK" else "Batería!",
                        containerColor = if (isBatteryIgnored) Color(0xFF064E3B) else Color(0xFF451A03),
                        contentColor = if (isBatteryIgnored) Color(0xFF6EE7B7) else Color(0xFFFCD34D)
                    )
                }
            }
        }

        // Banner Estado de Paquete .bdpack
        Card(
            shape = RoundedCornerShape(12.dp),
            colors = CardDefaults.cardColors(
                containerColor = if (activeBdpackLabel != null) Color(0xFF064E3B) else Color(0xFF451A03)
            )
        ) {
            Row(
                modifier = Modifier.fillMaxWidth().padding(12.dp),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically
            ) {
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = if (activeBdpackLabel != null) "Paquete Core 26.60 Activo" else "Modo Ligero: Importar .bdpack",
                        fontWeight = FontWeight.Bold,
                        fontSize = 13.sp,
                        color = if (activeBdpackLabel != null) Color(0xFF6EE7B7) else Color(0xFFFCD34D)
                    )
                    Text(
                        text = activeBdpackLabel ?: "Usando registros mínimos/embebidos. Importa un .bdpack v1 por SAF.",
                        fontSize = 11.sp,
                        color = Color.White.copy(alpha = 0.85f)
                    )
                }
                OutlinedButton(onClick = { bdpackPanelPicker.launch(arrayOf("*/*")) }) {
                    Text(if (activeBdpackLabel != null) "Cambiar" else "Importar", fontSize = 11.sp, color = Color.White)
                }
            }
        }

        // Selector de Carril / Modo del Servidor
        Card(shape = RoundedCornerShape(12.dp), border = BorderStroke(1.dp, MaterialTheme.colorScheme.outline)) {
            Column(modifier = Modifier.fillMaxWidth().padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text("Modo del Servidor (${config.activeLane.label})", fontSize = 13.sp, fontWeight = FontWeight.SemiBold)
                Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    EngineLane.entries.forEach { lane ->
                        val active = config.activeLane == lane
                        val label = when (lane) {
                            EngineLane.BEDROCK -> "Bedrock"
                            EngineLane.JAVA -> "Java"
                            EngineLane.HYBRID -> "Híbrido"
                        }
                        val onClickLane = {
                            if (isRunning && !active) {
                                statusIsError = true
                                statusMsg = "Detén el servidor primero para cambiar de modo."
                            } else {
                                statusIsError = false
                                onUpdateConfig(config.copy(activeLane = lane))
                                statusMsg = "Modo cambiado a $label"
                            }
                        }
                        if (active) {
                            Button(onClick = onClickLane, modifier = Modifier.weight(1f)) {
                                Text(label, fontSize = 12.sp, maxLines = 1)
                            }
                        } else {
                            OutlinedButton(onClick = onClickLane, modifier = Modifier.weight(1f)) {
                                Text(label, fontSize = 12.sp, maxLines = 1)
                            }
                        }
                    }
                }
            }
        }

        // Selector compacto de 5 temas Minecraft
        Card(shape = RoundedCornerShape(12.dp), border = BorderStroke(1.dp, MaterialTheme.colorScheme.outline)) {
            Row(
                modifier = Modifier.fillMaxWidth().padding(12.dp),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically
            ) {
                Text("Tema: ${selectedTheme.label}", fontSize = 13.sp, fontWeight = FontWeight.Medium)
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    MinecraftThemeKind.entries.forEach { kind ->
                        val isSel = kind == selectedTheme
                        Box(
                            modifier = Modifier
                                .size(24.dp)
                                .clip(CircleShape)
                                .background(kind.accent)
                                .border(
                                    width = if (isSel) 2.dp else 1.dp,
                                    color = if (isSel) Color.White else MaterialTheme.colorScheme.outline,
                                    shape = CircleShape
                                )
                                .clickable { onSelectTheme(kind) }
                        )
                    }
                }
            }
        }

        Card(shape = RoundedCornerShape(12.dp), border = BorderStroke(1.dp, MaterialTheme.colorScheme.outline)) {
            Row(
                modifier = Modifier.fillMaxWidth().padding(12.dp),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically
            ) {
                Text(
                    if (isBatteryIgnored) "Batería 24/7: Exención activa" else "Batería: Optimizada (riesgo de cierre)",
                    fontSize = 12.sp,
                    color = if (isBatteryIgnored) MaterialTheme.colorScheme.primary else Color(0xFFF59E0B),
                    modifier = Modifier.weight(1f)
                )
                if (!isBatteryIgnored) {
                    OutlinedButton(onClick = { solicitarExencionBateria(context) }) {
                        Text("Eximir", fontSize = 12.sp)
                    }
                }
            }
        }

        // Tarjetas de métricas en tiempo real
        Card(shape = RoundedCornerShape(12.dp)) {
            Column(modifier = Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Text("Métricas en vivo", fontWeight = FontWeight.SemiBold)
                Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                    Text(String.format("TPS: %.1f", metrics.tps), fontFamily = FontFamily.Monospace)
                    Text(String.format("MSPT: %.2f ms", metrics.mspt), fontFamily = FontFamily.Monospace)
                    Text(String.format("RAM: %.1f MB", metrics.rssMb), fontFamily = FontFamily.Monospace)
                }
                Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                    Text(
                        text = "Jugadores: ${metrics.onlinePlayers}",
                        fontFamily = FontFamily.Monospace,
                        color = MaterialTheme.colorScheme.primary,
                        modifier = Modifier.clickable {
                            scope.launch {
                                onlinePlayersJson = withContext(Dispatchers.IO) {
                                    RustCoreBridge.listOnlinePlayersJsonSafe()
                                }
                                showPlayersDialog = true
                            }
                        }
                    )
                    Text("Mobs: ${metrics.entityCount}", fontFamily = FontFamily.Monospace)
                    Text("Drops: ${metrics.dropCount}", fontFamily = FontFamily.Monospace)
                }
                Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                    Text("Hora mundo: ${metrics.worldTime}", fontFamily = FontFamily.Monospace)
                    Text("Uptime: ${metrics.uptimeSecs}s", fontFamily = FontFamily.Monospace)
                }
            }
        }

        // Consola rápida
        Card(shape = RoundedCornerShape(12.dp)) {
            Column(modifier = Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text("Comandos rápidos", fontWeight = FontWeight.SemiBold)
                val quickRow1 = listOf("/save" to "Guardar", "/time set day" to "Día", "/time set night" to "Noche")
                val quickRow2 = listOf("/weather clear" to "Despejar", "/reload" to "Recargar Packs", "/list" to "Lista")
                listOf(quickRow1, quickRow2).forEach { rowItems ->
                    Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        rowItems.forEach { (cmd, lbl) ->
                            OutlinedButton(
                                onClick = {
                                    scope.launch {
                                        cmdOutput = withContext(Dispatchers.IO) {
                                            RustCoreBridge.executeServerConsoleCommandSafe(cmd)
                                        }
                                        if (cmd == "/reload") refreshBdpackAndWorld()
                                    }
                                },
                                modifier = Modifier.weight(1f),
                                contentPadding = PaddingValues(horizontal = 6.dp, vertical = 6.dp)
                            ) { Text(lbl, fontSize = 11.sp, maxLines = 1) }
                        }
                    }
                }
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    OutlinedTextField(
                        value = cmdInput,
                        onValueChange = { cmdInput = it },
                        placeholder = { Text("/say Hola jugadores") },
                        singleLine = true,
                        modifier = Modifier.weight(1f)
                    )
                    Button(onClick = {
                        val c = cmdInput.trim()
                        if (c.isNotEmpty()) {
                            scope.launch {
                                cmdOutput = withContext(Dispatchers.IO) {
                                    RustCoreBridge.executeServerConsoleCommandSafe(c)
                                }
                            }
                        }
                    }) { Text("Enviar") }
                }
                if (cmdOutput.isNotEmpty()) {
                    Text(cmdOutput, fontFamily = FontFamily.Monospace, fontSize = 12.sp, color = MaterialTheme.colorScheme.onSurface)
                }
            }
        }

        // Backups (.tar.gz)
        Card(shape = RoundedCornerShape(12.dp)) {
            Column(modifier = Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
                    Text("Backups (.tar.gz)", fontWeight = FontWeight.SemiBold)
                    Button(onClick = {
                        scope.launch {
                            statusMsg = withContext(Dispatchers.IO) {
                                RustCoreBridge.createWorldBackupSafe("manual")
                            }
                            refreshLists()
                        }
                    }) { Text("Crear Backup") }
                }
                if (backups.isEmpty()) {
                    Text("Sin respaldos aún.", fontSize = 13.sp, color = Color.Gray)
                } else {
                    backups.take(5).forEach { bak ->
                        Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
                            Text("${bak.filename} (${bak.sizeBytes / 1024} KB)", fontSize = 12.sp, modifier = Modifier.weight(1f))
                            TextButton(onClick = {
                                withStepUpAuth("Restaurar backup ${bak.filename}") {
                                    scope.launch {
                                        statusMsg = withContext(Dispatchers.IO) {
                                            RustCoreBridge.restoreWorldBackupSafe(bak.filename)
                                        }
                                    }
                                }
                            }) { Text("Restaurar") }
                        }
                    }
                }
            }
        }

        // Programador de Tareas
        Card(shape = RoundedCornerShape(12.dp)) {
            Column(modifier = Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
                    Text("Tareas programadas", fontWeight = FontWeight.SemiBold)
                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        OutlinedButton(onClick = { showNewTaskDialog = true }) {
                            Icon(Icons.Default.Add, contentDescription = "Nueva tarea", modifier = Modifier.size(14.dp))
                            Spacer(Modifier.width(2.dp))
                            Text("Nueva", fontSize = 11.sp)
                        }
                        OutlinedButton(onClick = {
                            scope.launch {
                                withContext(Dispatchers.IO) {
                                    RustCoreBridge.addScheduledTaskSafe("AutoBackup 5m", 300, "backup", "")
                                }
                                refreshLists()
                            }
                        }) { Text("+Backup 5m", fontSize = 11.sp) }
                        OutlinedButton(onClick = {
                            scope.launch {
                                withContext(Dispatchers.IO) {
                                    RustCoreBridge.addScheduledTaskSafe("AutoSave 1m", 60, "save", "")
                                }
                                refreshLists()
                            }
                        }) { Text("+Save 1m", fontSize = 11.sp) }
                    }
                }
                if (tasks.isEmpty()) {
                    Text("Sin tareas programadas.", fontSize = 13.sp, color = Color.Gray)
                } else {
                    tasks.forEach { t ->
                        Row(modifier = Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.SpaceBetween) {
                            Column(modifier = Modifier.weight(1f)) {
                                Text("${t.name} (c/${t.intervalSecs}s)", fontSize = 13.sp, fontWeight = FontWeight.Medium)
                                Text(t.actionLabel, fontSize = 11.sp, color = Color.Gray)
                            }
                            Switch(checked = t.enabled, onCheckedChange = { en ->
                                scope.launch {
                                    withContext(Dispatchers.IO) { RustCoreBridge.toggleScheduledTaskSafe(t.id, en) }
                                    refreshLists()
                                }
                            })
                            TextButton(onClick = {
                                scope.launch {
                                    withContext(Dispatchers.IO) { RustCoreBridge.deleteScheduledTaskSafe(t.id) }
                                    refreshLists()
                                }
                            }) { Text("Borrar", color = MaterialTheme.colorScheme.error) }
                        }
                    }
                }
            }
        }

        // Túnel Mesh (Noise IKpsk2)
        val meshObj = runCatching { JSONObject(meshStatusRaw) }.getOrNull()
        val meshRole = meshObj?.optString("role", "off") ?: "off"
        val meshStatusClientPort = meshObj?.optInt("local_bedrock_port", 0)?.takeIf { it in 1024..65535 }
        val meshRoute = meshObj?.optString("route", "direct_p2p") ?: "direct_p2p"
        val meshRtt = meshObj?.optInt("rtt_ms", 0) ?: 0
        val relayObj = runCatching { JSONObject(relayStatusRaw) }.getOrNull()
        val relayRunning = relayObj?.optBoolean("running", false) ?: false
        val relayPort = relayObj?.optInt("port", 19151) ?: 19151
        val relayPublicAddr = relayObj?.optString("public_addr", "") ?: ""
        val relayUpnp = relayObj?.optBoolean("upnp_mapped", false) ?: false
        val relayPeers = relayObj?.optInt("registered_peers", 0) ?: 0
        val relayPkts = relayObj?.optLong("relayed_packets", 0L) ?: 0L

        val meshPeers = meshObj?.optInt("connected_peers", 0) ?: 0
        val meshPub = meshObj?.optString("public_key_b64", "") ?: ""
        val meshPublicWan = meshObj?.optString("public_addr", "") ?: ""
        val meshUpnpMapped = meshObj?.optBoolean("upnp_mapped", false) ?: false
        val vpnIpDetected = remember(meshRole) {
            com.bedrockdroid.rs.engine.EngineLaunchPlanner.findMeshVpnIpv4()
        }
        var meshRelayInput by remember { mutableStateOf("") }

        Card(shape = RoundedCornerShape(12.dp)) {
            Column(modifier = Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp)
                ) {
                    Icon(Icons.Default.Hub, contentDescription = null, modifier = Modifier.size(18.dp))
                    Text("Túnel Mesh", fontWeight = FontWeight.SemiBold)
                }
                Text(
                    "Rol: $meshRole | Ruta: $meshRoute | RTT: ${meshRtt}ms | Peers: $meshPeers | UPnP: ${if (meshUpnpMapped) "OK" else "—"}",
                    fontFamily = FontFamily.Monospace,
                    fontSize = 12.sp
                )
                if (meshPublicWan.isNotEmpty()) {
                    Text(
                        "WAN STUN: $meshPublicWan",
                        fontFamily = FontFamily.Monospace,
                        fontSize = 11.sp,
                        color = MaterialTheme.colorScheme.primary
                    )
                }
                if (!vpnIpDetected.isNullOrBlank()) {
                    Text(
                        "Red VPN Mesh: $vpnIpDetected",
                        fontFamily = FontFamily.Monospace,
                        fontSize = 11.sp,
                        color = MaterialTheme.colorScheme.primary
                    )
                }
                if (meshPub.isNotEmpty()) {
                    Text("PubKey: ${meshPub.take(20)}...", fontFamily = FontFamily.Monospace, fontSize = 11.sp, color = Color.Gray)
                }
                var meshError by remember { mutableStateOf("") }
                var meshNotice by remember { mutableStateOf("") }
                fun applyMeshResult(raw: String) {
                    meshStatusRaw = raw
                    val parsed = runCatching { JSONObject(raw) }.getOrNull()
                    val err = parsed?.optString("error", "").orEmpty()
                    if (err.isNotBlank()) {
                        meshError = "Mesh error: $err"
                        statusIsError = true
                        statusMsg = meshError
                    } else {
                        meshError = ""
                        statusIsError = false
                        val nextRole = parsed?.optString("role", "off").orEmpty()
                        if (nextRole == "client") {
                            val port = parsed?.optInt("local_bedrock_port", 0)?.takeIf { it in 1024..65535 }
                            if (port != null) {
                                ServerRuntimeState.setActiveClientMeshPort(port)
                            }
                        } else if (nextRole.isNotBlank()) {
                            ServerRuntimeState.setActiveClientMeshPort(null)
                        }
                    }
                }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    val onOffClick: () -> Unit = {
                        meshError = ""
                        meshNotice = ""
                        ServerRuntimeState.setActiveClientMeshPort(null)
                        scope.launch {
                            val res = withContext(Dispatchers.IO) {
                                RustCoreBridge.setMeshRoleJsonSafe("{\"role\":\"off\"}")
                            }
                            applyMeshResult(res)
                        }
                    }
                    if (meshRole == "off") {
                        Button(onClick = onOffClick, modifier = Modifier.weight(1f)) {
                            Icon(Icons.Default.WifiOff, contentDescription = "Local", modifier = Modifier.size(18.dp))
                        }
                    } else {
                        OutlinedButton(onClick = onOffClick, modifier = Modifier.weight(1f)) {
                            Icon(Icons.Default.WifiOff, contentDescription = "Local", modifier = Modifier.size(18.dp))
                        }
                    }

                    val onHostClick: () -> Unit = {
                        meshError = ""
                        meshNotice = ""
                        ServerRuntimeState.setActiveClientMeshPort(null)
                        scope.launch {
                            val hostCfg = JSONObject().apply {
                                put("role", "host")
                                put("mesh_port", 19150)
                                put("local_bedrock_port", config.bedrockPort)
                                put("local_java_port", config.javaPort)
                                if (meshRelayInput.isNotBlank()) {
                                    put("relay_url", meshRelayInput.trim())
                                }
                            }.toString()
                            val res = withContext(Dispatchers.IO) {
                                RustCoreBridge.setMeshRoleJsonSafe(hostCfg)
                            }
                            applyMeshResult(res)
                        }
                    }
                    if (meshRole == "host") {
                        Button(onClick = onHostClick, modifier = Modifier.weight(1f)) {
                            Icon(Icons.Default.Router, contentDescription = "Host Mesh", modifier = Modifier.size(18.dp))
                        }
                    } else {
                        OutlinedButton(onClick = onHostClick, modifier = Modifier.weight(1f)) {
                            Icon(Icons.Default.Router, contentDescription = "Host Mesh", modifier = Modifier.size(18.dp))
                        }
                    }

                    val onClientClick: () -> Unit = {
                        val parsedRes = MeshInviteValidator.validateBase64(meshInviteInput)
                        parsedRes.onFailure { err ->
                            meshError = err.message ?: "MeshInvite Base64 inválido."
                            statusIsError = true
                            statusMsg = meshError
                        }.onSuccess { parsed ->
                            meshError = ""
                            val normalizedInv = parsed.normalizedInviteB64.ifBlank {
                                MeshInviteValidator.normalizeBase64(meshInviteInput)
                            }
                            meshInviteInput = normalizedInv
                            val clientBedrockPort = if (!isRunning) {
                                config.bedrockPort
                            } else if (config.bedrockPort + 2 <= 65535) {
                                config.bedrockPort + 2
                            } else {
                                config.bedrockPort - 2
                            }
                            ServerRuntimeState.setActiveClientMeshPort(clientBedrockPort)
                            meshNotice = if (isRunning) {
                                "Servidor local activo en ${config.bedrockPort} -> Cliente Mesh escuchando en 127.0.0.1:$clientBedrockPort"
                            } else {
                                "Cliente Mesh escuchando en 127.0.0.1:$clientBedrockPort"
                            }
                            scope.launch {
                                val cfg = JSONObject().apply {
                                    put("role", "client")
                                    put("local_bedrock_port", clientBedrockPort)
                                    put("local_java_port", config.javaPort)
                                    put("invite_b64", normalizedInv)
                                }.toString()
                                val res = withContext(Dispatchers.IO) {
                                    RustCoreBridge.setMeshRoleJsonSafe(cfg)
                                }
                                applyMeshResult(res)
                            }
                        }
                    }
                    if (meshRole == "client") {
                        Button(onClick = onClientClick, modifier = Modifier.weight(1f)) {
                            Icon(Icons.Default.PhoneAndroid, contentDescription = "Cliente Mesh", modifier = Modifier.size(18.dp))
                        }
                    } else {
                        OutlinedButton(onClick = onClientClick, modifier = Modifier.weight(1f)) {
                            Icon(Icons.Default.PhoneAndroid, contentDescription = "Cliente Mesh", modifier = Modifier.size(18.dp))
                        }
                    }
                }
                if (meshError.isNotEmpty()) {
                    Text(
                        text = meshError,
                        color = MaterialTheme.colorScheme.error,
                        fontSize = 12.sp,
                        fontWeight = FontWeight.Medium
                    )
                }
                val effectiveClientPort = resolveMeshPlayPort(
                    meshRole = meshRole,
                    meshStatusPort = meshStatusClientPort,
                    storedClientMeshPort = storedClientMeshPort,
                    bedrockPort = config.bedrockPort,
                    serverRunning = isRunning
                )
                val visibleMeshNotice = meshNotice.ifEmpty {
                    if (meshRole == "client") {
                        if (isRunning) {
                            "Servidor local activo en ${config.bedrockPort} -> Cliente Mesh escuchando en 127.0.0.1:$effectiveClientPort"
                        } else {
                            "Cliente Mesh escuchando en 127.0.0.1:$effectiveClientPort"
                        }
                    } else {
                        ""
                    }
                }
                if (visibleMeshNotice.isNotEmpty()) {
                    Text(
                        text = visibleMeshNotice,
                        color = MaterialTheme.colorScheme.primary,
                        fontSize = 11.sp,
                        fontWeight = FontWeight.Medium
                    )
                }
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    OutlinedTextField(
                        value = meshInviteInput,
                        onValueChange = {
                            meshInviteInput = it
                            if (meshError.isNotEmpty()) meshError = ""
                        },
                        placeholder = { Text("Pega aquí MeshInvite Base64 para modo Cliente") },
                        singleLine = true,
                        modifier = Modifier.weight(1f)
                    )
                    OutlinedButton(onClick = {
                        scope.launch {
                            val entry = clipboard.getClipEntry()
                            val raw = entry?.clipData?.getItemAt(0)?.text?.toString().orEmpty()
                            if (raw.isNotBlank()) {
                                meshInviteInput = MeshInviteValidator.normalizeBase64(raw)
                                meshError = ""
                            } else {
                                meshError = "Portapapeles vacío."
                            }
                        }
                    }) {
                        Icon(Icons.Default.ContentPaste, contentDescription = "Pegar", modifier = Modifier.size(18.dp))
                    }
                }
                OutlinedTextField(
                    value = meshRelayInput,
                    onValueChange = { meshRelayInput = it },
                    placeholder = { Text("Relay NM2 (host:puerto)") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth()
                )
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(6.dp)
                ) {
                    var showQrDialog by remember { mutableStateOf(false) }
                    var qrUseWan by remember { mutableStateOf(true) }
                    suspend fun generateInviteForNetwork(useWan: Boolean): String {
                        val net = ServerRuntimeState.networkReport.value
                        val vpnCandidate = com.bedrockdroid.rs.engine.EngineLaunchPlanner.findMeshVpnIpv4()
                        val lanCandidate = net?.lanIp?.takeIf { it.isNotBlank() && it != "0.0.0.0" }
                        val wanEndpoint = vpnCandidate?.let { "$it:19150" }
                            ?: meshPublicWan.takeIf { it.isNotBlank() }
                            ?: net?.publicIp?.takeIf { it.isNotBlank() }?.let { "$it:19150" }
                            ?: net?.igdWanIp?.takeIf { it.isNotBlank() }?.let { "$it:19150" }
                        val directEndpoint = if (useWan) {
                            wanEndpoint ?: lanCandidate?.let { "$it:19150" } ?: "127.0.0.1:19150"
                        } else {
                            lanCandidate?.let { "$it:19150" } ?: wanEndpoint ?: "127.0.0.1:19150"
                        }
                        val effectiveRelay = meshRelayInput.trim().ifBlank {
                            if (useWan && relayPublicAddr.isNotBlank()) relayPublicAddr else ""
                        }
                        return withContext(Dispatchers.IO) {
                            RustCoreBridge.createMeshInviteSafe(directEndpoint, effectiveRelay)
                        }
                    }
                    // QR LAN
                    OutlinedButton(
                        onClick = {
                            scope.launch {
                                if (meshRole != "host") {
                                    val hostCfg = JSONObject().apply {
                                        put("role", "host")
                                        put("mesh_port", 19150)
                                        put("local_bedrock_port", config.bedrockPort)
                                        put("local_java_port", config.javaPort)
                                        if (meshRelayInput.isNotBlank()) put("relay_url", meshRelayInput.trim())
                                    }.toString()
                                    val res = withContext(Dispatchers.IO) {
                                        RustCoreBridge.setMeshRoleJsonSafe(hostCfg)
                                    }
                                    applyMeshResult(res)
                                }
                                qrUseWan = false
                                revealedInvite = generateInviteForNetwork(false)
                                showQrDialog = true
                            }
                        },
                        modifier = Modifier.weight(1f),
                        contentPadding = PaddingValues(horizontal = 6.dp, vertical = 8.dp)
                    ) {
                        Icon(Icons.Default.Wifi, contentDescription = "QR LAN", modifier = Modifier.size(16.dp))
                        Spacer(Modifier.width(3.dp))
                        Icon(Icons.Default.QrCode2, contentDescription = "QR LAN", modifier = Modifier.size(16.dp))
                    }
                    // QR Externo (Fuera de red: WAN STUN + Relay NM2)
                    Button(
                        onClick = {
                            scope.launch {
                                if (meshRole != "host") {
                                    val hostCfg = JSONObject().apply {
                                        put("role", "host")
                                        put("mesh_port", 19150)
                                        put("local_bedrock_port", config.bedrockPort)
                                        put("local_java_port", config.javaPort)
                                        if (meshRelayInput.isNotBlank()) put("relay_url", meshRelayInput.trim())
                                    }.toString()
                                    val res = withContext(Dispatchers.IO) {
                                        RustCoreBridge.setMeshRoleJsonSafe(hostCfg)
                                    }
                                    applyMeshResult(res)
                                }
                                qrUseWan = true
                                revealedInvite = generateInviteForNetwork(true)
                                showQrDialog = true
                            }
                        },
                        modifier = Modifier.weight(1f),
                        contentPadding = PaddingValues(horizontal = 6.dp, vertical = 8.dp)
                    ) {
                        Icon(Icons.Default.Public, contentDescription = "QR Fuera de red", modifier = Modifier.size(16.dp))
                        Spacer(Modifier.width(3.dp))
                        Icon(Icons.Default.QrCode2, contentDescription = "QR Fuera de red", modifier = Modifier.size(16.dp))
                    }
                    if (showQrDialog && revealedInvite.isNotEmpty()) {
                        val qrPayload = "bedrockdroid://mesh?invite=${Uri.encode(revealedInvite)}"
                        AlertDialog(
                            onDismissRequest = { showQrDialog = false },
                            title = {
                                Text(
                                    if (qrUseWan) "QR Fuera de Red (WAN/Relay)" else "QR Red Local (LAN)",
                                    fontWeight = FontWeight.Bold,
                                    fontSize = 16.sp
                                )
                            },
                            text = {
                                Column(
                                    horizontalAlignment = Alignment.CenterHorizontally,
                                    verticalArrangement = Arrangement.spacedBy(10.dp)
                                ) {
                                    Row(
                                        modifier = Modifier.fillMaxWidth(),
                                        horizontalArrangement = Arrangement.spacedBy(8.dp)
                                    ) {
                                        val selectNetwork = { wan: Boolean ->
                                            qrUseWan = wan
                                            scope.launch {
                                                revealedInvite = generateInviteForNetwork(wan)
                                            }
                                        }
                                        if (!qrUseWan) {
                                            Button(onClick = { selectNetwork(false) }, modifier = Modifier.weight(1f)) {
                                                Icon(Icons.Default.Wifi, contentDescription = "LAN", modifier = Modifier.size(16.dp))
                                                Spacer(Modifier.width(4.dp))
                                                Text("LAN", fontSize = 11.sp)
                                            }
                                            OutlinedButton(onClick = { selectNetwork(true) }, modifier = Modifier.weight(1f)) {
                                                Icon(Icons.Default.Public, contentDescription = "Externo", modifier = Modifier.size(16.dp))
                                                Spacer(Modifier.width(4.dp))
                                                Text("Externo", fontSize = 11.sp)
                                            }
                                        } else {
                                            OutlinedButton(onClick = { selectNetwork(false) }, modifier = Modifier.weight(1f)) {
                                                Icon(Icons.Default.Wifi, contentDescription = "LAN", modifier = Modifier.size(16.dp))
                                                Spacer(Modifier.width(4.dp))
                                                Text("LAN", fontSize = 11.sp)
                                            }
                                            Button(onClick = { selectNetwork(true) }, modifier = Modifier.weight(1f)) {
                                                Icon(Icons.Default.Public, contentDescription = "Externo", modifier = Modifier.size(16.dp))
                                                Spacer(Modifier.width(4.dp))
                                                Text("Externo", fontSize = 11.sp)
                                            }
                                        }
                                    }
                                    MeshInviteQrCanvas(
                                        payload = qrPayload,
                                        modifier = Modifier
                                            .size(268.dp)
                                            .background(Color.White, RoundedCornerShape(10.dp))
                                            .padding(16.dp)
                                    )
                                    Text(
                                        text = if (qrUseWan) {
                                            if (meshUpnpMapped || meshRelayInput.isNotBlank()) {
                                                "Listo para conectar desde fuera de la red (UPnP / Relay NM2)."
                                            } else {
                                                "Aviso NAT/CGNAT: tu router no reportó UPnP. Para conectar desde 4G/5G u otra red sin abrir puertos, configura un Relay NM2 en un servidor/VPS público (host:19151) o abre UDP 19150 en el router."
                                            }
                                        } else {
                                            "Incluye IP Wi-Fi local para conectar en la misma red."
                                        },
                                        fontSize = 11.sp,
                                        color = if (qrUseWan && !meshUpnpMapped && meshRelayInput.isBlank()) {
                                            MaterialTheme.colorScheme.error
                                        } else {
                                            MaterialTheme.colorScheme.onSurfaceVariant
                                        }
                                    )
                                }
                            },
                            confirmButton = {
                                Button(onClick = {
                                    scope.launch {
                                        clipboard.setClipEntry(
                                            ClipEntry(ClipData.newPlainText("MeshInvite", revealedInvite))
                                        )
                                    }
                                    statusIsError = false
                                    statusMsg = "MeshInvite copiado."
                                    showQrDialog = false
                                }) {
                                    Icon(Icons.Default.ContentCopy, contentDescription = "Copiar", modifier = Modifier.size(16.dp))
                                }
                            },
                            dismissButton = {
                                TextButton(onClick = { showQrDialog = false }) { Text("Cerrar") }
                            }
                        )
                    }
                    OutlinedButton(
                        onClick = {
                            scope.launch {
                                val inv = generateInviteForNetwork(true)
                                revealedInvite = inv
                                clipboard.setClipEntry(
                                    ClipEntry(ClipData.newPlainText("MeshInvite", inv))
                                )
                                statusIsError = false
                                statusMsg = "Invitación externa copiada."
                            }
                        },
                        modifier = Modifier.weight(0.8f),
                        contentPadding = PaddingValues(horizontal = 6.dp, vertical = 8.dp)
                    ) {
                        Icon(Icons.Default.ContentCopy, contentDescription = "Copiar Invite", modifier = Modifier.size(18.dp))
                    }
                    Button(
                        onClick = {
                            val liveCfg = com.bedrockdroid.rs.model.LauncherPrefs.load(context)
                            val playPort = resolveMeshPlayPort(
                                meshRole = meshRole,
                                meshStatusPort = meshStatusClientPort,
                                storedClientMeshPort = storedClientMeshPort,
                                bedrockPort = liveCfg.bedrockPort,
                                serverRunning = isRunning
                            )
                            val encodedArg = Uri.encode("BedrockDroid Mesh|127.0.0.1:$playPort")
                            val uri = Uri.parse("minecraft://?addExternalServer=$encodedArg")
                            runCatching {
                                context.startActivity(Intent(Intent.ACTION_VIEW, uri))
                            }.onFailure {
                                statusMsg = "Minecraft Bedrock no instalado."
                            }
                        },
                        modifier = Modifier.weight(0.8f),
                        contentPadding = PaddingValues(horizontal = 6.dp, vertical = 8.dp)
                    ) {
                        Icon(Icons.Default.SportsEsports, contentDescription = "Jugar", modifier = Modifier.size(18.dp))
                    }
                    OutlinedButton(
                        onClick = {
                            withStepUpAuth("Rotar llave privada X25519") {
                                scope.launch {
                                    withContext(Dispatchers.IO) {
                                        val newSec = SecureKeyStore.rotateAndSave(context)
                                        RustCoreBridge.setMeshSecretKeySafe(newSec)
                                    }
                                    meshStatusRaw = withContext(Dispatchers.IO) { RustCoreBridge.getMeshStatusJsonSafe() }
                                    statusMsg = "Llave X25519 rotada."
                                }
                            }
                        },
                        modifier = Modifier.weight(0.8f),
                        contentPadding = PaddingValues(horizontal = 6.dp, vertical = 8.dp)
                    ) {
                        Icon(Icons.Default.VpnKey, contentDescription = "Rotar X25519", modifier = Modifier.size(18.dp))
                    }
                }
                if (revealedInvite.isNotEmpty()) {
                    Text(revealedInvite, fontFamily = FontFamily.Monospace, fontSize = 10.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
        }

        if (showPlayersDialog) {
            OnlinePlayersDialog(
                playersJson = onlinePlayersJson,
                onOp = { name ->
                    scope.launch(Dispatchers.IO) {
                        val out = RustCoreBridge.executeServerConsoleCommandSafe("/op $name")
                        withContext(Dispatchers.Main) { cmdOutput = out }
                    }
                },
                onKick = { name ->
                    scope.launch(Dispatchers.IO) {
                        val out = RustCoreBridge.executeServerConsoleCommandSafe("/kick $name")
                        val refreshed = RustCoreBridge.listOnlinePlayersJsonSafe()
                        withContext(Dispatchers.Main) {
                            cmdOutput = out
                            onlinePlayersJson = refreshed
                        }
                    }
                },
                onDismiss = { showPlayersDialog = false }
            )
        }

        if (showNewTaskDialog) {
            var taskName by remember { mutableStateOf("Tarea personalizada") }
            var taskAction by remember { mutableStateOf("backup") }
            var taskInterval by remember { mutableStateOf("300") }
            var taskArg by remember { mutableStateOf("") }
            AlertDialog(
                onDismissRequest = { showNewTaskDialog = false },
                title = { Text("Nueva tarea programada", fontWeight = FontWeight.Bold) },
                text = {
                    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        OutlinedTextField(
                            value = taskName,
                            onValueChange = { taskName = it },
                            label = { Text("Nombre") },
                            singleLine = true
                        )
                        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            listOf("backup", "save", "say", "time").forEach { act ->
                                FilterChip(
                                    selected = taskAction == act,
                                    onClick = { taskAction = act },
                                    label = { Text(act, fontSize = 11.sp) }
                                )
                            }
                        }
                        OutlinedTextField(
                            value = taskInterval,
                            onValueChange = { taskInterval = it.filter { c -> c.isDigit() }.take(6) },
                            label = { Text("Intervalo (segundos)") },
                            singleLine = true
                        )
                        OutlinedTextField(
                            value = taskArg,
                            onValueChange = { taskArg = it },
                            label = { Text("Argumento opcional (ej. day o mensaje)") },
                            singleLine = true
                        )
                    }
                },
                confirmButton = {
                    Button(onClick = {
                        val secs = (taskInterval.toLongOrNull() ?: 300L).coerceAtLeast(10L)
                        val name = taskName.trim().ifEmpty { "Tarea $taskAction" }
                        scope.launch {
                            withContext(Dispatchers.IO) {
                                RustCoreBridge.addScheduledTaskSafe(name, secs, taskAction, taskArg.trim())
                            }
                            refreshLists()
                        }
                        showNewTaskDialog = false
                    }) { Text("Crear") }
                },
                dismissButton = {
                    TextButton(onClick = { showNewTaskDialog = false }) { Text("Cancelar") }
                }
            )
        }

        // Apartado Relay UDP NM2 embebido en el servidor
        var relayError by remember { mutableStateOf("") }

        Card(shape = RoundedCornerShape(12.dp)) {
            Column(modifier = Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp)
                ) {
                    Icon(Icons.Default.Public, contentDescription = null, modifier = Modifier.size(18.dp))
                    Text("Relay UDP NM2", fontWeight = FontWeight.SemiBold)
                }
                Text(
                    "Estado: ${if (relayRunning) "ACTIVO (UDP $relayPort)" else "DETENIDO"} | UPnP: ${if (relayUpnp) "OK" else "—"} | Nodos: $relayPeers | Pkts: $relayPkts",
                    fontFamily = FontFamily.Monospace,
                    fontSize = 11.sp
                )
                if (relayPublicAddr.isNotEmpty()) {
                    Text(
                        "Relay: $relayPublicAddr",
                        fontFamily = FontFamily.Monospace,
                        fontSize = 11.sp,
                        color = MaterialTheme.colorScheme.primary
                    )
                }
                if (relayError.isNotEmpty()) {
                    Text(relayError, fontSize = 11.sp, color = MaterialTheme.colorScheme.error)
                }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Button(
                        onClick = {
                            scope.launch {
                                val res = withContext(Dispatchers.IO) {
                                    if (relayRunning) {
                                        RustCoreBridge.stopEmbeddedRelayJsonSafe()
                                    } else {
                                        RustCoreBridge.startEmbeddedRelayJsonSafe(19151)
                                    }
                                }
                                relayStatusRaw = res
                                relayError = runCatching { JSONObject(res).optString("error", "") }.getOrDefault("")
                            }
                        },
                        modifier = Modifier.weight(1f)
                    ) {
                        Icon(
                            imageVector = if (relayRunning) Icons.Default.Stop else Icons.Default.PlayArrow,
                            contentDescription = if (relayRunning) "Detener Relay" else "Activar Relay",
                            modifier = Modifier.size(18.dp)
                        )
                        Spacer(Modifier.width(6.dp))
                        Text(if (relayRunning) "Detener" else "Activar", fontSize = 12.sp)
                    }
                    if (relayPublicAddr.isNotEmpty()) {
                        OutlinedButton(onClick = {
                            meshRelayInput = relayPublicAddr
                            scope.launch {
                                clipboard.setClipEntry(
                                    ClipEntry(ClipData.newPlainText("NM2Relay", relayPublicAddr))
                                )
                            }
                            statusIsError = false
                            statusMsg = "Relay $relayPublicAddr asignado y copiado."
                        }) {
                            Icon(Icons.Default.ContentCopy, contentDescription = "Usar y copiar Relay", modifier = Modifier.size(18.dp))
                        }
                    }
                }
            }
        }

        if (statusMsg.isNotEmpty()) {
            Text(
                statusMsg,
                fontFamily = FontFamily.Monospace,
                fontSize = 11.sp,
                color = if (statusIsError) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.primary
            )
        }
    }
}

@Composable
private fun MeshInviteQrCanvas(payload: String, modifier: Modifier = Modifier) {
    val matrix = remember(payload) { QrCodeEncoder.encode(payload) }
    val size = matrix.size
    androidx.compose.foundation.Canvas(modifier = modifier) {
        drawRect(color = Color.White)
        val cell = this.size.minDimension / size.toFloat()
        for (y in 0 until size) {
            for (x in 0 until size) {
                if (matrix[y][x]) {
                    drawRect(
                        color = Color.Black,
                        topLeft = androidx.compose.ui.geometry.Offset(x * cell, y * cell),
                        size = androidx.compose.ui.geometry.Size(cell, cell)
                    )
                }
            }
        }
    }
}
