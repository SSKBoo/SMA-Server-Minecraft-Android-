package com.bedrockdroid.rs

import android.Manifest
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.PowerManager
import android.provider.Settings
import androidx.core.app.ActivityCompat
import androidx.fragment.app.FragmentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.AccountCircle
import androidx.compose.material.icons.filled.Build
import androidx.compose.material.icons.filled.CheckCircle
import androidx.compose.material.icons.filled.History
import androidx.compose.material.icons.filled.Home
import androidx.compose.material.icons.filled.Person
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Public
import androidx.compose.material.icons.filled.Science
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material.icons.filled.Stop
import androidx.compose.material.icons.filled.Info
import androidx.compose.material.icons.filled.Warning
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.ContextCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsControllerCompat
import com.bedrockdroid.rs.crash.CrashHandler
import com.bedrockdroid.rs.engine.EngineLaunchPlanner
import com.bedrockdroid.rs.model.EngineLane
import com.bedrockdroid.rs.model.HardwareScanReport
import com.bedrockdroid.rs.model.HardwareTierQuota
import com.bedrockdroid.rs.model.LauncherPrefs
import com.bedrockdroid.rs.model.LauncherStartupUiState
import com.bedrockdroid.rs.model.LogBuffer
import com.bedrockdroid.rs.model.LogLevel
import com.bedrockdroid.rs.model.NetworkProbeReport
import com.bedrockdroid.rs.model.ServerRuntimeState
import com.bedrockdroid.rs.nativebridge.RustCoreBridge
import com.bedrockdroid.rs.security.BiometricAuthManager
import com.bedrockdroid.rs.security.SecureKeyStore
import com.bedrockdroid.rs.service.ServerForegroundService
import com.bedrockdroid.rs.ui.BedrockDroidTheme
import com.bedrockdroid.rs.ui.ConsoleScreen
import com.bedrockdroid.rs.ui.CrashScreen
import com.bedrockdroid.rs.ui.EnginesScreen
import com.bedrockdroid.rs.ui.ExperimentalLabScreen
import com.bedrockdroid.rs.ui.PanelScreen
import com.bedrockdroid.rs.ui.SettingsScreen
import com.bedrockdroid.rs.ui.SurvivalNetworkScreen
import com.bedrockdroid.rs.ui.WorldsAdminScreen
import com.bedrockdroid.rs.ui.theme.MinecraftThemeKind
import com.bedrockdroid.rs.ui.theme.MinecraftThemePrefs
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File

private enum class AppTab(val label: String) {
    CONSOLE("Consola"),
    PANEL("Panel"),
    WORLDS("Mundos"),
    LAB("Lab"),
    ENGINES("Motores"),
    SURVIVAL("24/7 y Red"),
    SETTINGS("Ajustes"),
    CRASH("Crash")
}

class MainActivity : FragmentActivity() {
    private var lastBackgroundAtMs: Long = 0L
    private var appUnlockedState = mutableStateOf(false)

    override fun onStop() {
        super.onStop()
        lastBackgroundAtMs = System.currentTimeMillis()
    }

    override fun onStart() {
        super.onStart()
        if (lastBackgroundAtMs > 0L && (System.currentTimeMillis() - lastBackgroundAtMs) > 60_000L) {
            if (BiometricAuthManager.isAuthRequired(this)) {
                appUnlockedState.value = false
            }
        }
    }

    override fun onTrimMemory(level: Int) {
        super.onTrimMemory(level)
        if (level >= TRIM_MEMORY_UI_HIDDEN) {
            LogBuffer.clear()
        }
    }

