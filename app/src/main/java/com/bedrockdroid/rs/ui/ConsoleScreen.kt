package com.bedrockdroid.rs.ui

import android.content.ClipData
import android.widget.Toast
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.Send
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Fullscreen
import androidx.compose.material.icons.filled.FullscreenExit
import androidx.compose.material.icons.filled.Info
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.Share
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.platform.ClipEntry
import androidx.compose.ui.platform.LocalClipboard
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.bedrockdroid.rs.model.AndroidLauncherConfig
import com.bedrockdroid.rs.model.ConsoleLogLine
import com.bedrockdroid.rs.model.EngineLane
import com.bedrockdroid.rs.model.HardwareScanReport
import com.bedrockdroid.rs.model.LogBuffer
import com.bedrockdroid.rs.model.LogLevel
import com.bedrockdroid.rs.model.LogStream
import com.bedrockdroid.rs.model.NetworkProbeReport
import com.bedrockdroid.rs.model.NetworkStateKind
import com.bedrockdroid.rs.model.ServerRuntimeState
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

private enum class ConsoleLogFilter(val label: String) {
    ALL("ALL"),
    DEBUG("DEBUG"),
    INFO("INFO"),
    WARN("WARN"),
    ERROR("ERROR")
}

@Composable
fun StatusCard(
    config: AndroidLauncherConfig,
    isServerRunning: Boolean,
    hardwareReport: HardwareScanReport?,
    networkReport: NetworkProbeReport?,
    onSelectLane: (EngineLane) -> Unit,
    onUpdateConfig: (AndroidLauncherConfig) -> Unit = {},
    onStartOrStop: () -> Unit,
    modifier: Modifier = Modifier
) {
    val context = LocalContext.current
    val coroutineScope = rememberCoroutineScope()
    val liveHardware by ServerRuntimeState.hardwareReport.collectAsState()
    val liveNetwork by ServerRuntimeState.networkReport.collectAsState()
    val isScanningHardware by ServerRuntimeState.isScanningHardware.collectAsState()
    val isProbingNetwork by ServerRuntimeState.isProbingNetwork.collectAsState()
    val connectedPlayer by ServerRuntimeState.connectedPlayer.collectAsState()

    val effectiveHardware = liveHardware ?: hardwareReport
    val effectiveNetwork = liveNetwork ?: networkReport
    var showLoopbackInfoDialog by remember { mutableStateOf(false) }

    if (showLoopbackInfoDialog) {
        AlertDialog(
            onDismissRequest = { showLoopbackInfoDialog = false },
            title = {
                Text(
                    text = "Conexión en el mismo teléfono (Android)",
                    fontWeight = FontWeight.Bold
                )
            },
            text = {
                Text(
                    "Si estás usando Minecraft en este mismo teléfono y no aparece el servidor, es una limitación de red de Android. Prueba a conectarte desde otro dispositivo en la misma red Wi-Fi usando la IP LAN (ej. 192.168.1.84:19132)."
                )
            },
            confirmButton = {
                TextButton(onClick = { showLoopbackInfoDialog = false }) {
                    Text("Entendido")
                }
            }
        )
    }

    ElevatedCard(
        modifier = modifier,
        colors = CardDefaults.elevatedCardColors(
            containerColor = MaterialTheme.colorScheme.surfaceVariant,
            contentColor = MaterialTheme.colorScheme.onSurface
        ),
        shape = RoundedCornerShape(14.dp)
    ) {
        Column(
            modifier = Modifier.padding(horizontal = 12.dp, vertical = 8.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp)
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically
            ) {
                Column(modifier = Modifier.weight(1f).padding(end = 8.dp)) {
                    Text(
                        text = config.serverName,
                        style = MaterialTheme.typography.titleSmall,
                        fontWeight = FontWeight.Bold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis
                    )
                    Text(
                        text = if (isServerRunning) {
                            "ACTIVO · ${config.activeLane.label}"
                        } else {
                            "DETENIDO · ${config.activeLane.label}"
                        },
                        style = MaterialTheme.typography.bodySmall,
                        color = if (isServerRunning) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant,
                        fontWeight = FontWeight.SemiBold
                    )
                }

                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Button(
                        onClick = {
                            if (!isServerRunning) {
                                onStartOrStop()
                            }
                        },
                        enabled = !isServerRunning,
                        colors = ButtonDefaults.buttonColors(
                            containerColor = Color(0xFF047857)
                        ),
                        shape = RoundedCornerShape(10.dp),
                        contentPadding = PaddingValues(horizontal = 10.dp, vertical = 6.dp)
                    ) {
                        Icon(
                            imageVector = Icons.Default.PlayArrow,
                            contentDescription = "Iniciar servidor",
                            modifier = Modifier.size(15.dp)
                        )
                        Spacer(Modifier.width(4.dp))
                        Text("Iniciar", fontSize = 12.sp, maxLines = 1)
                    }

                    Button(
                        onClick = {
                            if (isServerRunning) {
                                onStartOrStop()
                            }
                        },
                        enabled = isServerRunning,
                        colors = ButtonDefaults.buttonColors(
                            containerColor = Color(0xFFDC2626)
                        ),
                        shape = RoundedCornerShape(10.dp),
                        contentPadding = PaddingValues(horizontal = 10.dp, vertical = 6.dp)
                    ) {
                        Icon(
                            imageVector = Icons.Default.Close,
                            contentDescription = "Detener servidor",
                            modifier = Modifier.size(15.dp)
                        )
                        Spacer(Modifier.width(4.dp))
                        Text("Detener", fontSize = 12.sp, maxLines = 1)
                    }
                }
            }

            var showConsolePlayersDialog by remember { mutableStateOf(false) }
            var consolePlayersJson by remember { mutableStateOf("[]") }
            FilledTonalButton(
                onClick = {
                    coroutineScope.launch {
                        consolePlayersJson = withContext(Dispatchers.IO) {
                            com.bedrockdroid.rs.nativebridge.RustCoreBridge.listOnlinePlayersJsonSafe()
                        }
                        showConsolePlayersDialog = true
                    }
                },
                colors = ButtonDefaults.filledTonalButtonColors(
                    containerColor = if (connectedPlayer.connected) Color(0xFFD1FAE5) else Color(0xFFF1F5F9),
                    contentColor = if (connectedPlayer.connected) Color(0xFF065F46) else Color(0xFF475569)
                ),
                shape = RoundedCornerShape(10.dp),
                contentPadding = PaddingValues(horizontal = 10.dp, vertical = 6.dp),
                modifier = Modifier.fillMaxWidth()
            ) {
                Text(
                    text = when {
                        connectedPlayer.connected ->
                            "Jugador conectado: ${connectedPlayer.playerName} (${connectedPlayer.count})"
                        isServerRunning -> "Sin jugadores · Esperando Login"
                        else -> "Sin jugadores · Servidor detenido"
                    },
                    fontSize = 11.sp,
                    fontWeight = FontWeight.SemiBold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis
                )
            }
            if (showConsolePlayersDialog) {
                OnlinePlayersDialog(
                    playersJson = consolePlayersJson,
                    onOp = { name ->
                        coroutineScope.launch(Dispatchers.IO) {
                            com.bedrockdroid.rs.nativebridge.RustCoreBridge.executeServerConsoleCommandSafe("/op $name")
                        }
                    },
                    onKick = { name ->
                        coroutineScope.launch(Dispatchers.IO) {
                            com.bedrockdroid.rs.nativebridge.RustCoreBridge.executeServerConsoleCommandSafe("/kick $name")
                            consolePlayersJson = com.bedrockdroid.rs.nativebridge.RustCoreBridge.listOnlinePlayersJsonSafe()
                        }
                    },
                    onDismiss = { showConsolePlayersDialog = false }
                )
            }

            // Inputs RAM (MB) y Threads bloqueados mientras isRunning == true
            var ramDraft by remember(config.rustMaxRamMb) { mutableStateOf(config.rustMaxRamMb.toString()) }
            var threadsDraft by remember(config.rustBlockingThreads) { mutableStateOf(config.rustBlockingThreads.toString()) }
            LaunchedEffect(config.rustMaxRamMb) {
                if (ramDraft != config.rustMaxRamMb.toString()) {
                    ramDraft = config.rustMaxRamMb.toString()
                }
            }
            LaunchedEffect(config.rustBlockingThreads) {
                if (threadsDraft != config.rustBlockingThreads.toString()) {
                    threadsDraft = config.rustBlockingThreads.toString()
                }
            }
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp)
            ) {
                OutlinedTextField(
                    value = ramDraft,
                    onValueChange = { raw ->
                        if (!isServerRunning) {
                            val digits = raw.filter { it.isDigit() }.take(5)
                            ramDraft = digits
                            digits.toIntOrNull()?.let { parsed ->
                                if (parsed in 512..32768) {
                                    onUpdateConfig(config.copy(rustMaxRamMb = parsed))
                                }
                            }
                        }
                    },
                    enabled = !isServerRunning,
                    label = { Text("RAM (MB)", fontSize = 10.sp) },
                    singleLine = true,
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                    textStyle = TextStyle(fontFamily = FontFamily.Monospace, fontSize = 12.sp),
                    modifier = Modifier.weight(1f)
                )
                OutlinedTextField(
                    value = threadsDraft,
                    onValueChange = { raw ->
                        if (!isServerRunning) {
                            val digits = raw.filter { it.isDigit() }.take(2)
                            threadsDraft = digits
                            digits.toIntOrNull()?.let { parsed ->
                                if (parsed in 1..64) {
                                    onUpdateConfig(config.copy(rustBlockingThreads = parsed))
                                }
                            }
                        }
                    },
                    enabled = !isServerRunning,
                    label = { Text("Threads", fontSize = 10.sp) },
                    singleLine = true,
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                    textStyle = TextStyle(fontFamily = FontFamily.Monospace, fontSize = 12.sp),
                    modifier = Modifier.weight(1f)
                )
            }

            // Chips bloqueados si isServerRunning == true + Toast si se pulsan activos
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(6.dp)
            ) {
                EngineLane.entries.forEach { lane ->
                    Box(modifier = Modifier.weight(1f)) {
                        FilterChip(
                            selected = config.activeLane == lane,
                            enabled = !isServerRunning,
                            onClick = {
                                if (!isServerRunning) {
                                    onSelectLane(lane)
                                }
                            },
                            label = {
                                Text(
                                    text = lane.label,
                                    fontSize = 11.sp,
                                    maxLines = 1,
                                    softWrap = false
                                )
                            },
                            modifier = Modifier
                                .fillMaxWidth()
                                .height(30.dp)
                        )
                        if (isServerRunning) {
                            Box(
                                modifier = Modifier
                                    .matchParentSize()
                                    .clickable(
                                        interactionSource = remember { MutableInteractionSource() },
                                        indication = null
                                    ) {
                                        Toast.makeText(
                                            context,
                                            "Detén el servidor antes de cambiar de perfil",
                                            Toast.LENGTH_SHORT
                                        ).show()
                                    }
                            )
                        }
                    }
                }
            }

            val port = if (config.activeLane == EngineLane.JAVA) config.javaPort else config.bedrockPort
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically
            ) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(4.dp),
                    modifier = Modifier.clickable { showLoopbackInfoDialog = true }
                ) {
                    Text(
                        text = "127.0.0.1:$port",
                        fontSize = 11.sp,
                        fontFamily = FontFamily.Monospace,
                        fontWeight = FontWeight.SemiBold,
                        color = MaterialTheme.colorScheme.onSurface
                    )
                    Icon(
                        imageVector = Icons.Default.Info,
                        contentDescription = "Aviso sobre loopback en Android",
                        tint = Color(0xFF0284C7),
                        modifier = Modifier.size(14.dp)
                    )
                }

                val hwSnapshot = effectiveHardware
                if (hwSnapshot != null) {
                    val totalGb = ((hwSnapshot.ramTotalMb + 512) / 1024).coerceAtLeast(1)
                    Text(
                        text = "${hwSnapshot.detectedCores} núcleos · $totalGb GB totales",
                        fontSize = 11.sp,
                        fontFamily = FontFamily.Monospace,
                        color = Color(0xFF047857),
                        fontWeight = FontWeight.SemiBold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis
                    )
                } else {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(4.dp)
                    ) {
                        if (isScanningHardware || isServerRunning) {
                            CircularProgressIndicator(
                                modifier = Modifier.size(11.dp),
                                strokeWidth = 1.5.dp,
                                color = Color(0xFF047857)
                            )
                        }
                        Text(
                            text = "Escaneando SoC...",
                            fontSize = 11.sp,
                            fontFamily = FontFamily.Monospace,
                            color = MaterialTheme.colorScheme.onSurfaceVariant
                        )
                    }
                }

                val netSnapshot = effectiveNetwork
                if (netSnapshot != null) {
                    val netLabel = when (netSnapshot.networkState) {
                        NetworkStateKind.UPNP_OK -> "${netSnapshot.lanIp} · upnp_ok"
                        NetworkStateKind.CGNAT -> "${netSnapshot.lanIp} · CGNAT"
                        NetworkStateKind.LOCAL_ONLY -> if (netSnapshot.lanIp != "127.0.0.1") "LAN ${netSnapshot.lanIp}" else "Local ${netSnapshot.lanIp}"
                    }
                    Text(
                        text = netLabel,
                        fontSize = 11.sp,
                        fontFamily = FontFamily.Monospace,
                        fontWeight = FontWeight.SemiBold,
                        color = when (netSnapshot.networkState) {
                            NetworkStateKind.UPNP_OK -> MaterialTheme.colorScheme.primary
                            NetworkStateKind.CGNAT -> Color(0xFFF59E0B)
                            NetworkStateKind.LOCAL_ONLY -> if (netSnapshot.lanIp != "127.0.0.1") MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface
                        },
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis
                    )
                } else {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(4.dp)
                    ) {
                        if (isProbingNetwork || isServerRunning) {
                            CircularProgressIndicator(
                                modifier = Modifier.size(11.dp),
                                strokeWidth = 1.5.dp,
                                color = Color(0xFF047857)
                            )
                        }
                        Text(
                            text = "Escaneando red...",
                            fontSize = 11.sp,
                            fontFamily = FontFamily.Monospace,
                            color = MaterialTheme.colorScheme.onSurfaceVariant
                        )
                    }
                }
            }
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
fun ConsoleScreen(
    config: AndroidLauncherConfig,
    isRunning: Boolean,
    logs: List<ConsoleLogLine>,
    hardwareReport: HardwareScanReport?,
    networkReport: NetworkProbeReport?,
    onSelectLane: (EngineLane) -> Unit,
    onUpdateConfig: (AndroidLauncherConfig) -> Unit = {},
    onStartOrStop: () -> Unit,
    onRunCommand: (String) -> Unit,
    onClearLogs: () -> Unit,
    latestCrashFileName: String? = null,
    latestCrashText: String? = null,
    onShareCrash: (() -> Unit)? = null,
    onDismissCrash: (() -> Unit)? = null,
    modifier: Modifier = Modifier
) {
    val context = LocalContext.current
    val coroutineScope = rememberCoroutineScope()
    val clipboard = LocalClipboard.current
    val isServerRunning = isRunning

    var commandText by remember { mutableStateOf("") }
    var activeFilter by remember { mutableStateOf(ConsoleLogFilter.ALL) }
    var searchQuery by remember { mutableStateOf("") }
    var autoScroll by remember { mutableStateOf(true) }
    var isMaximized by remember { mutableStateOf(false) }

    val listState = rememberLazyListState()

    val submitCommand: () -> Unit = {
        val clean = commandText.replace("\n", "").trim()
        if (clean.isNotEmpty()) {
            onRunCommand(clean)
            commandText = ""
        }
    }

    val filteredLogs = remember(logs, activeFilter, searchQuery) {
        logs.filter { line ->
            val levelMatches = when (activeFilter) {
                ConsoleLogFilter.ALL -> true
                ConsoleLogFilter.DEBUG -> line.level == LogLevel.DEBUG
                ConsoleLogFilter.INFO -> line.level == LogLevel.INFO
                ConsoleLogFilter.WARN -> line.level == LogLevel.WARN
                ConsoleLogFilter.ERROR -> line.level == LogLevel.ERROR
            }
            val queryMatches = searchQuery.isBlank() ||
                line.text.contains(searchQuery, ignoreCase = true) ||
                line.tag.contains(searchQuery, ignoreCase = true)
            levelMatches && queryMatches
        }
    }

    val copyAllLogs: () -> Unit = {
        val fullText = LogBuffer.snapshotText(filteredLogs)
        coroutineScope.launch {
            clipboard.setClipEntry(ClipEntry(ClipData.newPlainText("bedrockdroid_logs", fullText)))
        }
        runCatching { Toast.makeText(context, "Logs copiados", Toast.LENGTH_SHORT).show() }
    }

    LaunchedEffect(filteredLogs.size, autoScroll, isMaximized) {
        if (autoScroll && filteredLogs.isNotEmpty()) {
            runCatching { listState.animateScrollToItem(filteredLogs.lastIndex) }
        }
    }

    Column(
        modifier = modifier
            .fillMaxSize()
            .then(
                if (isMaximized) Modifier else Modifier.padding(horizontal = 12.dp, vertical = 6.dp)
            ),
        verticalArrangement = Arrangement.spacedBy(if (isMaximized) 0.dp else 6.dp)
    ) {
        // 1. Tarjeta superior de estado (oculta en Pantalla Completa)
        if (!isMaximized) {
            if (latestCrashText != null) {
                ElevatedCard(
                    colors = CardDefaults.elevatedCardColors(containerColor = Color(0xFFFEF2F2)),
                    shape = RoundedCornerShape(14.dp)
                ) {
                    Column(
                        modifier = Modifier.padding(10.dp),
                        verticalArrangement = Arrangement.spacedBy(4.dp)
                    ) {
                        Text(
                            text = "Crash anterior detectado (${latestCrashFileName ?: "crash.txt"})",
                            color = Color(0xFF991B1B),
                            fontWeight = FontWeight.Bold,
                            fontSize = 12.sp
                        )
                        Text(
                            text = latestCrashText.lineSequence().take(3).joinToString("\n"),
                            color = Color(0xFF7F1D1D),
                            fontFamily = FontFamily.Monospace,
                            fontSize = 11.sp
                        )
                        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            TextButton(onClick = {
                                coroutineScope.launch {
                                    clipboard.setClipEntry(
                                        ClipEntry(ClipData.newPlainText("bedrockdroid_crash", latestCrashText))
                                    )
                                }
                                runCatching { Toast.makeText(context, "Crash copiado", Toast.LENGTH_SHORT).show() }
                            }) {
                                Text("Copiar crash", fontSize = 12.sp)
                            }
                            if (onShareCrash != null) {
                                TextButton(onClick = onShareCrash) {
                                    Text("Compartir .txt", fontSize = 12.sp)
                                }
                            }
                            if (onDismissCrash != null) {
                                TextButton(onClick = onDismissCrash) {
                                    Text("Descartar", fontSize = 12.sp)
                                }
                            }
                        }
                    }
                }
            }

            StatusCard(
                config = config,
                isServerRunning = isServerRunning,
                hardwareReport = hardwareReport,
                networkReport = networkReport,
                onSelectLane = onSelectLane,
                onUpdateConfig = onUpdateConfig,
                onStartOrStop = onStartOrStop
            )
        }

        // TAREA 4: Terminal Linux REAL (Cabecera + Filtros + Lista weight(1f) + Input fijo abajo)
        Column(
            modifier = (
                if (isMaximized) {
                    Modifier.fillMaxSize()
                } else {
                    Modifier.weight(1f).fillMaxWidth()
                }
            )
                .clip(RoundedCornerShape(if (isMaximized) 0.dp else 14.dp))
                .background(Color(0xFF0B1120))
        ) {
            // 2a. Cabecera con Exportar, Limpiar y Pantalla Completa en la esquina superior derecha
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .background(Color(0xFF1E293B))
                    .combinedClickable(
                        onClick = {},
                        onLongClick = copyAllLogs
                    )
                    .padding(horizontal = 10.dp, vertical = 4.dp),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically
            ) {
                Column(modifier = Modifier.weight(1f).padding(end = 6.dp)) {
                    Text(
                        text = "root@bedrockdroid:~# (${filteredLogs.size}/${logs.size})",
                        color = Color(0xFF34D399),
                        fontFamily = FontFamily.Monospace,
                        fontSize = 11.sp,
                        fontWeight = FontWeight.SemiBold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis
                    )
                    Text(
                        text = "Terminal ARM64 · Mantén pulsado para copiar",
                        color = Color(0xFF94A3B8),
                        fontSize = 10.sp,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis
                    )
                }
                Row(
                    horizontalArrangement = Arrangement.spacedBy(2.dp),
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    TextButton(
                        onClick = {
                            coroutineScope.launch(Dispatchers.IO) {
                                LogBuffer.exportLogs(context)
                            }
                        },
                        contentPadding = PaddingValues(horizontal = 8.dp, vertical = 2.dp)
                    ) {
                        Icon(
                            imageVector = Icons.Default.Share,
                            contentDescription = "Exportar logs",
                            tint = Color(0xFF34D399),
                            modifier = Modifier.size(15.dp)
                        )
                        Spacer(Modifier.width(4.dp))
                        Text(
                            text = "Exportar",
                            color = Color(0xFF34D399),
                            fontSize = 11.sp,
                            fontWeight = FontWeight.SemiBold,
                            maxLines = 1,
                            softWrap = false
                        )
                    }
                    IconButton(onClick = onClearLogs, modifier = Modifier.size(30.dp)) {
                        Icon(
                            imageVector = Icons.Default.Delete,
                            contentDescription = "Limpiar consola",
                            tint = Color(0xFF94A3B8),
                            modifier = Modifier.size(16.dp)
                        )
                    }
                    IconButton(
                        onClick = { isMaximized = !isMaximized },
                        modifier = Modifier.size(32.dp)
                    ) {
                        Icon(
                            imageVector = if (isMaximized) Icons.Default.FullscreenExit else Icons.Default.Fullscreen,
                            contentDescription = if (isMaximized) "Salir de Pantalla Completa" else "Pantalla Completa",
                            tint = if (isMaximized) Color(0xFF34D399) else Color(0xFFE2E8F0),
                            modifier = Modifier.size(20.dp)
                        )
                    }
                }
            }

            // 2b. Filtros compactos (visibles en modo normal para ceder espacio al log)
            if (!isMaximized) {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .background(Color(0xFF111827))
                        .padding(horizontal = 8.dp, vertical = 4.dp),
                    verticalArrangement = Arrangement.spacedBy(4.dp)
                ) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.SpaceBetween
                    ) {
                        Row(
                            modifier = Modifier
                                .weight(1f)
                                .horizontalScroll(rememberScrollState()),
                            horizontalArrangement = Arrangement.spacedBy(6.dp)
                        ) {
                            ConsoleLogFilter.entries.forEach { filter ->
                                FilterChip(
                                    selected = activeFilter == filter,
                                    onClick = { activeFilter = filter },
                                    label = {
                                        Text(
                                            text = filter.label,
                                            fontFamily = FontFamily.Monospace,
                                            fontSize = 11.sp,
                                            maxLines = 1,
                                            softWrap = false
                                        )
                                    },
                                    modifier = Modifier.height(30.dp)
                                )
                            }
                        }
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(4.dp),
                            modifier = Modifier.padding(start = 6.dp)
                        ) {
                            Text(
                                text = "Auto",
                                color = Color(0xFFCBD5E1),
                                fontSize = 11.sp,
                                maxLines = 1
                            )
                            Switch(
                                checked = autoScroll,
                                onCheckedChange = { autoScroll = it }
                            )
                        }
                    }

                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .height(48.dp)
                            .clip(RoundedCornerShape(10.dp))
                            .background(Color(0xFF0F172A))
                            .border(1.dp, Color(0xFF334155), RoundedCornerShape(10.dp))
                            .padding(horizontal = 10.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp)
                    ) {
                        Icon(
                            imageVector = Icons.Default.Search,
                            contentDescription = null,
                            tint = Color(0xFF94A3B8),
                            modifier = Modifier.size(16.dp)
                        )
                        Box(modifier = Modifier.weight(1f), contentAlignment = Alignment.CenterStart) {
                            if (searchQuery.isEmpty()) {
                                Text(
                                    text = "Buscar en logs (JNI, PANIC, RakNet)...",
                                    fontFamily = FontFamily.Monospace,
                                    fontSize = 12.sp,
                                    color = Color(0xFF64748B),
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis
                                )
                            }
                            BasicTextField(
                                value = searchQuery,
                                onValueChange = { searchQuery = it },
                                singleLine = true,
                                textStyle = TextStyle(
                                    color = Color.White,
                                    fontFamily = FontFamily.Monospace,
                                    fontSize = 12.sp
                                ),
                                cursorBrush = SolidColor(Color(0xFF10B981)),
                                modifier = Modifier.fillMaxWidth()
                            )
                        }
                        if (searchQuery.isNotEmpty()) {
                            IconButton(onClick = { searchQuery = "" }, modifier = Modifier.size(24.dp)) {
                                Icon(
                                    imageVector = Icons.Default.Close,
                                    contentDescription = "Limpiar búsqueda",
                                    tint = Color(0xFF94A3B8),
                                    modifier = Modifier.size(14.dp)
                                )
                            }
                        }
                    }
                }
            }

            // 3. Lista de logs con Modifier.weight(1f) ocupando todo el espacio restante
            Box(
                modifier = Modifier
                    .weight(1f)
                    .fillMaxWidth()
            ) {
                SelectionContainer {
                    LazyColumn(
                        state = listState,
                        modifier = Modifier
                            .fillMaxSize()
                            .padding(start = 12.dp, end = 12.dp, top = 8.dp, bottom = 54.dp),
                        verticalArrangement = Arrangement.spacedBy(4.dp)
                    ) {
                        items(filteredLogs, key = { it.id }) { line ->
                            val lineColor = when (line.stream) {
                                LogStream.CMD -> Color(0xFF34D399)
                                LogStream.DEBUG -> Color(0xFF94A3B8)
                                LogStream.WARN -> Color(0xFFFBBF24)
                                LogStream.ERR -> Color(0xFFF87171)
                                LogStream.NET -> Color(0xFF38BDF8)
                                LogStream.STDOUT -> Color(0xFFE2E8F0)
                            }
                            Text(
                                text = "[${line.time}] [${line.level.badge}] ${line.text}",
                                color = lineColor,
                                fontFamily = FontFamily.Monospace,
                                fontSize = 12.sp,
                                lineHeight = 17.sp
                            )
                        }
                    }
                }

                SmallFloatingActionButton(
                    onClick = copyAllLogs,
                    containerColor = Color(0xFF047857),
                    contentColor = Color.White,
                    modifier = Modifier
                        .align(Alignment.BottomEnd)
                        .padding(10.dp)
                ) {
                    Row(
                        modifier = Modifier.padding(horizontal = 10.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(4.dp)
                    ) {
                        Icon(
                            imageVector = Icons.Default.Check,
                            contentDescription = "Copiar todo",
                            modifier = Modifier.size(16.dp)
                        )
                        Text(
                            text = "Copiar todo",
                            fontSize = 11.sp,
                            fontWeight = FontWeight.SemiBold,
                            maxLines = 1
                        )
                    }
                }
            }

            if (!isMaximized) {
                val quickCmds = listOf("./launch bedrock", "./launch java", "./launch hybrid", "ping", "netcheck", "pinglan", "sockets", "soc", "stop", "help", "/save", "/list", "/weather clear", "/reload")
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .horizontalScroll(rememberScrollState())
                        .background(Color(0xFF111827))
                        .padding(horizontal = 8.dp, vertical = 3.dp),
                    horizontalArrangement = Arrangement.spacedBy(6.dp)
                ) {
                    quickCmds.forEach { qc ->
                        val isLaunchCmd = qc.startsWith("./launch")
                        val isStopCmd = qc == "stop"
                        val chipEnabled = when {
                            isLaunchCmd -> !isRunning
                            isStopCmd -> isRunning
                            else -> true
                        }
                        SuggestionChip(
                            onClick = { onRunCommand(qc) },
                            enabled = chipEnabled,
                            label = {
                                Text(
                                    text = qc,
                                    fontFamily = FontFamily.Monospace,
                                    fontSize = 11.sp,
                                    color = if (chipEnabled) Color(0xFFE2E8F0) else Color(0xFF64748B),
                                    maxLines = 1,
                                    softWrap = false
                                )
                            },
                            colors = SuggestionChipDefaults.suggestionChipColors(
                                containerColor = Color(0xFF1E293B),
                                disabledContainerColor = Color(0xFF0F172A)
                            ),
                            border = null,
                            modifier = Modifier.height(28.dp)
                        )
                    }
                }
            }

            // 4. Input de texto fijo abajo con el prompt root@bedrockdroid:~# _ (SIEMPRE visible)
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .background(Color(0xFF0F172A))
                    .border(1.dp, Color(0xFF1E293B))
                    .padding(horizontal = 8.dp, vertical = 6.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp)
            ) {
                Row(
                    modifier = Modifier
                        .weight(1f)
                        .height(44.dp)
                        .clip(RoundedCornerShape(8.dp))
                        .background(Color(0xFF020617))
                        .border(1.dp, Color(0xFF334155), RoundedCornerShape(8.dp))
                        .padding(horizontal = 10.dp),
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Text(
                        text = "root@bedrockdroid:~# ",
                        color = Color(0xFF34D399),
                        fontFamily = FontFamily.Monospace,
                        fontSize = 12.sp,
                        fontWeight = FontWeight.Bold,
                        maxLines = 1
                    )
                    Box(modifier = Modifier.weight(1f), contentAlignment = Alignment.CenterStart) {
                        if (commandText.isEmpty()) {
                            Text(
                                text = "_",
                                fontFamily = FontFamily.Monospace,
                                fontSize = 13.sp,
                                color = Color(0xFF34D399),
                                maxLines = 1
                            )
                        }
                        BasicTextField(
                            value = commandText,
                            onValueChange = { next ->
                                if (next.contains('\n')) {
                                    commandText = next.replace("\n", "")
                                    submitCommand()
                                } else {
                                    commandText = next
                                }
                            },
                            singleLine = true,
                            textStyle = TextStyle(
                                color = Color.White,
                                fontFamily = FontFamily.Monospace,
                                fontSize = 13.sp
                            ),
                            cursorBrush = SolidColor(Color(0xFF34D399)),
                            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Send),
                            keyboardActions = KeyboardActions(
                                onSend = { submitCommand() }
                            ),
                            modifier = Modifier
                                .fillMaxWidth()
                                .onPreviewKeyEvent { keyEvent ->
                                    if ((keyEvent.key == Key.Enter || keyEvent.key == Key.NumPadEnter) &&
                                        keyEvent.type == KeyEventType.KeyUp
                                    ) {
                                        submitCommand()
                                        true
                                    } else {
                                        false
                                    }
                                }
                        )
                    }
                }

                FilledIconButton(
                    onClick = submitCommand,
                    colors = IconButtonDefaults.filledIconButtonColors(
                        containerColor = Color(0xFF047857)
                    ),
                    modifier = Modifier.size(44.dp)
                ) {
                    Icon(Icons.AutoMirrored.Filled.Send, contentDescription = "Ejecutar comando")
                }
            }
        }
    }
}
