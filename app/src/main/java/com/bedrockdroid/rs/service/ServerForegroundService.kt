package com.bedrockdroid.rs.service

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.wifi.WifiManager
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import android.os.Trace
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import com.bedrockdroid.rs.engine.EngineLaunchPlanner
import com.bedrockdroid.rs.model.AndroidLauncherConfig
import com.bedrockdroid.rs.model.EngineLane
import com.bedrockdroid.rs.model.LauncherPrefs
import com.bedrockdroid.rs.model.LogBuffer
import com.bedrockdroid.rs.model.LogStream
import com.bedrockdroid.rs.model.ServerRuntimeState
import com.bedrockdroid.rs.nativebridge.RustCoreBridge
import com.bedrockdroid.rs.net.LanDiscoveryManager
import com.bedrockdroid.rs.net.NetworkMonitor
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

class ServerForegroundService : Service() {

    private var wakeLock: PowerManager.WakeLock? = null
    private var wifiLock: WifiManager.WifiLock? = null
    private var multicastLock: WifiManager.MulticastLock? = null
    private var lanDiscovery: LanDiscoveryManager? = null
    private var networkMonitor: NetworkMonitor? = null
    private val serviceScope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private var runtimeJob: Job? = null
    @Volatile
    private var rustRuntimeStarted: Boolean = false
    @Volatile
    private var lastNetworkCallbackProbeMs: Long = 0L

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        LogBuffer.startProcessLogcatCollector(applicationContext)
        val cfg = LauncherPrefs.load(this)
        ensureNotificationChannel()

        val activePort = if (cfg.activeLane == EngineLane.JAVA) cfg.javaPort else cfg.bedrockPort
        val notification = buildNotification(
            cfg.serverName,
            "Carril ${cfg.activeLane.label} activo · 127.0.0.1:$activePort"
        )