    @OptIn(ExperimentalMaterial3Api::class)
    override fun onCreate(savedInstanceState: Bundle?) {
        try {
            super.onCreate(savedInstanceState)
            runCatching {
                WindowCompat.setDecorFitsSystemWindows(window, false)
                WindowInsetsControllerCompat(window, window.decorView).apply {
                    isAppearanceLightStatusBars = false
                    isAppearanceLightNavigationBars = false
                }
            }
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                if (ContextCompat.checkSelfPermission(this, Manifest.permission.POST_NOTIFICATIONS) !=
                    PackageManager.PERMISSION_GRANTED
                ) {
                    ActivityCompat.requestPermissions(
                        this,
                        arrayOf(Manifest.permission.POST_NOTIFICATIONS),
                        1001
                    )
                }
            }
            runCatching {
                val pm = getSystemService(Context.POWER_SERVICE) as? PowerManager
                if (pm != null && !pm.isIgnoringBatteryOptimizations(packageName)) {
                    startActivity(
                        Intent(
                            Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS,
                            Uri.parse("package:$packageName")
                        )
                    )
                }
            }

            // B-07: arrancar ya desbloqueado si no hay bloqueo configurado (evita el parpadeo
            // de "BedrockDroid protegido" durante un frame).
            appUnlockedState.value = !BiometricAuthManager.isAuthRequired(this)

            setContent {
                var selectedTheme by remember {
                    mutableStateOf(MinecraftThemePrefs.load(this@MainActivity))
                }
                var oledMode by remember {
                    mutableStateOf(MinecraftThemePrefs.loadOledMode(this@MainActivity))
                }
                var navIconsOnly by remember {
                    mutableStateOf(MinecraftThemePrefs.loadNavIconsOnly(this@MainActivity))
                }
                var showChangelogDialog by remember { mutableStateOf(false) }
                BedrockDroidTheme(themeKind = selectedTheme, oledMode = oledMode) {
                    var unlocked by appUnlockedState
                    var lockMessage by remember { mutableStateOf("") }
                    var meshKeyLoaded by remember { mutableStateOf(false) }
                    var keyLoadFailed by remember { mutableStateOf(false) }
                    val onAuthSuccess: () -> Unit = {
                        unlocked = true
                        lockMessage = ""
                        keyLoadFailed = false
                    }
                    // B-07: con unlocked inicial en true (sin bloqueo o Debug) el exito de auth
                    // ya no se dispara; la llave Mesh se carga una sola vez aqui.
                    LaunchedEffect(unlocked) {
                        if (unlocked && !meshKeyLoaded) {
                            try {
                                val meshSecret = SecureKeyStore.loadOrCreateSecretKey(this@MainActivity)
                                RustCoreBridge.setMeshSecretKeySafe(meshSecret)
                                meshKeyLoaded = true
                                lockMessage = ""
                            } catch (t: Throwable) {
                                keyLoadFailed = true
                                unlocked = false
                                lockMessage =
                                    "Error cargando llave segura: ${t.message ?: t.javaClass.simpleName}"
                            }
                        }
                    }
                    LaunchedEffect(unlocked, keyLoadFailed) {
                        if (!unlocked && !keyLoadFailed) {
                            BiometricAuthManager.requireAuth(
                                activity = this@MainActivity,
                                title = "BedrockDroid bloqueado",
                                subtitle = "Usa huella, rostro o PIN del dispositivo",
                                onSuccess = onAuthSuccess,
                                onError = { msg -> lockMessage = msg }
                            )
                        }
                    }
                    if (!unlocked) {
                        Surface(modifier = Modifier.fillMaxSize()) {
                            Column(
                                modifier = Modifier.fillMaxSize().padding(24.dp),
                                verticalArrangement = Arrangement.Center,
                                horizontalAlignment = androidx.compose.ui.Alignment.CenterHorizontally
                            ) {
                                Text("BedrockDroid protegido", fontWeight = FontWeight.Bold)
                                Spacer(modifier = Modifier.height(12.dp))
                                if (lockMessage.isNotEmpty()) {
                                    Text(lockMessage, color = MaterialTheme.colorScheme.error)
                                    Spacer(modifier = Modifier.height(12.dp))
                                }
                                Button(onClick = {
                                    BiometricAuthManager.requireAuth(
                                        activity = this@MainActivity,
                                        title = "BedrockDroid bloqueado",
                                        subtitle = "Usa huella, rostro o PIN del dispositivo",
                                        onSuccess = onAuthSuccess,
                                        onError = { msg -> lockMessage = msg }
                                    )
                                }) { Text("Desbloquear") }
                                if (!BiometricAuthManager.isDeviceSecured(this@MainActivity)) {
                                    Spacer(modifier = Modifier.height(8.dp))
                                    OutlinedButton(onClick = {
                                        runCatching { startActivity(Intent(Settings.ACTION_SECURITY_SETTINGS)) }
                                    }) { Text("Configurar bloqueo del sistema") }
                                }
                            }
                        }
                        return@BedrockDroidTheme
                    }
                    val scope = rememberCoroutineScope()
                    var currentTab by remember { mutableStateOf(AppTab.PANEL) }
                    var showUserHubSheet by remember { mutableStateOf(false) }
                    var config by remember {
                        mutableStateOf(
                            try {
                                LauncherPrefs.load(this@MainActivity)
                            } catch (oom: OutOfMemoryError) {
                                CrashHandler.logCriticalThrowable(this@MainActivity, "MainActivity.loadPrefs", oom)
                                LauncherPrefs.defaultConfig()
                            } catch (_: Throwable) {
                                LauncherPrefs.defaultConfig()
                            }
                        )
                    }
                    val isRunning by ServerRuntimeState.isRunning.collectAsState()
                    val logs by ServerRuntimeState.logs.collectAsState()
                    val hardwareReport by ServerRuntimeState.hardwareReport.collectAsState()
                    val networkReport by ServerRuntimeState.networkReport.collectAsState()
                    val hasPendingCrash by CrashHandler.hasPendingCrash.collectAsState()
                    var latestCrashFile by remember { mutableStateOf<File?>(null) }
                    var latestCrashText by remember { mutableStateOf<String?>(null) }

                    var startupUiState by remember {
                        mutableStateOf(
                            LauncherStartupUiState(
                                isBlockingSplash = false,
                                isHydratingBackground = true,
                                quota = HardwareTierQuota.ECO
                            )
                        )
                    }
                    LaunchedEffect(Unit) {
                        try {
                            CrashHandler.refreshState(this@MainActivity)
                            val found = withContext(Dispatchers.IO) {
                                val file = LogBuffer.readLatestCrashReport(this@MainActivity)
                                val text = file?.let { runCatching { it.readText().take(4096) }.getOrNull() }
                                file to text
                            }
                            val (crashFile, crashBody) = found
                            latestCrashFile = crashFile
                            latestCrashText = crashBody
                            if (crashFile != null && crashBody != null) {
                                LogBuffer.appendLevel(
                                    LogLevel.ERROR,
                                    "CrashRecovery",
                                    "Crash previo registrado en ${crashFile.name}:\n${crashBody.take(1500)}"
                                )
                            }

                            // Escaneo inicial de hardware y red en segundo plano para actualizar StatusCard al instante
                            withContext(Dispatchers.IO) {
                                runCatching { EngineLaunchPlanner.scanDeviceHardware(this@MainActivity) }
                                runCatching { EngineLaunchPlanner.probeNetwork(config) }
                            }
                            startupUiState = startupUiState.copy(isHydratingBackground = false)
                        } catch (oom: OutOfMemoryError) {
                            CrashHandler.logCriticalThrowable(this@MainActivity, "MainActivity.LaunchedEffect", oom)
                        } catch (t: Throwable) {
                            CrashHandler.logCriticalThrowable(this@MainActivity, "MainActivity.LaunchedEffect", t)
                        }
                    }

                    val updateConfig: (com.bedrockdroid.rs.model.AndroidLauncherConfig) -> Unit = { next ->
                        try {
                            val locksRuntimeConfig = next.activeLane != config.activeLane ||
                                next.rustMaxRamMb != config.rustMaxRamMb ||
                                next.rustBlockingThreads != config.rustBlockingThreads ||
                                next.jvmXmxMb != config.jvmXmxMb ||
                                next.jvmXmsMb != config.jvmXmsMb ||
                                next.bedrockPort != config.bedrockPort
                            if (isRunning && locksRuntimeConfig) {
                                android.widget.Toast.makeText(
                                    this@MainActivity,
                                    "Detén el servidor antes de cambiar de perfil, RAM o Threads",
                                    android.widget.Toast.LENGTH_SHORT
                                ).show()
                            } else {
                                config = next
                                runCatching { LauncherPrefs.save(this@MainActivity, next) }
                            }
                        } catch (oom: OutOfMemoryError) {
                            CrashHandler.logCriticalThrowable(this@MainActivity, "MainActivity.updateConfig", oom)
                        } catch (t: Throwable) {
                            CrashHandler.logCriticalThrowable(this@MainActivity, "MainActivity.updateConfig", t)
                        }
                    }

                    Scaffold(
                        containerColor = MaterialTheme.colorScheme.background,
                        topBar = {
                            val subScreenTitle = when (currentTab) {
                                AppTab.LAB -> "Lab Experimental"
                                AppTab.ENGINES -> "Motores (3 Carriles)"
                                AppTab.SURVIVAL -> "24/7 y Red"
                                AppTab.CRASH -> "Registro de Crash"
                                else -> "BedrockDroid RS · ARM64"
                            }
                            val isSubScreen = currentTab in listOf(
                                AppTab.LAB, AppTab.ENGINES, AppTab.SURVIVAL, AppTab.CRASH
                            )
                            TopAppBar(
                                title = {
                                    Text(
                                        subScreenTitle,
                                        fontWeight = FontWeight.Bold
                                    )
                                },
                                navigationIcon = {
                                    if (isSubScreen) {
                                        IconButton(onClick = { currentTab = AppTab.PANEL }) {
                                            Icon(
                                                imageVector = Icons.AutoMirrored.Filled.ArrowBack,
                                                contentDescription = "Volver al Panel"
                                            )
                                        }
                                    }
                                },
                                actions = {
                                    IconButton(onClick = { showUserHubSheet = true }) {
                                        BadgedBox(
                                            badge = {
                                                if (hasPendingCrash) {
                                                    Badge(containerColor = Color(0xFFDC2626))
                                                }
                                            }
                                        ) {
                                            Icon(
                                                imageVector = Icons.Default.AccountCircle,
                                                contentDescription = "Usuario y Herramientas"
                                            )
                                        }
                                    }
                                },
                                colors = TopAppBarDefaults.topAppBarColors(
                                    containerColor = MaterialTheme.colorScheme.surface,
                                    titleContentColor = MaterialTheme.colorScheme.onSurface
                                )
                            )
                        },
                        bottomBar = {
                            NavigationBar(containerColor = MaterialTheme.colorScheme.surface) {
                                val navLabel: (String) -> (@Composable () -> Unit)? = { text ->
                                    if (navIconsOnly) null else ({ Text(text) })
                                }
                                NavigationBarItem(
                                    selected = currentTab == AppTab.PANEL,
                                    onClick = { currentTab = AppTab.PANEL },
                                    icon = { Icon(Icons.Default.Info, contentDescription = "Panel") },
                                    label = navLabel("Panel"),
                                    alwaysShowLabel = !navIconsOnly
                                )
                                NavigationBarItem(
                                    selected = currentTab == AppTab.CONSOLE,
                                    onClick = { currentTab = AppTab.CONSOLE },
                                    icon = { Icon(Icons.Default.Home, contentDescription = "Consola") },
                                    label = navLabel("Consola"),
                                    alwaysShowLabel = !navIconsOnly
                                )
                                NavigationBarItem(
                                    selected = currentTab == AppTab.WORLDS,
                                    onClick = { currentTab = AppTab.WORLDS },
                                    icon = { Icon(Icons.Default.Public, contentDescription = "Mundos") },
                                    label = navLabel("Mundos"),
                                    alwaysShowLabel = !navIconsOnly
                                )
                                NavigationBarItem(
                                    selected = currentTab == AppTab.SETTINGS,
                                    onClick = { currentTab = AppTab.SETTINGS },
                                    icon = { Icon(Icons.Default.Settings, contentDescription = "Ajustes") },
                                    label = navLabel("Ajustes"),
                                    alwaysShowLabel = !navIconsOnly
                                )
                            }
                        }
                    ) { innerPadding ->
                        val contentModifier = Modifier
                            .padding(innerPadding)
                            .consumeWindowInsets(innerPadding)
                            .imePadding()
                        when (currentTab) {
                            AppTab.PANEL -> PanelScreen(
                                selectedTheme = selectedTheme,
                                onSelectTheme = { k ->
                                    selectedTheme = k
                                    MinecraftThemePrefs.save(this@MainActivity, k)
                                },
                                config = config,
                                isRunning = isRunning,
                                onUpdateConfig = updateConfig,
                                onStartOrStop = {
                                    runCatching {
                                        if (isRunning) {
                                            stopService(Intent(this@MainActivity, ServerForegroundService::class.java))
                                        } else {
                                            ContextCompat.startForegroundService(
                                                this@MainActivity,
                                                Intent(this@MainActivity, ServerForegroundService::class.java)
                                            )
                                        }
                                    }.onFailure { t ->
                                        CrashHandler.logCriticalThrowable(this@MainActivity, "Panel.onStartOrStop", t)
                                    }
                                },
                                modifier = contentModifier
                            )
                            AppTab.WORLDS -> WorldsAdminScreen(
                                config = config,
                                hardwareReport = hardwareReport,
                                modifier = contentModifier
                            )
                            AppTab.LAB -> ExperimentalLabScreen(
                                hardwareReport = hardwareReport,
                                modifier = contentModifier
                            )
                            AppTab.CONSOLE -> ConsoleScreen(
                                config = config,
                                isRunning = isRunning,
                                logs = logs,
                                hardwareReport = hardwareReport,
                                networkReport = networkReport,
                                onSelectLane = { lane -> updateConfig(config.copy(activeLane = lane)) },
                                onUpdateConfig = updateConfig,
                                onStartOrStop = {
                                    try {
                                        if (isRunning) {
                                            stopService(Intent(this@MainActivity, ServerForegroundService::class.java))
                                        } else {
                                            ContextCompat.startForegroundService(
                                                this@MainActivity,
                                                Intent(this@MainActivity, ServerForegroundService::class.java)
                                            )
                                        }
                                    } catch (oom: OutOfMemoryError) {
                                        CrashHandler.logCriticalThrowable(this@MainActivity, "MainActivity.onStartOrStop", oom)
                                    } catch (t: Throwable) {
                                        CrashHandler.logCriticalThrowable(this@MainActivity, "MainActivity.onStartOrStop", t)
                                    }
                                },
                                onRunCommand = { cmd ->
                                    scope.launch {
                                        try {
                                            withContext(Dispatchers.IO) {
                                                EngineLaunchPlanner.executeCliCommand(
                                                    this@MainActivity,
                                                    cmd,
                                                    config
                                                ) { next ->
                                                    scope.launch(Dispatchers.Main) {
                                                        updateConfig(next)
                                                    }
                                                }
                                            }
                                        } catch (oom: OutOfMemoryError) {
                                            CrashHandler.logCriticalThrowable(this@MainActivity, "MainActivity.onRunCommand", oom)
                                        } catch (t: Throwable) {
                                            CrashHandler.logCriticalThrowable(this@MainActivity, "MainActivity.onRunCommand", t)
                                        }
                                    }
                                },
                                onClearLogs = {
                                    try {
                                        ServerRuntimeState.clearLogs()
                                        LogBuffer.clearStreamLogFile(this@MainActivity)
                                    } catch (oom: OutOfMemoryError) {
                                        CrashHandler.logCriticalThrowable(this@MainActivity, "MainActivity.onClearLogs", oom)
                                    } catch (t: Throwable) {
                                        CrashHandler.logCriticalThrowable(this@MainActivity, "MainActivity.onClearLogs", t)
                                    }
                                },
                                latestCrashFileName = latestCrashFile?.name,
                                latestCrashText = latestCrashText,
                                onShareCrash = {
                                    try {
                                        latestCrashFile?.let { file ->
                                            LogBuffer.shareFileWithChooser(
                                                context = this@MainActivity,
                                                file = file,
                                                subject = "BedrockDroid RS Crash Report (${file.name})",
                                                chooserTitle = "Compartir reporte de crash"
                                            )
                                        }
                                    } catch (oom: OutOfMemoryError) {
                                        CrashHandler.logCriticalThrowable(this@MainActivity, "MainActivity.onShareCrash", oom)
                                    } catch (t: Throwable) {
                                        CrashHandler.logCriticalThrowable(this@MainActivity, "MainActivity.onShareCrash", t)
                                    }
                                },
                                onDismissCrash = {
                                    try {
                                        latestCrashFile = null
                                        latestCrashText = null
                                        LogBuffer.clearCrashReports(this@MainActivity)
                                    } catch (oom: OutOfMemoryError) {
                                        CrashHandler.logCriticalThrowable(this@MainActivity, "MainActivity.onDismissCrash", oom)
                                    } catch (t: Throwable) {
                                        CrashHandler.logCriticalThrowable(this@MainActivity, "MainActivity.onDismissCrash", t)
                                    }
                                },
                                modifier = contentModifier
                            )

                            AppTab.ENGINES -> EnginesScreen(
                                config = config,
                                onUpdateConfig = updateConfig,
                                modifier = contentModifier
                            )

                            AppTab.SURVIVAL -> SurvivalNetworkScreen(
                                config = config,
                                isRunning = isRunning,
                                hardwareReport = hardwareReport,
                                networkReport = networkReport,
                                onScanComplete = { hw, applyOptimal ->
                                    try {
                                        ServerRuntimeState.updateHardwareReport(hw)
                                        if (applyOptimal) {
                                            updateConfig(
                                                config.copy(
                                                    jvmXmsMb = hw.recommendedXmsMb,
                                                    jvmXmxMb = hw.recommendedXmxMb,
                                                    rustMaxRamMb = hw.recommendedRustRamMb,
                                                    wanMtuBytes = hw.recommendedMtu
                                                )
                                            )
                                        }
                                    } catch (oom: OutOfMemoryError) {
                                        CrashHandler.logCriticalThrowable(this@MainActivity, "MainActivity.onScanComplete", oom)
                                    } catch (t: Throwable) {
                                        CrashHandler.logCriticalThrowable(this@MainActivity, "MainActivity.onScanComplete", t)
                                    }
                                },
                                onConfirmOemRule = { confirmed ->
                                    updateConfig(config.copy(oemAutostartConfirmed = confirmed))
                                    ServerRuntimeState.setOemRuleConfirmed(confirmed)
                                    ServerRuntimeState.refreshChecklist(this@MainActivity)
                                },
                                onNetworkProbeComplete = { ServerRuntimeState.updateNetworkReport(it) },
                                modifier = contentModifier
                            )

                            AppTab.SETTINGS -> SettingsScreen(
                                config = config,
                                isRunning = isRunning,
                                onUpdateConfig = updateConfig,
                                selectedTheme = selectedTheme,
                                onSelectTheme = { k ->
                                    selectedTheme = k
                                    MinecraftThemePrefs.save(this@MainActivity, k)
                                },
                                oledMode = oledMode,
                                onToggleOledMode = { en ->
                                    oledMode = en
                                    MinecraftThemePrefs.saveOledMode(this@MainActivity, en)
                                },
                                navIconsOnly = navIconsOnly,
                                onToggleNavIconsOnly = { icons ->
                                    navIconsOnly = icons
                                    MinecraftThemePrefs.saveNavIconsOnly(this@MainActivity, icons)
                                },
                                modifier = contentModifier
                            )

                            AppTab.CRASH -> CrashScreen(
                                onCrashCleared = {
                                    try {
                                        latestCrashFile = null
                                        latestCrashText = null
                                        LogBuffer.clearCrashReports(this@MainActivity)
                                    } catch (oom: OutOfMemoryError) {
                                        CrashHandler.logCriticalThrowable(this@MainActivity, "MainActivity.onCrashCleared", oom)
                                    } catch (t: Throwable) {
                                        CrashHandler.logCriticalThrowable(this@MainActivity, "MainActivity.onCrashCleared", t)
                                    }
                                },
                                modifier = contentModifier
                            )
                        }
                    }

                    if (showUserHubSheet) {
                        val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
                        fun navigateFromSheet(tab: AppTab) {
                            scope.launch { sheetState.hide() }.invokeOnCompletion {
                                showUserHubSheet = false
                                currentTab = tab
                            }
                        }
                        ModalBottomSheet(
                            onDismissRequest = { showUserHubSheet = false },
                            sheetState = sheetState
                        ) {
                            Column(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .padding(horizontal = 20.dp, vertical = 12.dp),
                                verticalArrangement = Arrangement.spacedBy(12.dp)
                            ) {
                                Row(
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(12.dp)
                                ) {
                                    Surface(
                                        modifier = Modifier.size(52.dp).clip(CircleShape),
                                        color = MaterialTheme.colorScheme.primaryContainer
                                    ) {
                                        Box(contentAlignment = Alignment.Center) {
                                            Icon(
                                                imageVector = Icons.Default.Person,
                                                contentDescription = "Foto de usuario",
                                                modifier = Modifier.size(30.dp),
                                                tint = MaterialTheme.colorScheme.onPrimaryContainer
                                            )
                                        }
                                    }
                                    Column(modifier = Modifier.weight(1f)) {
                                        Text(
                                            text = "Administrador · ${config.serverName}",
                                            fontWeight = FontWeight.Bold,
                                            fontSize = 15.sp
                                        )
                                        Text(
                                            text = "Carril: ${config.activeLane.label} · Puerto: ${config.bedrockPort} · Estado: ${if (isRunning) "Activo" else "Detenido"}",
                                            fontSize = 12.sp,
                                            color = MaterialTheme.colorScheme.onSurfaceVariant
                                        )
                                    }
                                }

                                // Botón rápido Iniciar / Detener servidor
                                Button(
                                    onClick = {
                                        runCatching {
                                            if (isRunning) {
                                                stopService(Intent(this@MainActivity, ServerForegroundService::class.java))
                                            } else {
                                                ContextCompat.startForegroundService(
                                                    this@MainActivity,
                                                    Intent(this@MainActivity, ServerForegroundService::class.java)
                                                )
                                            }
                                        }.onFailure { t ->
                                            CrashHandler.logCriticalThrowable(this@MainActivity, "UserHub.startOrStop", t)
                                        }
                                    },
                                    colors = ButtonDefaults.buttonColors(
                                        containerColor = if (isRunning) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.primary
                                    ),
                                    modifier = Modifier.fillMaxWidth()
                                ) {
                                    Icon(
                                        imageVector = if (isRunning) Icons.Default.Stop else Icons.Default.PlayArrow,
                                        contentDescription = if (isRunning) "Detener" else "Iniciar",
                                        modifier = Modifier.size(18.dp)
                                    )
                                    Spacer(Modifier.width(6.dp))
                                    Text(if (isRunning) "Detener" else "Iniciar")
                                }

                                // Selector rápido de Modo / Carril
                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    horizontalArrangement = Arrangement.spacedBy(8.dp)
                                ) {
                                    EngineLane.entries.forEach { lane ->
                                        val active = config.activeLane == lane
                                        val label = when (lane) {
                                            EngineLane.BEDROCK -> "Bedrock"
                                            EngineLane.JAVA -> "Java"
                                            EngineLane.HYBRID -> "Híbrido"
                                        }
                                        if (active) {
                                            Button(
                                                onClick = { updateConfig(config.copy(activeLane = lane)) },
                                                modifier = Modifier.weight(1f)
                                            ) { Text(label, fontSize = 12.sp, maxLines = 1) }
                                        } else {
                                            OutlinedButton(
                                                enabled = !isRunning,
                                                onClick = { updateConfig(config.copy(activeLane = lane)) },
                                                modifier = Modifier.weight(1f)
                                            ) { Text(label, fontSize = 12.sp, maxLines = 1) }
                                        }
                                    }
                                }

                                // Selector rápido de Tema (5 círculos)
                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    horizontalArrangement = Arrangement.SpaceBetween,
                                    verticalAlignment = Alignment.CenterVertically
                                ) {
                                    Text(
                                        "Tema: ${selectedTheme.label}",
                                        fontSize = 13.sp,
                                        fontWeight = FontWeight.Medium
                                    )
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
                                                        color = if (isSel) MaterialTheme.colorScheme.onSurface else MaterialTheme.colorScheme.outline,
                                                        shape = CircleShape
                                                    )
                                                    .clickable {
                                                        selectedTheme = kind
                                                        MinecraftThemePrefs.save(this@MainActivity, kind)
                                                    }
                                            )
                                        }
                                    }
                                }

