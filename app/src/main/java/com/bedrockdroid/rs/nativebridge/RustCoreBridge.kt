package com.bedrockdroid.rs.nativebridge

import com.bedrockdroid.rs.crash.CrashHandler

object RustCoreBridge {
    fun interface PlayerConnectionListener {
        fun onPlayerLoginStateChanged(playerName: String, connectedCount: Int, connected: Boolean)
    }

    fun interface CrashCallbackListener {
        fun onRustCrash(error: String)
    }

    @Volatile
    private var nativeLoaded: Boolean = false

    @Volatile
    private var loadError: String? = null

    init {
        try {
            System.loadLibrary("bedrock_android_core")
            nativeLoaded = true
        } catch (t: Throwable) {
            nativeLoaded = false
            loadError = "${t.javaClass.simpleName}: ${t.message}"
            android.util.Log.e("RustCoreBridge", "Failed to load native lib: $loadError", t)
        }
    }

    fun isAvailable(): Boolean = nativeLoaded

    fun lastLoadError(): String? = loadError

    fun registerCrashCallbackSafe(
        crashLogPath: String,
        enabled: Boolean = false,
        listener: CrashCallbackListener = CrashCallbackListener { error -> CrashHandler.logCrash(error) }
    ): Boolean {
        if (!nativeLoaded) return false
        return try {
            registerCrashCallback(crashLogPath, listener)
            setCrashProtectionEnabled(enabled)
            true
        } catch (_: Throwable) {
            false
        }
    }

    fun setCrashProtectionEnabledSafe(enabled: Boolean): Boolean {
        if (!nativeLoaded) return false
        return try {
            setCrashProtectionEnabled(enabled)
            true
        } catch (_: Throwable) {
            false
        }
    }

    fun registerPlayerCallbackSafe(listener: PlayerConnectionListener): Boolean {
        if (!nativeLoaded) return false
        return try {
            registerPlayerCallback(listener)
            true
        } catch (_: Throwable) {
            false
        }
    }

    fun pollConnectedPlayerStatusSafe(): String {
        if (!nativeLoaded) {
            return "{\"connected\":false,\"count\":0,\"player\":\"\",\"worldSpawnSent\":false,\"chunksSent\":0}"
        }
        return try {
            pollConnectedPlayerStatus()
        } catch (_: Throwable) {
            "{\"connected\":false,\"count\":0,\"player\":\"\",\"worldSpawnSent\":false,\"chunksSent\":0}"
        }
    }

    fun initRuntimeSafe(
        engineDir: String,
        serverName: String,
        laneName: String,
        bedrockPort: Int,
        maxRamMb: Int,
        blockingThreads: Int,
        localFastPath: Boolean,
        tcpNoDelay: Boolean,
        ipTosLowDelay: Boolean,
        localJitterMs: Int,
        wanMtuBytes: Int,
        snapdragonPinning: Boolean,
        ioPriorityBestEffort: Boolean,
        thermalGuardC: Int
    ): String {
        if (!nativeLoaded) {
            return "JNI no disponible (${loadError ?: "librería nativa no cargada"})"
        }
        return try {
            initRuntime(
                engineDir,
                serverName,
                laneName,
                bedrockPort,
                maxRamMb,
                blockingThreads,
                localFastPath,
                tcpNoDelay,
                ipTosLowDelay,
                localJitterMs,
                wanMtuBytes,
                snapdragonPinning,
                ioPriorityBestEffort,
                thermalGuardC
            )
        } catch (t: Throwable) {
            "Error JNI initRuntime: ${t.javaClass.simpleName}: ${t.message}"
        }
    }

    fun probeNetworkAndUpnpSafe(
        bedrockPort: Int,
        javaPort: Int,
        enableUpnp: Boolean,
        dualStackIpv6: Boolean
    ): String? {
        if (!nativeLoaded) return null
        return try {
            probeNetworkAndUpnp(bedrockPort, javaPort, enableUpnp, dualStackIpv6)
        } catch (_: Throwable) {
            null
        }
    }

    fun readSoCTopologyJsonSafe(): String {
        if (!nativeLoaded) return "{}"
        return try {
            readSoCTopologyJson()
        } catch (_: Throwable) {
            "{}"
        }
    }

    fun sendPingCommandSafe(bedrockPort: Int = 19132): String {
        if (!nativeLoaded) {
            return "[PING] JNI no disponible (${loadError ?: "librería nativa no cargada"})"
        }
        return try {
            sendPingCommand(bedrockPort)
        } catch (t: Throwable) {
            "[PING] Error JNI sendPingCommand: ${t.javaClass.simpleName}: ${t.message}"
        }
    }