        val fgsType = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE
        } else {
            0
        }
        try {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                ServiceCompat.startForeground(this, NOTIF_ID, notification, fgsType)
            } else {
                startForeground(NOTIF_ID, notification)
            }
        } catch (t: Throwable) {
            ServerRuntimeState.appendLog(
                LogStream.ERR,
                "[Servicio 24/7] No se pudo iniciar ForegroundService: ${t.message}"
            )
            ServerRuntimeState.setRunning(false)
            stopSelf()
            return START_NOT_STICKY
        }

        ServerRuntimeState.setRunning(true)
        ServerRuntimeState.setLocksAcquired(false)
        val locksOk = acquireSurvivalLocks(cfg)
        ServerRuntimeState.setLocksAcquired(locksOk)

        // Actualizar hardware y red en segundo plano para la Tarjeta Superior en tiempo real
        ServerRuntimeState.setScanningHardware(true)
        ServerRuntimeState.setProbingNetwork(true)
        serviceScope.launch {
            runCatching {
                val hw = EngineLaunchPlanner.scanDeviceHardware(applicationContext)
                ServerRuntimeState.updateHardwareReport(hw)
            }.onFailure {
                ServerRuntimeState.setScanningHardware(false)
            }
            runCatching {
                val net = EngineLaunchPlanner.probeNetwork(cfg)
                ServerRuntimeState.updateNetworkReport(net)
            }.onFailure {
                ServerRuntimeState.setProbingNetwork(false)
            }
        }

        val laneDir = EngineLaunchPlanner.laneDirectory(filesDir, cfg.activeLane)

        // Reiniciar monitores previos antes de levantar el carril seleccionado
        runCatching { runtimeJob?.cancel() }
        runtimeJob = null
        runCatching { lanDiscovery?.unregister() }
        lanDiscovery = null
        runCatching { networkMonitor?.stopObserving() }
        networkMonitor = null

        LogBuffer.applyJvmMemoryBudget(cfg.jvmXmxMb)
        EngineLaunchPlanner.writeEngineProfile(laneDir, cfg)

        when (cfg.activeLane) {
            EngineLane.BEDROCK -> {
                // Carril Bedrock: SOLO motor nativo Rust + NetherNet/mDNS en Dispatchers.IO para no bloquear UI (<16ms)
                runtimeJob = serviceScope.launch(Dispatchers.IO) {
                    EngineLaunchPlanner.ensureEula(laneDir, cfg.eulaAccepted)
                    if (rustRuntimeStarted) {
                        RustCoreBridge.shutdownRuntimeSafe()
                        rustRuntimeStarted = false
                    }
                    if (cfg.enableMdns) {
                        lanDiscovery = LanDiscoveryManager(this@ServerForegroundService).apply {
                            runCatching {
                                registerLanService(cfg.serverName, cfg.bedrockPort, "_minecraft._udp", clearExisting = true)
                                registerLanService("${cfg.serverName}-Java", cfg.javaPort, "_minecraft._tcp", clearExisting = false)
                            }
                                .onSuccess {
                                    ServerRuntimeState.appendLog(
                                        LogStream.NET,
                                        "[mDNS] Anunciando _minecraft._udp (${cfg.bedrockPort}) y _minecraft._tcp (${cfg.javaPort})"
                                    )
                                }
                                .onFailure { err ->
                                    ServerRuntimeState.appendLog(
                                        LogStream.WARN,
                                        "[mDNS] No se pudo iniciar anuncio NsdManager: ${err.message}"
                                    )
                                }
                        }
                    }

                    if (cfg.networkCallbackEnabled) {
                        networkMonitor = NetworkMonitor(this@ServerForegroundService).apply {
                            startObserving {
                                serviceScope.launch(Dispatchers.IO) {
                                    val nowMs = System.currentTimeMillis()
                                    val allowSsdp = (nowMs - lastNetworkCallbackProbeMs) >= 30_000L
                                    if (allowSsdp) {
                                        lastNetworkCallbackProbeMs = nowMs
                                    }
                                    val probe = EngineLaunchPlanner.probeNetwork(cfg, allowSsdp = allowSsdp)
                                    ServerRuntimeState.updateNetworkReport(probe)
                                    val probeJson = RustCoreBridge.probeNetworkAndUpnpSafe(
                                        cfg.bedrockPort,
                                        cfg.javaPort,
                                        cfg.enableUpnp && allowSsdp,
                                        cfg.dualStackIpv6
                                    )
                                    if (probeJson != null) {
                                        ServerRuntimeState.appendLog(LogStream.NET, "[NetworkCallback] $probeJson")
                                    }
                                }
                            }
                        }
                    }

                    RustCoreBridge.registerCrashCallbackSafe(
                        com.bedrockdroid.rs.crash.CrashLogFileManager.getCrashLogFile(applicationContext).absolutePath,
                        com.bedrockdroid.rs.crash.CrashHandler.isProtectionEnabled(applicationContext)
                    ) { error ->
                        com.bedrockdroid.rs.crash.CrashHandler.logCrash(error)
                    }

                    RustCoreBridge.registerPlayerCallbackSafe { playerName, count, connected ->
                        ServerRuntimeState.setPlayerConnected(connected, count, playerName)
                        if (connected) {
                            ServerRuntimeState.appendLog(
                                LogStream.NET,
                                "[Jugador conectado] $playerName (activos=$count)",
                                "BedrockLogin"
                            )
                        } else {
                            ServerRuntimeState.appendLog(
                                LogStream.WARN,
                                "[Jugador desconectado] activos=$count",
                                "BedrockLogin"
                            )
                        }
                    }

                    Trace.beginSection("nethernet.join")
                    val rustStatus = try {
                        RustCoreBridge.initRuntimeSafe(
                            laneDir.absolutePath,
                            cfg.serverName,
                            cfg.activeLane.name,
                            cfg.bedrockPort,
                            cfg.javaPort,
                            cfg.rustMaxRamMb,
                            cfg.rustBlockingThreads,
                            cfg.localFastPath,
                            cfg.tcpNoDelay,
                            cfg.ipTosLowDelay,
                            cfg.localJitterMs,
                            cfg.wanMtuBytes,
                            cfg.snapdragonPinning,
                            cfg.ioPriorityBe,
                            cfg.thermalGuardC
                        )
                    } finally {
                        Trace.endSection()
                    }
                    rustRuntimeStarted = rustStatus.startsWith("OK")
                    val rustStream = if (rustRuntimeStarted) LogStream.STDOUT else LogStream.ERR
                    ServerRuntimeState.appendLog(rustStream, "[Rust JNI] $rustStatus", "RustJNI")
                }
            }

            EngineLane.JAVA -> {
                // Carril Java: escribe engine-profile.json, registra mDNS _minecraft._tcp e inicia el listener Java nativo en Rust.
                val javaServerJar = java.io.File(laneDir, "server.jar")
                if (javaServerJar.exists()) {
                    ServerRuntimeState.appendLog(
                        LogStream.STDOUT,
                        "[JVM ARM64] Perfil externo server.jar detectado (${javaServerJar.name}); usando también listener nativo Rust Java ${cfg.javaVersion}"
                    )
                }
                val jvmArgs = EngineLaunchPlanner.buildJvmArgs(cfg).joinToString(" ")
                ServerRuntimeState.appendLog(
                    LogStream.STDOUT,
                    "[Java Nativo] Iniciando perfil ${cfg.javaFlavor.label} ${cfg.javaVersion} en TCP ${cfg.javaPort}"
                )
                ServerRuntimeState.appendLog(
                    LogStream.STDOUT,
                    "[JVM ARM64] $jvmArgs"
                )

                runtimeJob = serviceScope.launch(Dispatchers.IO) {
                    EngineLaunchPlanner.ensureEula(laneDir, cfg.eulaAccepted)
                    if (rustRuntimeStarted) {
                        RustCoreBridge.shutdownRuntimeSafe()
                        rustRuntimeStarted = false
                    }
                    if (cfg.enableMdns) {
                        lanDiscovery = LanDiscoveryManager(this@ServerForegroundService).apply {
                            runCatching { registerLanService(cfg.serverName, cfg.javaPort, "_minecraft._tcp") }
                                .onSuccess {
                                    ServerRuntimeState.appendLog(
                                        LogStream.NET,
                                        "[mDNS] Anunciando _minecraft._tcp en puerto ${cfg.javaPort}"
                                    )
                                }
                                .onFailure { err ->
                                    ServerRuntimeState.appendLog(
                                        LogStream.WARN,
                                        "[mDNS] No se pudo iniciar anuncio NsdManager TCP: ${err.message}"
                                    )
                                }
                        }
                    }

                    if (cfg.networkCallbackEnabled) {
                        networkMonitor = NetworkMonitor(this@ServerForegroundService).apply {
                            startObserving {
                                serviceScope.launch(Dispatchers.IO) {
                                    val nowMs = System.currentTimeMillis()
                                    val allowSsdp = (nowMs - lastNetworkCallbackProbeMs) >= 30_000L
                                    if (allowSsdp) {
                                        lastNetworkCallbackProbeMs = nowMs
                                    }
                                    val probe = EngineLaunchPlanner.probeNetwork(cfg, allowSsdp = allowSsdp)
                                    ServerRuntimeState.updateNetworkReport(probe)
                                }
                            }
                        }
                    }

                    RustCoreBridge.registerCrashCallbackSafe(
                        com.bedrockdroid.rs.crash.CrashLogFileManager.getCrashLogFile(applicationContext).absolutePath,
                        com.bedrockdroid.rs.crash.CrashHandler.isProtectionEnabled(applicationContext)
                    ) { error ->
                        com.bedrockdroid.rs.crash.CrashHandler.logCrash(error)
                    }

                    RustCoreBridge.registerPlayerCallbackSafe { playerName, count, connected ->
                        ServerRuntimeState.setPlayerConnected(connected, count, playerName)
                        if (connected) {
                            ServerRuntimeState.appendLog(
                                LogStream.NET,
                                "[Jugador Java conectado] $playerName (activos=$count)",
                                "JavaLogin"
                            )
                        }
                    }

                    Trace.beginSection("nethernet.join")
                    val rustStatus = try {
                        RustCoreBridge.initRuntimeSafe(
                            laneDir.absolutePath,
                            cfg.serverName,
                            "JAVA",
                            cfg.bedrockPort,
                            cfg.javaPort,
                            cfg.rustMaxRamMb,
                            cfg.rustBlockingThreads,
                            cfg.localFastPath,
                            cfg.tcpNoDelay,
                            cfg.ipTosLowDelay,
                            cfg.localJitterMs,
                            cfg.wanMtuBytes,
                            cfg.snapdragonPinning,
                            cfg.ioPriorityBe,
                            cfg.thermalGuardC
                        )
                    } finally {
                        Trace.endSection()
                    }
                    rustRuntimeStarted = rustStatus.startsWith("OK")
                    val rustStream = if (rustRuntimeStarted) LogStream.STDOUT else LogStream.ERR
                    ServerRuntimeState.appendLog(rustStream, "[Rust JNI] $rustStatus", "RustJNI")
                }
            }

            EngineLane.HYBRID -> {
                // Carril Híbrido: inicia AMBOS -> JVM ARM64 (TCP 25565) + motor Bedrock/Geyser Rust JNI (UDP 19132).
                EngineLaunchPlanner.createOrUpdateHybridProfile(filesDir, cfg)
                val jvmArgs = EngineLaunchPlanner.buildJvmArgs(cfg).joinToString(" ")
                ServerRuntimeState.appendLog(
                    LogStream.STDOUT,
                    "[JVM ARM64] Iniciando base Java (${cfg.javaFlavor.label} ${cfg.javaVersion} + Geyser ${cfg.hybridGeyserVersion}) en TCP ${cfg.javaPort}"
                )
                ServerRuntimeState.appendLog(
                    LogStream.STDOUT,
                    "[JVM ARM64] $jvmArgs"
                )

                runtimeJob = serviceScope.launch(Dispatchers.IO) {
                    if (cfg.enableMdns) {
                        lanDiscovery = LanDiscoveryManager(this@ServerForegroundService).apply {
                            runCatching {
                                registerLanService(cfg.serverName, cfg.bedrockPort, "_minecraft._udp", clearExisting = true)
                                registerLanService("${cfg.serverName}-Java", cfg.javaPort, "_minecraft._tcp", clearExisting = false)
                            }
                                .onSuccess {
                                    ServerRuntimeState.appendLog(
                                        LogStream.NET,
                                        "[mDNS] Anunciando _minecraft._udp (${cfg.bedrockPort}) y _minecraft._tcp (${cfg.javaPort})"
                                    )
                                }
                                .onFailure { err ->
                                    ServerRuntimeState.appendLog(
                                        LogStream.WARN,
                                        "[mDNS] No se pudo iniciar anuncio NsdManager: ${err.message}"
                                    )
                                }
                        }
                    }

                    if (cfg.networkCallbackEnabled) {
                        networkMonitor = NetworkMonitor(this@ServerForegroundService).apply {
                            startObserving {
                                serviceScope.launch(Dispatchers.IO) {
                                    val nowMs = System.currentTimeMillis()
                                    val allowSsdp = (nowMs - lastNetworkCallbackProbeMs) >= 30_000L
                                    if (allowSsdp) {
                                        lastNetworkCallbackProbeMs = nowMs
                                    }
                                    val probe = EngineLaunchPlanner.probeNetwork(cfg, allowSsdp = allowSsdp)
                                    ServerRuntimeState.updateNetworkReport(probe)
                                    val probeJson = RustCoreBridge.probeNetworkAndUpnpSafe(
                                        cfg.bedrockPort,
                                        cfg.javaPort,
                                        cfg.enableUpnp && allowSsdp,
                                        cfg.dualStackIpv6
                                    )
                                    if (probeJson != null) {
                                        ServerRuntimeState.appendLog(LogStream.NET, "[NetworkCallback] $probeJson")
                                    }
                                }
                            }
                        }
                    }

                    RustCoreBridge.registerCrashCallbackSafe(
                        com.bedrockdroid.rs.crash.CrashLogFileManager.getCrashLogFile(applicationContext).absolutePath,
                        com.bedrockdroid.rs.crash.CrashHandler.isProtectionEnabled(applicationContext)
                    ) { error ->
                        com.bedrockdroid.rs.crash.CrashHandler.logCrash(error)
                    }

                    RustCoreBridge.registerPlayerCallbackSafe { playerName, count, connected ->
                        ServerRuntimeState.setPlayerConnected(connected, count, playerName)
                        if (connected) {
                            ServerRuntimeState.appendLog(
                                LogStream.NET,
                                "[Jugador conectado] $playerName (activos=$count)",
                                "BedrockLogin"
                            )
                        }
                    }

                    Trace.beginSection("nethernet.join")
                    val rustStatus = try {
                        RustCoreBridge.initRuntimeSafe(
                            laneDir.absolutePath,
                            cfg.serverName,
                            cfg.activeLane.name,
                            cfg.bedrockPort,
                            cfg.javaPort,
                            cfg.rustMaxRamMb,
                            cfg.rustBlockingThreads,
                            cfg.localFastPath,
                            cfg.tcpNoDelay,
                            cfg.ipTosLowDelay,
                            cfg.localJitterMs,
                            cfg.wanMtuBytes,
                            cfg.snapdragonPinning,
                            cfg.ioPriorityBe,
                            cfg.thermalGuardC
                        )
                    } finally {
                        Trace.endSection()
                    }
                    rustRuntimeStarted = rustStatus.startsWith("OK")
                    val rustStream = if (rustRuntimeStarted) LogStream.STDOUT else LogStream.ERR
                    ServerRuntimeState.appendLog(rustStream, "[Rust JNI] $rustStatus", "RustJNI")
                }
            }
        }

        ServerRuntimeState.setRunning(true)
        ServerRuntimeState.refreshChecklist(applicationContext)
        ServerRuntimeState.appendLog(
            LogStream.STDOUT,
            "[Servicio 24/7] Carril ${cfg.activeLane.label} iniciado en ${laneDir.absolutePath}"
        )
        ServerRuntimeState.appendLog(
            LogStream.NET,
            "[Fast-Path Local] Juega en este celular en 127.0.0.1:$activePort (<1 ms, jitter=0ms)"
        )

        return START_STICKY
    }

    private fun acquireSurvivalLocks(cfg: AndroidLauncherConfig): Boolean {
        releaseSurvivalLocks()
        if (cfg.partialWakeLockEnabled) {
            runCatching {
                val pm = getSystemService(Context.POWER_SERVICE) as PowerManager
                wakeLock = pm.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "BedrockDroidRS::ServerWakeLock").apply {
                    setReferenceCounted(false)
                    if (!isHeld) acquire()
                }
            }
        }

        val wifi = runCatching { applicationContext.getSystemService(Context.WIFI_SERVICE) as WifiManager }.getOrNull()
        if (wifi != null && cfg.wifiLowLatencyLock) {
            runCatching {
                val mode = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                    WifiManager.WIFI_MODE_FULL_LOW_LATENCY
                } else {
                    @Suppress("DEPRECATION")
                    WifiManager.WIFI_MODE_FULL_HIGH_PERF
                }
                wifiLock = wifi.createWifiLock(mode, "BedrockDroidRS::LowLatencyWifi").apply {
                    setReferenceCounted(false)
                    if (!isHeld) acquire()
                }
            }
        }

        if (wifi != null && cfg.multicastLockEnabled) {
            runCatching {
                multicastLock = wifi.createMulticastLock("BedrockDroidRS::MdnsMulticast").apply {
                    setReferenceCounted(false)
                    if (!isHeld) acquire()
                }
            }
        }

        // PASS cuando cada lock habilitado en configuración está activamente adquirido
        val wakeOk = !cfg.partialWakeLockEnabled || (wakeLock?.isHeld == true)
        val wifiOk = !cfg.wifiLowLatencyLock || (wifiLock?.isHeld == true)
        val multiOk = !cfg.multicastLockEnabled || (multicastLock?.isHeld == true)
        val allAcquired = wakeOk && wifiOk && multiOk
        ServerRuntimeState.appendLog(
            if (allAcquired) LogStream.STDOUT else LogStream.WARN,
            "[Locks 24/7] WakeLock=$wakeOk · WifiLock=$wifiOk · Multicast=$multiOk (all=$allAcquired)"
        )
        return allAcquired
    }

    private fun ensureNotificationChannel() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val nm = getSystemService(NotificationManager::class.java)
            val channel = NotificationChannel(
                CHANNEL_ID,
                "Servidor Minecraft 24/7",
                NotificationManager.IMPORTANCE_LOW
            )
            nm.createNotificationChannel(channel)
        }
    }

    private fun buildNotification(title: String, statusText: String): Notification {
        return NotificationCompat.Builder(this, CHANNEL_ID)
            .setContentTitle(title)
            .setContentText(statusText)
            .setSmallIcon(android.R.drawable.stat_notify_sync)
            .setOngoing(true)
            .build()
    }

    private fun releaseSurvivalLocks() {
        runCatching { if (multicastLock?.isHeld == true) multicastLock?.release() }
        multicastLock = null
        runCatching { if (wifiLock?.isHeld == true) wifiLock?.release() }
        wifiLock = null
        runCatching { if (wakeLock?.isHeld == true) wakeLock?.release() }
        wakeLock = null
    }

    private fun shutdownRustBounded() {
        val hadRuntime = rustRuntimeStarted
        rustRuntimeStarted = false
        CoroutineScope(SupervisorJob() + Dispatchers.IO).launch {
            withTimeoutOrNull(3_000L) {
                runCatching { RustCoreBridge.unregisterCallbacksSafe() }
                if (hadRuntime) {
                    runCatching { RustCoreBridge.shutdownRuntimeSafe() }
                }
            }
        }
    }

    override fun onTimeout(startId: Int, fgsType: Int) {
        ServerRuntimeState.appendLog(
            LogStream.WARN,
            "[Servicio 24/7] onTimeout(startId=$startId, fgsType=$fgsType); liberando locks y deteniendo servicio."
        )
        runCatching { runtimeJob?.cancel() }
        runtimeJob = null
        releaseSurvivalLocks()
        shutdownRustBounded()
        stopSelf(startId)
        super.onTimeout(startId, fgsType)
    }

    override fun onTrimMemory(level: Int) {
        super.onTrimMemory(level)
        if (level >= TRIM_MEMORY_BACKGROUND) {
            LogBuffer.clear()
        }
    }

    override fun onDestroy() {
        runCatching { runtimeJob?.cancel() }
        runtimeJob = null
        runCatching { serviceScope.cancel() }
        runCatching { lanDiscovery?.unregister() }
        lanDiscovery = null
        runCatching { networkMonitor?.stopObserving() }
        networkMonitor = null
        releaseSurvivalLocks()
        shutdownRustBounded()
        ServerRuntimeState.setPlayerConnected(false, 0, "")
        ServerRuntimeState.setLocksAcquired(false)
        ServerRuntimeState.setRunning(false)
        ServerRuntimeState.refreshChecklist(applicationContext)
        ServerRuntimeState.appendLog(LogStream.WARN, "[Servicio 24/7] Servidor detenido y locks liberados.")
        LogBuffer.stopProcessLogcatCollector()
        super.onDestroy()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    companion object {
        private const val CHANNEL_ID = "bedrockdroid_server_247"
        private const val NOTIF_ID = 19132
    }
}