                                HorizontalDivider()
                                Text(
                                    text = "Herramientas y Diagnóstico",
                                    fontWeight = FontWeight.SemiBold,
                                    fontSize = 13.sp,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant
                                )
                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    horizontalArrangement = Arrangement.spacedBy(8.dp)
                                ) {
                                    OutlinedButton(
                                        onClick = { navigateFromSheet(AppTab.LAB) },
                                        modifier = Modifier.weight(1f)
                                    ) {
                                        Icon(Icons.Default.Science, contentDescription = null, modifier = Modifier.size(16.dp))
                                        Spacer(Modifier.width(6.dp))
                                        Text("Lab")
                                    }
                                    OutlinedButton(
                                        onClick = { navigateFromSheet(AppTab.ENGINES) },
                                        modifier = Modifier.weight(1f)
                                    ) {
                                        Icon(Icons.Default.Build, contentDescription = null, modifier = Modifier.size(16.dp))
                                        Spacer(Modifier.width(6.dp))
                                        Text("Motores")
                                    }
                                }
                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    horizontalArrangement = Arrangement.spacedBy(8.dp)
                                ) {
                                    OutlinedButton(
                                        onClick = { navigateFromSheet(AppTab.SURVIVAL) },
                                        modifier = Modifier.weight(1f)
                                    ) {
                                        Icon(Icons.Default.CheckCircle, contentDescription = null, modifier = Modifier.size(16.dp))
                                        Spacer(Modifier.width(6.dp))
                                        Text("24/7 y Red")
                                    }
                                    OutlinedButton(
                                        onClick = {
                                            runCatching { CrashHandler.refreshState(this@MainActivity) }
                                            navigateFromSheet(AppTab.CRASH)
                                        },
                                        modifier = Modifier.weight(1f)
                                    ) {
                                        BadgedBox(
                                            badge = {
                                                if (hasPendingCrash) {
                                                    Badge(containerColor = Color(0xFFDC2626))
                                                }
                                            }
                                        ) {
                                            Icon(Icons.Default.Warning, contentDescription = null, modifier = Modifier.size(16.dp))
                                        }
                                        Spacer(Modifier.width(6.dp))
                                        Text("Crash")
                                    }
                                }
                                OutlinedButton(
                                    onClick = { showChangelogDialog = true },
                                    modifier = Modifier.fillMaxWidth()
                                ) {
                                    Icon(Icons.Default.History, contentDescription = null, modifier = Modifier.size(16.dp))
                                    Spacer(Modifier.width(6.dp))
                                    Text("Novedades y Cambios")
                                }
                                Spacer(Modifier.height(12.dp))
                            }
                        }
                    }

                    if (showChangelogDialog) {
                        AlertDialog(
                            onDismissRequest = { showChangelogDialog = false },
                            title = { Text("Novedades (Fases 7-9 · v0.21.1)", fontWeight = FontWeight.Bold) },
                            text = {
                                Text(
                                    text = "• .bdworld.json v2: presets reales (overworld, superflat, amplified, single_biome, void_skyblock), capas NBTX y congelamiento por mundo.\n" +
                                        "• Validación de bloques en blueprints: un typo cae a stone con aviso, nunca a un bloque inválido.\n" +
                                        "• Aviso visible si el JSON de un mundo está corrupto, con recarga al corregirlo.\n" +
                                        "• Endurecimiento anti-DoS: topes de capas, menas, biomas y límites de altura en Overworld/Nether/End.\n" +
                                        "• Spawn seguro dinámico: Superflat aparece a la altura real del terreno (sin caída mortal).\n" +
                                        "• Océanos y ríos reales bajo sea_level también en Amplified.\n" +
                                        "• Seguridad: bloqueo biométrico opcional (bypass solo en Debug) y confirmación explícita en acciones destructivas.\n" +
                                        "• .bdpack: extracción atómica de blueprints y rollback si el paquete falla.\n" +
                                        "• Cliente Mesh: puerto seguro cerca del límite 65535 y notificaciones en Android 13+.",
                                    fontSize = 13.sp
                                )
                            },
                            confirmButton = {
                                TextButton(onClick = { showChangelogDialog = false }) { Text("Cerrar") }
                            }
                        )
                    }
                }
            }
        } catch (oom: OutOfMemoryError) {
            CrashHandler.logCriticalThrowable(this, "MainActivity.onCreate", oom)
        } catch (t: Throwable) {
            CrashHandler.logCriticalThrowable(this, "MainActivity.onCreate", t)
            throw t
        }
    }
}