    fun shutdownRuntimeSafe() {
        if (!nativeLoaded) return
        try {
            shutdownRuntime()
        } catch (_: Throwable) {
            // Ignorar fallos durante apagado nativo
        }
    }

    fun pollServerMetricsJsonSafe(): String {
        if (!nativeLoaded) return "{}"
        return try {
            pollServerMetricsJson()
        } catch (_: Throwable) {
            "{}"
        }
    }

    fun executeServerConsoleCommandSafe(cmd: String): String {
        if (!nativeLoaded) return "[Console] JNI no disponible"
        return try {
            executeServerConsoleCommand(cmd)
        } catch (t: Throwable) {
            "[Console] Error: ${t.message}"
        }
    }

    fun createWorldBackupSafe(label: String = "manual"): String {
        if (!nativeLoaded) return "{\"error\":\"JNI no disponible\"}"
        return try {
            createWorldBackup(label)
        } catch (t: Throwable) {
            "{\"error\":\"${t.message}\"}"
        }
    }

    fun listWorldBackupsJsonSafe(): String {
        if (!nativeLoaded) return "[]"
        return try {
            listWorldBackupsJson()
        } catch (_: Throwable) {
            "[]"
        }
    }

    fun restoreWorldBackupSafe(filename: String): String {
        if (!nativeLoaded) return "{\"error\":\"JNI no disponible\"}"
        return try {
            restoreWorldBackup(filename)
        } catch (t: Throwable) {
            "{\"error\":\"${t.message}\"}"
        }
    }

    fun listScheduledTasksJsonSafe(): String {
        if (!nativeLoaded) return "[]"
        return try {
            listScheduledTasksJson()
        } catch (_: Throwable) {
            "[]"
        }
    }

    fun addScheduledTaskSafe(name: String, intervalSecs: Long, actionKind: String, arg: String): String {
        if (!nativeLoaded) return "{\"id\":0}"
        return try {
            addScheduledTask(name, intervalSecs, actionKind, arg)
        } catch (_: Throwable) {
            "{\"id\":0}"
        }
    }

    fun toggleScheduledTaskSafe(id: Long, enabled: Boolean): Boolean {
        if (!nativeLoaded) return false
        return try {
            toggleScheduledTask(id, enabled)
        } catch (_: Throwable) {
            false
        }
    }

    fun deleteScheduledTaskSafe(id: Long): Boolean {
        if (!nativeLoaded) return false
        return try {
            deleteScheduledTask(id)
        } catch (_: Throwable) {
            false
        }
    }

    fun setMeshRoleJsonSafe(configJson: String): String {
        if (!nativeLoaded) return "{\"error\":\"JNI no disponible\"}"
        return try {
            setMeshRoleJson(configJson)
        } catch (t: Throwable) {
            "{\"error\":\"${t.message}\"}"
        }
    }

    fun getMeshStatusJsonSafe(): String {
        if (!nativeLoaded) return "{}"
        return try {
            getMeshStatusJson()
        } catch (_: Throwable) {
            "{}"
        }
    }

    fun createMeshInviteSafe(directAddr: String, relayUrl: String = "", roomId: String = "bedrockdroid"): String {
        if (!nativeLoaded) return "ERR:JNI no disponible"
        return try {
            createMeshInvite(directAddr, relayUrl, roomId)
        } catch (t: Throwable) {
            "ERR:${t.message}"
        }
    }

    fun rotateMeshKeypairSafe(): String {
        if (!nativeLoaded) return ""
        return try {
            rotateMeshKeypair()
        } catch (_: Throwable) {
            ""
        }
    }

    fun setMeshSecretKeySafe(secret: ByteArray): Boolean {
        if (!nativeLoaded || secret.size != 32) return false
        return try {
            setMeshSecretKey(secret)
        } catch (_: Throwable) {
            false
        }
    }

    fun setExperimentalLabModeSafe(enabled: Boolean): Boolean {
        if (!nativeLoaded) return false
        return try {
            setExperimentalLabMode(enabled)
        } catch (_: Throwable) {
            false
        }
    }

    fun toggleExperimentalFeatureSafe(featureName: String): String {
        if (!nativeLoaded) return "{\"ok\":false}"
        return try {
            toggleExperimentalFeature(featureName)
        } catch (_: Throwable) {
            "{\"ok\":false}"
        }
    }

    fun getExperimentalLabStatusJsonSafe(): String {
        if (!nativeLoaded) return "{}"
        return try {
            getExperimentalLabStatusJson()
        } catch (_: Throwable) {
            "{}"
        }
    }

