package com.bedrockdroid.rs.ui

import android.app.ActivityManager
import android.content.Context
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.fragment.app.FragmentActivity
import com.bedrockdroid.rs.BuildConfig
import com.bedrockdroid.rs.engine.EngineLaunchPlanner
import com.bedrockdroid.rs.model.AndroidLauncherConfig
import com.bedrockdroid.rs.model.HardwareTierOption
import com.bedrockdroid.rs.model.ServerRuntimeState
import com.bedrockdroid.rs.model.mergeServerPropertiesIntoConfig
import com.bedrockdroid.rs.model.parseConfiguredHardwareTier
import com.bedrockdroid.rs.nativebridge.RustCoreBridge
import com.bedrockdroid.rs.security.BiometricAuthManager
import com.bedrockdroid.rs.ui.theme.MinecraftThemeKind
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.io.File

@Composable
fun SettingsScreen(
    config: AndroidLauncherConfig,
    isRunning: Boolean = false,
    onUpdateConfig: (AndroidLauncherConfig) -> Unit,
    selectedTheme: MinecraftThemeKind = MinecraftThemeKind.OVERWORLD,
    onSelectTheme: (MinecraftThemeKind) -> Unit = {},
    oledMode: Boolean = false,
    onToggleOledMode: (Boolean) -> Unit = {},
    navIconsOnly: Boolean = true,
    onToggleNavIconsOnly: (Boolean) -> Unit = {},
    modifier: Modifier = Modifier
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val hardwareReport by ServerRuntimeState.hardwareReport.collectAsState()
    val laneDir = remember(config.activeLane) {
        EngineLaunchPlanner.laneDirectory(context.filesDir, config.activeLane).absolutePath
    }

    // Bloque A & B: Estado server.properties + Redstone + HardwareTier desde Rust
    var srvGenerator by remember { mutableStateOf("flat") }
    var srvSeed by remember { mutableStateOf("12345") }
    var srvGamemode by remember { mutableStateOf("survival") }
    var srvDifficulty by remember { mutableIntStateOf(1) }
    var srvMaxPlayers by remember { mutableStateOf("10") }
    var srvViewDist by remember { mutableIntStateOf(4) }
    var srvOnlineMode by remember { mutableStateOf(false) }
    var srvAllowList by remember { mutableStateOf(false) }
    var srvRedstoneParity by remember { mutableStateOf("bedrock") }
    var srvRedstoneBudget by remember { mutableIntStateOf(512) }
    var selectedHwTier by remember { mutableStateOf(HardwareTierOption.AUTO) }
    var propsStatus by remember { mutableStateOf("") }
    var propsLoaded by remember(laneDir) { mutableStateOf(false) }
    var lastSyncedServerName by remember(laneDir) { mutableStateOf("") }
    var lastSyncedJavaPort by remember(laneDir) { mutableIntStateOf(0) }
    val latestConfig by rememberUpdatedState(config)

    fun buildServerPropertiesPayload(serverName: String, javaPort: Int): String = JSONObject().apply {
        put("server_name", serverName.trim().ifEmpty { "BedrockDroid Survival ARM64" })
        put("generator", srvGenerator)
        put("level_seed", srvSeed.toLongOrNull() ?: 12345L)
        put("gamemode", srvGamemode)
        put("difficulty", srvDifficulty)
        put("max_players", (srvMaxPlayers.toIntOrNull() ?: 10).coerceIn(1, 100))
        put("view_distance", srvViewDist.coerceIn(2, 16))
        put("online_mode", srvOnlineMode)
        put("allow_list", srvAllowList)
        put("java_port", javaPort.coerceIn(1024, 65535))
        put("redstone_parity", srvRedstoneParity)
        put("max_redstone_updates_per_tick", srvRedstoneBudget.coerceIn(128, 2048))
    }.toString()

    LaunchedEffect(laneDir) {
        val (propsExistedBefore, raw, hwRaw) = withContext(Dispatchers.IO) {
            val existed = File(laneDir, "server.properties").exists()
            Triple(
                existed,
                RustCoreBridge.getServerConfigJsonSafe(laneDir),
                RustCoreBridge.getHardwareProfileJsonSafe()
            )
        }
        parseConfiguredHardwareTier(hwRaw)?.let { selectedHwTier = it }
        runCatching {
            val o = JSONObject(raw)
            srvGenerator = o.optString("generator", "flat")
            srvSeed = o.optLong("level_seed", 12345L).toString()
            srvGamemode = o.optString("gamemode", "survival")
            srvDifficulty = o.optInt("difficulty", 1)
            srvMaxPlayers = o.optInt("max_players", 10).toString()
            srvViewDist = o.optInt("view_distance", 4)
            srvOnlineMode = o.optBoolean("online_mode", false)
            srvAllowList = o.optBoolean("allow_list", false)
            srvRedstoneParity = o.optString("redstone_parity", "bedrock")
            srvRedstoneBudget = o.optInt("max_redstone_updates_per_tick", 512)
        }
        if (propsExistedBefore) {
            val currentCfg = latestConfig
            val merged = mergeServerPropertiesIntoConfig(
                current = currentCfg,
                propsJson = raw,
                allowJavaPortUpdate = !isRunning
            )
            lastSyncedServerName = merged.serverName
            lastSyncedJavaPort = merged.javaPort
            if (merged != currentCfg) {
                onUpdateConfig(merged)
            }
        } else {
            lastSyncedServerName = ""
            lastSyncedJavaPort = 0
        }
        propsLoaded = true
    }

    LaunchedEffect(laneDir, propsLoaded, config.serverName, config.javaPort) {
        if (!propsLoaded) return@LaunchedEffect
        val cleanName = config.serverName.trim()
        val port = config.javaPort
        if (cleanName.isEmpty() || port !in 1024..65535) return@LaunchedEffect
        if (config.serverName == lastSyncedServerName && port == lastSyncedJavaPort) return@LaunchedEffect
        delay(400L)
        val payload = buildServerPropertiesPayload(config.serverName, port)
        val ok = withContext(Dispatchers.IO) {
            val res = RustCoreBridge.updateServerConfigJsonSafe(laneDir, payload)
            runCatching { JSONObject(res).optBoolean("ok", false) }.getOrDefault(false)
        }
        if (ok) {
            lastSyncedServerName = config.serverName
            lastSyncedJavaPort = port
        }
    }

    fun persistServerProperties() {
        val targetName = config.serverName
        val targetJavaPort = config.javaPort
        scope.launch(Dispatchers.IO) {
            val payload = buildServerPropertiesPayload(targetName, targetJavaPort)
            val res = RustCoreBridge.updateServerConfigJsonSafe(laneDir, payload)
            val ok = runCatching { JSONObject(res).optBoolean("ok", false) }.getOrDefault(false)
            withContext(Dispatchers.Main) {
                if (ok) {
                    lastSyncedServerName = targetName
                    lastSyncedJavaPort = targetJavaPort
                    propsStatus = "server.properties guardado y mundo sincronizado."
                } else {
                    propsStatus = "Error guardando: $res"
                }
            }
        }
    }

    val (totalRamMb, largeHeapMb) = remember(hardwareReport) {
        val am = context.getSystemService(Context.ACTIVITY_SERVICE) as? ActivityManager
        val largeClass = hardwareReport?.largeHeapClassMb
            ?: runCatching { am?.largeMemoryClass ?: 512 }.getOrDefault(512).coerceAtLeast(256)
        val totalMb = hardwareReport?.ramTotalMb ?: runCatching {
            val memInfo = ActivityManager.MemoryInfo()
            am?.getMemoryInfo(memInfo)
            (memInfo.totalMem / (1024L * 1024L)).toInt()
        }.getOrDefault(8192).coerceAtLeast(2048)
        totalMb to largeClass
    }

    val totalRamGb = ((totalRamMb + 512) / 1024).coerceAtLeast(1)
    // Límite estricto Dalvik/ART: la JVM no debe superar ActivityManager.getLargeMemoryClass()
    val jvmSliderMaxMb = largeHeapMb.coerceAtLeast(256)
    val jvmSliderMinMb = 256.coerceAtMost(jvmSliderMaxMb)
    val effectiveJvmXmx = config.jvmXmxMb.coerceIn(jvmSliderMinMb, jvmSliderMaxMb)
    val effectiveJvmXms = config.jvmXmsMb.coerceIn(128.coerceAtMost(effectiveJvmXmx), effectiveJvmXmx)

    // El motor Rust nativo no está sujeto a Dalvik y puede usar hasta el 85% de la RAM física real
    val rustSliderMaxMb = (((totalRamMb * 0.85).toInt() / 512) * 512).coerceAtLeast(1024)
    val effectiveRustRamMb = config.rustMaxRamMb.coerceIn(1024, rustSliderMaxMb)

    Column(
        modifier = modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp)
    ) {
        Text(
            text = "Ajustes de Mundo, Redstone, Red y Apariencia",
            style = MaterialTheme.typography.titleLarge,
            fontWeight = FontWeight.Bold
        )

        // Bloque A: Reglas del Mundo (server.properties)
        ElevatedCard(
            colors = CardDefaults.elevatedCardColors(
                containerColor = MaterialTheme.colorScheme.surfaceVariant,
                contentColor = MaterialTheme.colorScheme.onSurface
            ),
            shape = RoundedCornerShape(16.dp)
        ) {
            Column(modifier = Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text("Reglas del Mundo (server.properties)", fontWeight = FontWeight.Bold)
                OutlinedTextField(
                    value = srvSeed,
                    onValueChange = { srvSeed = it },
                    label = { Text("Semilla (level-seed)") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth()
                )
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    listOf("overworld" to "Overworld", "flat" to "Plano").forEach { (g, lbl) ->
                        FilterChip(
                            selected = srvGenerator == g,
                            onClick = { srvGenerator = g },
                            label = { Text(lbl) }
                        )
                    }
                }
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    listOf("survival", "creative", "adventure", "spectator").forEach { gm ->
                        FilterChip(
                            selected = srvGamemode == gm,
                            onClick = { srvGamemode = gm },
                            label = { Text(gm.replaceFirstChar { it.uppercase() }, fontSize = 11.sp) }
                        )
                    }
                }
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    listOf(0 to "Pacífico", 1 to "Fácil", 2 to "Normal", 3 to "Difícil").forEach { (d, lbl) ->
                        FilterChip(
                            selected = srvDifficulty == d,
                            onClick = { srvDifficulty = d },
                            label = { Text(lbl, fontSize = 11.sp) }
                        )
                    }
                }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    OutlinedTextField(
                        value = srvMaxPlayers,
                        onValueChange = { srvMaxPlayers = it.filter { c -> c.isDigit() }.take(3) },
                        label = { Text("Máx. jugadores") },
                        singleLine = true,
                        modifier = Modifier.weight(1f)
                    )
                    Column(modifier = Modifier.weight(1f)) {
                        Text("Visión: $srvViewDist chunks", fontSize = 12.sp)
                        Slider(
                            value = srvViewDist.toFloat(),
                            onValueChange = { srvViewDist = it.toInt().coerceIn(2, 16) },
                            valueRange = 2f..16f
                        )
                    }
                }
                SettingSwitch(
                    label = "Autenticación Xbox Live (online-mode)",
                    checked = srvOnlineMode,
                    helpTitle = "Online Mode (XBL)",
                    helpText = "Exige firma criptográfica ES384 de Mojang/Xbox Live para entrar al servidor. Desactívalo solo para LAN local sin cuenta."
                ) { srvOnlineMode = it }
                SettingSwitch("Allowlist / Whitelist activa", srvAllowList) { srvAllowList = it }

                HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
                Text("Paridad Redstone 26.60 y Hardware", fontWeight = FontWeight.SemiBold)
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    listOf("bedrock" to "Bedrock Vanilla", "java" to "Java Técnico").forEach { (p, lbl) ->
                        FilterChip(
                            selected = srvRedstoneParity == p,
                            onClick = { srvRedstoneParity = p },
                            label = { Text(lbl, fontSize = 12.sp) }
                        )
                    }
                    HelpTooltipIcon(
                        title = "Paridad Redstone",
                        explanation = "Bedrock Vanilla usa actualización en 2 fases + Movable Block Entities. Java Técnico prioriza pulso 1-tick (spit) y orden determinista."
                    )
                }
                Text("Presupuesto Redstone/tick: $srvRedstoneBudget (128..2048)", fontSize = 12.sp, fontFamily = FontFamily.Monospace)
                Slider(
                    value = srvRedstoneBudget.toFloat(),
                    onValueChange = { srvRedstoneBudget = ((it.toInt() / 64) * 64).coerceIn(128, 2048) },
                    valueRange = 128f..2048f
                )
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    HardwareTierOption.entries.forEach { tier ->
                        FilterChip(
                            selected = selectedHwTier == tier,
                            onClick = {
                                selectedHwTier = tier
                                val ramMb = hardwareReport?.ramTotalMb ?: config.rustMaxRamMb
                                scope.launch(Dispatchers.IO) {
                                    RustCoreBridge.setHardwareTierSafe(tier.id, ramMb)
                                }
                            },
                            label = { Text(tier.id, fontSize = 11.sp) }
                        )
                    }
                    HelpTooltipIcon(
                        title = "Hardware Tier / Páginas 16 KB",
                        explanation = "Ajusta la caché de chunks, distancia máxima de simulación y cuota de mobs según la RAM y CPU del teléfono."
                    )
                }
                Button(onClick = { persistServerProperties() }, modifier = Modifier.fillMaxWidth()) {
                    Text("Guardar server.properties en Rust")
                }
                if (propsStatus.isNotEmpty()) {
                    Text(propsStatus, fontSize = 11.sp, color = MaterialTheme.colorScheme.primary)
                }
            }
        }

        ElevatedCard(
            colors = CardDefaults.elevatedCardColors(
                containerColor = MaterialTheme.colorScheme.surfaceVariant,
                contentColor = MaterialTheme.colorScheme.onSurface
            ),
            shape = RoundedCornerShape(16.dp)
        ) {
            Column(modifier = Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text("Servidor y Red Local/WAN", fontWeight = FontWeight.Bold)
                OutlinedTextField(
                    value = config.serverName,
                    onValueChange = { onUpdateConfig(config.copy(serverName = it)) },
                    label = { Text("Nombre del servidor") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth()
                )
                var portInput by remember(config.bedrockPort) { mutableStateOf(config.bedrockPort.toString()) }
                LaunchedEffect(config.bedrockPort) {
                    if (portInput != config.bedrockPort.toString()) {
                        portInput = config.bedrockPort.toString()
                    }
                }
                OutlinedTextField(
                    value = portInput,
                    enabled = !isRunning,
                    onValueChange = { raw ->
                        val digits = raw.filter { it.isDigit() }.take(5)
                        portInput = digits
                        val parsed = digits.toIntOrNull()
                        if (parsed != null && parsed in 1024..65535) {
                            onUpdateConfig(config.copy(bedrockPort = parsed))
                        }
                    },
                    label = { Text("Puerto UDP Bedrock (19132 / 19133 / 25566)") },
                    supportingText = {
                        Text(
                            if (isRunning) {
                                "Servidor activo: detén el servidor para modificar puerto, RAM o Threads."
                            } else {
                                "Si tu ROM bloquea el 19132, prueba 19133 o 25566 y reinicia el servidor."
                            }
                        )
                    },
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth()
                )
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp)
                ) {
                    listOf(19132, 19133, 25566).forEach { presetPort ->
                        FilterChip(
                            selected = config.bedrockPort == presetPort,
                            enabled = !isRunning,
                            onClick = {
                                portInput = presetPort.toString()
                                onUpdateConfig(config.copy(bedrockPort = presetPort))
                            },
                            label = {
                                Text(
                                    text = if (presetPort == 19132) "19132 (Std)" else presetPort.toString(),
                                    fontFamily = FontFamily.Monospace,
                                    fontSize = 11.sp
                                )
                            }
                        )
                    }
                }
                var javaPortInput by remember(config.javaPort) { mutableStateOf(config.javaPort.toString()) }
                LaunchedEffect(config.javaPort) {
                    if (javaPortInput != config.javaPort.toString()) {
                        javaPortInput = config.javaPort.toString()
                    }
                }
                OutlinedTextField(
                    value = javaPortInput,
                    enabled = !isRunning,
                    onValueChange = { raw ->
                        val digits = raw.filter { it.isDigit() }.take(5)
                        javaPortInput = digits
                        val parsed = digits.toIntOrNull()
                        if (parsed != null && parsed in 1024..65535) {
                            onUpdateConfig(config.copy(javaPort = parsed))
                        }
                    },
                    label = { Text("Puerto TCP Java (25565)") },
                    supportingText = {
                        Text(
                            if (isRunning) {
                                "Servidor activo: detén el servidor para modificar el puerto TCP Java."
                            } else {
                                "Usado por el carril Java Edition y la base del carril Híbrido."
                            }
                        )
                    },
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth()
                )
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp)
                ) {
                    listOf(25565, 25566, 25575).forEach { presetJavaPort ->
                        FilterChip(
                            selected = config.javaPort == presetJavaPort,
                            enabled = !isRunning,
                            onClick = {
                                javaPortInput = presetJavaPort.toString()
                                onUpdateConfig(config.copy(javaPort = presetJavaPort))
                            },
                            label = {
                                Text(
                                    text = if (presetJavaPort == 25565) "25565 (Std)" else presetJavaPort.toString(),
                                    fontFamily = FontFamily.Monospace,
                                    fontSize = 11.sp
                                )
                            }
                        )
                    }
                }
                SettingSwitch(
                    "Fast-Path Local (<1 ms en 127.0.0.1/LAN)",
                    config.localFastPath,
                    helpTitle = "Fast-Path Local",
                    helpText = "Elimina el jitter artificial en localhost y red LAN para latencia mínima."
                ) {
                    onUpdateConfig(config.copy(localFastPath = it))
                }
                SettingSwitch("TCP_NODELAY + IP_TOS baja latencia", config.tcpNoDelay) {
                    onUpdateConfig(config.copy(tcpNoDelay = it, ipTosLowDelay = it))
                }
                SettingSwitch("Anuncio mDNS LAN (_minecraft._udp)", config.enableMdns) {
                    onUpdateConfig(config.copy(enableMdns = it))
                }
                SettingSwitch(
                    "Apertura automática UPnP IGD en Wi-Fi",
                    config.enableUpnp,
                    helpTitle = "UPnP IGD",
                    helpText = "Intenta mapear el puerto UDP automáticamente en routers compatibles. Si estás en CGNAT usa el Túnel Mesh o Relay NM2."
                ) {
                    onUpdateConfig(config.copy(enableUpnp = it))
                }
                SettingSwitch("Dual-Stack IPv4 + IPv6", config.dualStackIpv6) {
                    onUpdateConfig(config.copy(dualStackIpv6 = it))
                }
            }
        }

        ElevatedCard(
            colors = CardDefaults.elevatedCardColors(
                containerColor = MaterialTheme.colorScheme.surfaceVariant,
                contentColor = MaterialTheme.colorScheme.onSurface
            ),
            shape = RoundedCornerShape(16.dp)
        ) {
            Column(modifier = Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text("Memoria RAM (JVM ARM64 vs Rust Nativo)", fontWeight = FontWeight.Bold)
                Text(
                    "RAM Física: $totalRamGb GB totales ($totalRamMb MB) · Límite Dalvik (getLargeMemoryClass): $jvmSliderMaxMb MB",
                    fontFamily = FontFamily.Monospace,
                    fontSize = 12.sp,
                    color = MaterialTheme.colorScheme.primary
                )
                Text(
                    "La JVM (Java) tiene un límite estricto impuesto por Android (Dalvik/ART) y no puede superar getLargeMemoryClass() ($jvmSliderMaxMb MB) sin riesgo de cierre. El motor Rust (Bedrock Nativo) corre fuera de Dalvik y puede usar hasta el 85% de tu RAM física ($rustSliderMaxMb MB).",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant
                )

                HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)

                Text(
                    "JVM Java / Híbrido — Xms $effectiveJvmXms MB · Xmx $effectiveJvmXmx MB (máx. estricto $jvmSliderMaxMb MB)",
                    fontFamily = FontFamily.Monospace,
                    fontSize = 12.sp
                )
                Slider(
                    value = effectiveJvmXmx.toFloat(),
                    enabled = !isRunning,
                    onValueChange = {
                        val nextXmx = ((it.toInt() / 64) * 64).coerceIn(jvmSliderMinMb, jvmSliderMaxMb)
                        val nextXms = config.jvmXmsMb.coerceAtMost(nextXmx)
                        com.bedrockdroid.rs.model.LogBuffer.applyJvmMemoryBudget(nextXmx)
                        onUpdateConfig(config.copy(jvmXmxMb = nextXmx, jvmXmsMb = nextXms))
                    },
                    valueRange = jvmSliderMinMb.toFloat()..jvmSliderMaxMb.toFloat()
                )

                val rustGbText = String.format(java.util.Locale.US, "%.1f", effectiveRustRamMb / 1024.0)
                val rustMaxGbText = String.format(java.util.Locale.US, "%.1f", rustSliderMaxMb / 1024.0)
                Text(
                    "Motor Rust (Bedrock Nativo) — Límite $effectiveRustRamMb MB (~$rustGbText GB · máx. 85% = $rustMaxGbText GB)",
                    fontFamily = FontFamily.Monospace,
                    fontSize = 12.sp
                )
                Slider(
                    value = effectiveRustRamMb.toFloat(),
                    enabled = !isRunning,
                    onValueChange = {
                        val nextRustMb = ((it.toInt() / 512) * 512).coerceIn(1024, rustSliderMaxMb)
                        onUpdateConfig(config.copy(rustMaxRamMb = nextRustMb))
                    },
                    valueRange = 1024f..rustSliderMaxMb.toFloat()
                )

                Text(
                    "Blocking Threads Rust (Tokio) — ${config.rustBlockingThreads} hilos (bloqueado en ejecución)",
                    fontFamily = FontFamily.Monospace,
                    fontSize = 12.sp
                )
                Slider(
                    value = config.rustBlockingThreads.coerceIn(2, 32).toFloat(),
                    enabled = !isRunning,
                    onValueChange = {
                        onUpdateConfig(config.copy(rustBlockingThreads = it.toInt().coerceIn(2, 32)))
                    },
                    valueRange = 2f..32f
                )

                SettingSwitch("Aceptar EULA automáticamente", config.eulaAccepted) {
                    onUpdateConfig(config.copy(eulaAccepted = it))
                }
                SettingSwitch("Afinidad de núcleos Snapdragon (Perf/Prime)", config.snapdragonPinning) {
                    onUpdateConfig(config.copy(snapdragonPinning = it))
                }
                SettingSwitch("Prioridad I/O de chunks (ioprio BE)", config.ioPriorityBe) {
                    onUpdateConfig(config.copy(ioPriorityBe = it))
                }
            }
        }

        // Bloque C2: Seguridad (opcional en Release, bypass automático en Debug)
        ElevatedCard(
            colors = CardDefaults.elevatedCardColors(
                containerColor = MaterialTheme.colorScheme.surfaceVariant,
                contentColor = MaterialTheme.colorScheme.onSurface
            ),
            shape = RoundedCornerShape(16.dp)
        ) {
            var biometricLockEnabled by remember { mutableStateOf(BiometricAuthManager.isLockEnabled(context)) }
            var biometricStatusMsg by remember { mutableStateOf("") }
            Column(modifier = Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text("Seguridad", fontWeight = FontWeight.Bold)
                SettingSwitch(
                    label = "Bloqueo con huella/PIN",
                    checked = biometricLockEnabled,
                    helpTitle = "Bloqueo biométrico / PIN (Opcional)",
                    helpText = "Apagado por defecto para acceso directo. En Release protege el inicio y acciones críticas con huella, rostro o PIN del sistema. En Debug se omite automáticamente para pruebas y bots QA."
                ) { next ->
                    if (!next) {
                        BiometricAuthManager.setLockEnabled(context, false)
                        biometricLockEnabled = false
                        biometricStatusMsg = "Bloqueo desactivado (acceso directo)."
                    } else if (BuildConfig.DEBUG) {
                        BiometricAuthManager.setLockEnabled(context, true)
                        biometricLockEnabled = true
                        biometricStatusMsg = "Guardado (en compilación Debug el bypass automático sigue activo para QA/bots)."
                    } else {
                        val act = context as? FragmentActivity
                        if (act == null || !BiometricAuthManager.isDeviceSecured(context)) {
                            biometricStatusMsg = "Configura primero un PIN, patrón o huella en Ajustes del teléfono."
                        } else {
                            BiometricAuthManager.requireAuth(
                                activity = act,
                                title = "Activar bloqueo con huella/PIN",
                                subtitle = "Confirma tu identidad para activar la protección",
                                forcePrompt = true,
                                onSuccess = {
                                    BiometricAuthManager.setLockEnabled(context, true)
                                    biometricLockEnabled = true
                                    biometricStatusMsg = "Bloqueo con huella/PIN activado."
                                },
                                onError = { err ->
                                    biometricStatusMsg = "No se activó: $err"
                                }
                            )
                        }
                    }
                }
                if (biometricStatusMsg.isNotEmpty()) {
                    Text(biometricStatusMsg, fontSize = 11.sp, color = MaterialTheme.colorScheme.primary)
                }
            }
        }

        // Bloque D: Apariencia Humana y Accesibilidad
        ElevatedCard(
            colors = CardDefaults.elevatedCardColors(
                containerColor = MaterialTheme.colorScheme.surfaceVariant,
                contentColor = MaterialTheme.colorScheme.onSurface
            ),
            shape = RoundedCornerShape(16.dp)
        ) {
            Column(modifier = Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text("Apariencia y Navegación Humana", fontWeight = FontWeight.Bold)
                SettingSwitch(
                    label = "Modo Oscuro OLED Negro Puro (#000000)",
                    checked = oledMode,
                    helpTitle = "Modo OLED",
                    helpText = "Combina cualquier tema Minecraft con fondo negro puro para ahorrar batería en pantallas AMOLED."
                ) { onToggleOledMode(it) }
                SettingSwitch(
                    label = "Barra inferior: Solo Iconos (compacta)",
                    checked = navIconsOnly
                ) { onToggleNavIconsOnly(it) }
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Text("Tema: ${selectedTheme.label}", fontSize = 13.sp, fontWeight = FontWeight.Medium)
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        MinecraftThemeKind.entries.forEach { kind ->
                            val isSel = kind == selectedTheme
                            Box(
                                modifier = Modifier
                                    .size(26.dp)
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
        }
    }
}

@Composable
private fun SettingSwitch(
    label: String,
    checked: Boolean,
    helpTitle: String? = null,
    helpText: String? = null,
    onChange: (Boolean) -> Unit
) {
    Row(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically
    ) {
        Row(
            modifier = Modifier.weight(1f).padding(end = 12.dp),
            verticalAlignment = Alignment.CenterVertically
        ) {
            Text(label, fontSize = 14.sp, modifier = Modifier.weight(1f, fill = false))
            if (helpTitle != null && helpText != null) {
                Spacer(Modifier.width(4.dp))
                HelpTooltipIcon(title = helpTitle, explanation = helpText)
            }
        }
        Switch(checked = checked, onCheckedChange = onChange)
    }
}