    fun pushSensorTelemetrySafe(ax: Float, ay: Float, az: Float, timestampMs: Long): String {
        if (!nativeLoaded) return "{\"triggered\":false}"
        return try {
            pushSensorTelemetry(ax, ay, az, timestampMs)
        } catch (_: Throwable) {
            "{\"triggered\":false}"
        }
    }

    fun createCasBackupSafe(label: String = "cas"): String {
        if (!nativeLoaded) return "{\"error\":\"JNI no disponible\"}"
        return try {
            createCasBackup(label)
        } catch (t: Throwable) {
            "{\"error\":\"${t.message}\"}"
        }
    }

    fun surgicalRollbackSafe(snapshotId: String, prefix: String = ""): String {
        if (!nativeLoaded) return "{\"error\":\"JNI no disponible\"}"
        return try {
            surgicalRollback(snapshotId, prefix)
        } catch (t: Throwable) {
            "{\"error\":\"${t.message}\"}"
        }
    }

    fun getRetroForgePolicyJsonSafe(): String {
        if (!nativeLoaded) return "{}"
        return try {
            getRetroForgePolicyJson()
        } catch (_: Throwable) {
            "{}"
        }
    }

    fun setRetroForgePolicyJsonSafe(policyJson: String): Boolean {
        if (!nativeLoaded) return false
        return try {
            setRetroForgePolicyJson(policyJson)
        } catch (_: Throwable) {
            false
        }
    }

    @JvmStatic
    external fun registerCrashCallback(crashLogPath: String, listener: CrashCallbackListener)

    @JvmStatic
    external fun setCrashProtectionEnabled(enabled: Boolean)

    @JvmStatic
    external fun registerPlayerCallback(listener: PlayerConnectionListener)

    @JvmStatic
    external fun pollConnectedPlayerStatus(): String

    @JvmStatic
    external fun initRuntime(
        engineDir: String,
        serverName: String,
        laneName: String,
        bedrockPort: Int,
        maxRamMb: Int,
        blockingThreads: Int,
        localFastPath: Boolean,
        tcpNoDelay: Boolean,
        ipTosLowDelay: Boolean,
        localJitterMs: Int,
        wanMtuBytes: Int,
        snapdragonPinning: Boolean,
        ioPriorityBestEffort: Boolean,
        thermalGuardC: Int
    ): String

    @JvmStatic
    external fun probeNetworkAndUpnp(
        bedrockPort: Int,
        javaPort: Int,
        enableUpnp: Boolean,
        dualStackIpv6: Boolean
    ): String

    @JvmStatic
    external fun readSoCTopologyJson(): String

    @JvmStatic
    external fun sendPingCommand(bedrockPort: Int): String

    @JvmStatic
    external fun shutdownRuntime()

    @JvmStatic
    external fun pollServerMetricsJson(): String

    @JvmStatic
    external fun executeServerConsoleCommand(cmd: String): String

    @JvmStatic
    external fun createWorldBackup(label: String): String

    @JvmStatic
    external fun listWorldBackupsJson(): String

    @JvmStatic
    external fun restoreWorldBackup(filename: String): String

    @JvmStatic
    external fun listScheduledTasksJson(): String

    @JvmStatic
    external fun addScheduledTask(name: String, intervalSecs: Long, actionKind: String, arg: String): String

    @JvmStatic
    external fun toggleScheduledTask(id: Long, enabled: Boolean): Boolean

    @JvmStatic
    external fun deleteScheduledTask(id: Long): Boolean

    @JvmStatic
    external fun setMeshRoleJson(configJson: String): String

    @JvmStatic
    external fun getMeshStatusJson(): String

    @JvmStatic
    external fun createMeshInvite(directAddr: String, relayUrl: String, roomId: String): String

    @JvmStatic
    external fun rotateMeshKeypair(): String

    @JvmStatic
    external fun setMeshSecretKey(secret: ByteArray): Boolean

    @JvmStatic
    external fun setExperimentalLabMode(enabled: Boolean): Boolean

    @JvmStatic
    external fun toggleExperimentalFeature(featureName: String): String

    @JvmStatic
    external fun getExperimentalLabStatusJson(): String

    @JvmStatic
    external fun pushSensorTelemetry(ax: Float, ay: Float, az: Float, timestampMs: Long): String

    @JvmStatic
    external fun createCasBackup(label: String): String

    @JvmStatic
    external fun surgicalRollback(snapshotId: String, prefix: String): String

    @JvmStatic
    external fun getRetroForgePolicyJson(): String

    @JvmStatic
    external fun setRetroForgePolicyJson(policyJson: String): Boolean
}
