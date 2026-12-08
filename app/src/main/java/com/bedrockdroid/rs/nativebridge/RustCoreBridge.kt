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

    fun getLastBlueprintParseWarningSafe(): String {
        if (!nativeLoaded) return ""
        return try {
            getLastBlueprintParseWarning()
        } catch (_: Throwable) {
            ""
        }
    }

    fun reloadPacksAndWorldSafe(engineDir: String): String {
        if (!nativeLoaded) return ""
        return try {
            reloadPacksAndWorld(engineDir)
        } catch (_: Throwable) {
            ""
        }
    }

    fun initRuntimeSafe(
        engineDir: String,
        serverName: String,
        laneName: String,
        bedrockPort: Int,
        javaPort: Int,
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
                javaPort,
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
        }
    }

    fun unregisterCallbacksSafe() {
        if (!nativeLoaded) return
        try {
            unregisterCallbacks()
        } catch (_: Throwable) {
        }
    }

    fun setHardwareTierSafe(tier: String, ramMb: Int): String {
        if (!nativeLoaded) return "{}"
        return try {
            setHardwareTier(tier, ramMb)
        } catch (_: Throwable) {
            "{}"
        }
    }

    fun getHardwareProfileJsonSafe(): String {
        if (!nativeLoaded) return "{}"
        return try {
            getHardwareProfileJson()
        } catch (_: Throwable) {
            "{}"
        }
    }

    fun listWorldsJsonSafe(worldBase: String): String {
        if (!nativeLoaded) return "[]"
        return try {
            listWorldsJson(worldBase)
        } catch (_: Throwable) {
            "[]"
        }
    }

    fun createWorldJsonSafe(worldBase: String, name: String, seed: Long, gameType: Int): String {
        if (!nativeLoaded) return "{\"error\":\"JNI no disponible\"}"
        return try {
            createWorldJson(worldBase, name, seed, gameType)
        } catch (t: Throwable) {
            "{\"error\":\"${t.message}\"}"
        }
    }

    fun selectActiveWorldSafe(worldBase: String, worldId: String): String {
        if (!nativeLoaded) return "{\"ok\":false}"
        return try {
            selectActiveWorld(worldBase, worldId)
        } catch (_: Throwable) {
            "{\"ok\":false}"
        }
    }

    fun inspectMcworldPlanSafe(srcPath: String, worldBase: String, overrideName: String = ""): String {
        if (!nativeLoaded) return "{\"valid\":false,\"warnings\":[\"JNI no disponible\"]}"
        return try {
            inspectMcworldPlan(srcPath, worldBase, overrideName)
        } catch (t: Throwable) {
            "{\"valid\":false,\"warnings\":[\"${t.message}\"]}"
        }
    }

    fun applyMcworldImportSafe(
        srcPath: String,
        worldBase: String,
        overrideName: String = "",
        confirmed: Boolean
    ): String {
        if (!nativeLoaded) return "{\"ok\":false,\"error\":\"JNI no disponible\"}"
        return try {
            applyMcworldImport(srcPath, worldBase, overrideName, confirmed)
        } catch (t: Throwable) {
            "{\"ok\":false,\"error\":\"${t.message}\"}"
        }
    }

    fun listWorldPacksJsonSafe(worldBase: String): String {
        if (!nativeLoaded) return "[]"
        return try {
            listWorldPacksJson(worldBase)
        } catch (_: Throwable) {
            "[]"
        }
    }

    fun toggleWorldPackSafe(worldBase: String, packUuid: String, enabled: Boolean): Boolean {
        if (!nativeLoaded) return false
        return try {
            toggleWorldPack(worldBase, packUuid, enabled)
        } catch (_: Throwable) {
            false
        }
    }

    fun getOpsJsonSafe(worldBase: String): String {
        if (!nativeLoaded) return "[]"
        return try {
            getOpsJson(worldBase)
        } catch (_: Throwable) {
            "[]"
        }
    }

    fun setOpLevelSafe(worldBase: String, playerName: String, level: Int): Boolean {
        if (!nativeLoaded) return false
        return try {
            setOpLevel(worldBase, playerName, level)
        } catch (_: Throwable) {
            false
        }
    }

    fun listOnlinePlayersJsonSafe(): String {
        if (!nativeLoaded) return "[]"
        return try {
            listOnlinePlayersJson()
        } catch (_: Throwable) {
            "[]"
        }
    }

    fun getExperimentalPacksJsonSafe(worldId: String): String {
        if (!nativeLoaded) return "[]"
        return try {
            getExperimentalPacksJson(worldId)
        } catch (_: Throwable) {
            "[]"
        }
    }

    fun setExperimentalPackEnabledSafe(worldId: String, packId: String, enabled: Boolean): Boolean {
        if (!nativeLoaded) return false
        return try {
            setExperimentalPackEnabled(worldId, packId, enabled)
        } catch (_: Throwable) {
            false
        }
    }

    fun getOptionalAssetCatalogJsonSafe(worldId: String): String {
        if (!nativeLoaded) return "[]"
        return try {
            getOptionalAssetCatalogJson(worldId)
        } catch (_: Throwable) {
            "[]"
        }
    }

    fun registerOptionalAssetPackSafe(worldId: String, packId: String, localPath: String): String {
        if (!nativeLoaded) return "{\"ok\":false,\"error\":\"JNI no disponible\"}"
        return try {
            registerOptionalAssetPack(worldId, packId, localPath)
        } catch (t: Throwable) {
            "{\"ok\":false,\"error\":\"${t.message}\"}"
        }
    }

    fun removeOptionalAssetPackSafe(worldId: String, packId: String): Boolean {
        if (!nativeLoaded) return false
        return try {
            removeOptionalAssetPack(worldId, packId)
        } catch (_: Throwable) {
            false
        }
    }

    fun setCicadaLanguageSafe(playerId: String, lang: String, optIn: Boolean): Boolean {
        if (!nativeLoaded) return false
        return try {
            setCicadaLanguage(playerId, lang, optIn)
        } catch (_: Throwable) {
            false
        }
    }

    fun purgeVoiceConsentSafe(playerId: String): Boolean {
        if (!nativeLoaded) return false
        return try {
            purgeVoiceConsent(playerId)
        } catch (_: Throwable) {
            false
        }
    }

    fun getServerConfigJsonSafe(worldBase: String): String {
        if (!nativeLoaded) return "{}"
        return try {
            getServerConfigJson(worldBase)
        } catch (_: Throwable) {
            "{}"
        }
    }

    fun updateServerConfigJsonSafe(worldBase: String, configJson: String): String {
        if (!nativeLoaded) return "{\"ok\":false,\"error\":\"JNI no disponible\"}"
        return try {
            updateServerConfigJson(worldBase, configJson)
        } catch (t: Throwable) {
            "{\"ok\":false,\"error\":\"${t.message}\"}"
        }
    }

    fun inspectBdpackPlanSafe(srcPath: String): String {
        if (!nativeLoaded) return "{\"valid\":false,\"error\":\"JNI no disponible\"}"
        return try {
            inspectBdpackPlan(srcPath)
        } catch (t: Throwable) {
            "{\"valid\":false,\"error\":\"${t.message}\"}"
        }
    }

    fun importAndActivateBdpackSafe(srcPath: String, engineDir: String, autoActivate: Boolean): String {
        if (!nativeLoaded) return "{\"ok\":false,\"error\":\"JNI no disponible\"}"
        return try {
            importAndActivateBdpack(srcPath, engineDir, autoActivate)
        } catch (t: Throwable) {
            "{\"ok\":false,\"error\":\"${t.message}\"}"
        }
    }

    fun listInstalledBdpacksJsonSafe(engineDir: String): String {
        if (!nativeLoaded) return "[]"
        return try {
            listInstalledBdpacksJson(engineDir)
        } catch (_: Throwable) {
            "[]"
        }
    }

    fun setBdpackActiveSafe(engineDir: String, packId: String, active: Boolean): Boolean {
        if (!nativeLoaded) return false
        return try {
            setBdpackActive(engineDir, packId, active)
        } catch (_: Throwable) {
            false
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

    fun startEmbeddedRelayJsonSafe(port: Int = 19151): String {
        if (!nativeLoaded) return "{\"error\":\"JNI no disponible\"}"
        return try {
            startEmbeddedRelayJson(port)
        } catch (t: Throwable) {
            "{\"error\":\"${t.message}\"}"
        }
    }

    fun stopEmbeddedRelayJsonSafe(): String {
        if (!nativeLoaded) return "{}"
        return try {
            stopEmbeddedRelayJson()
        } catch (_: Throwable) {
            "{}"
        }
    }

    fun getEmbeddedRelayStatusJsonSafe(): String {
        if (!nativeLoaded) return "{}"
        return try {
            getEmbeddedRelayStatusJson()
        } catch (_: Throwable) {
            "{}"
        }
    }

    fun listJsonPacksJsonSafe(area: String): String {
        if (!nativeLoaded) return "[]"
        return try {
            listJsonPacksJson(area)
        } catch (_: Throwable) {
            "[]"
        }
    }

    fun readJsonPackSafe(area: String, filename: String): String {
        if (!nativeLoaded) return "{\"error\":\"JNI no disponible\"}"
        return try {
            readJsonPack(area, filename)
        } catch (t: Throwable) {
            "{\"error\":\"${t.message}\"}"
        }
    }

    fun saveJsonPackSafe(area: String, filename: String, content: String): String {
        if (!nativeLoaded) return "{\"error\":\"JNI no disponible\"}"
        return try {
            saveJsonPack(area, filename, content)
        } catch (t: Throwable) {
            "{\"error\":\"${t.message}\"}"
        }
    }

    fun selectActiveJsonPackSafe(area: String, filename: String): String {
        if (!nativeLoaded) return "{\"error\":\"JNI no disponible\"}"
        return try {
            selectActiveJsonPack(area, filename)
        } catch (t: Throwable) {
            "{\"error\":\"${t.message}\"}"
        }
    }

    fun reloadJsonPacksSafe(): String {
        if (!nativeLoaded) return "{\"error\":\"JNI no disponible\"}"
        return try {
            reloadJsonPacks()
        } catch (t: Throwable) {
            "{\"error\":\"${t.message}\"}"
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

    @JvmStatic
    external fun registerCrashCallback(crashLogPath: String, listener: CrashCallbackListener)

    @JvmStatic
    external fun setCrashProtectionEnabled(enabled: Boolean)

    @JvmStatic
    external fun registerPlayerCallback(listener: PlayerConnectionListener)

    @JvmStatic
    external fun pollConnectedPlayerStatus(): String

    @JvmStatic
    external fun getLastBlueprintParseWarning(): String

    @JvmStatic
    external fun reloadPacksAndWorld(engineDir: String): String

    @JvmStatic
    external fun initRuntime(
        engineDir: String,
        serverName: String,
        laneName: String,
        bedrockPort: Int,
        javaPort: Int,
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
    external fun startEmbeddedRelayJson(port: Int): String

    @JvmStatic
    external fun stopEmbeddedRelayJson(): String

    @JvmStatic
    external fun getEmbeddedRelayStatusJson(): String

    @JvmStatic
    external fun listJsonPacksJson(area: String): String

    @JvmStatic
    external fun readJsonPack(area: String, filename: String): String

    @JvmStatic
    external fun saveJsonPack(area: String, filename: String, content: String): String

    @JvmStatic
    external fun selectActiveJsonPack(area: String, filename: String): String

    @JvmStatic
    external fun reloadJsonPacks(): String

    @JvmStatic
    external fun createMeshInvite(directAddr: String, relayUrl: String, roomId: String): String

    @JvmStatic
    external fun rotateMeshKeypair(): String

    @JvmStatic
    external fun setMeshSecretKey(secret: ByteArray): Boolean

    @JvmStatic
    external fun unregisterCallbacks()

    @JvmStatic
    external fun setHardwareTier(tier: String, ramMb: Int): String

    @JvmStatic
    external fun getHardwareProfileJson(): String

    @JvmStatic
    external fun listWorldsJson(worldBase: String): String

    @JvmStatic
    external fun createWorldJson(worldBase: String, name: String, seed: Long, gameType: Int): String

    @JvmStatic
    external fun selectActiveWorld(worldBase: String, worldId: String): String

    @JvmStatic
    external fun inspectMcworldPlan(srcPath: String, worldBase: String, overrideName: String): String

    @JvmStatic
    external fun applyMcworldImport(
        srcPath: String,
        worldBase: String,
        overrideName: String,
        confirmed: Boolean
    ): String

    @JvmStatic
    external fun listWorldPacksJson(worldBase: String): String

    @JvmStatic
    external fun toggleWorldPack(worldBase: String, packUuid: String, enabled: Boolean): Boolean

    @JvmStatic
    external fun getOpsJson(worldBase: String): String

    @JvmStatic
    external fun setOpLevel(worldBase: String, playerName: String, level: Int): Boolean

    @JvmStatic
    external fun listOnlinePlayersJson(): String

    @JvmStatic
    external fun getExperimentalPacksJson(worldId: String): String

    @JvmStatic
    external fun setExperimentalPackEnabled(worldId: String, packId: String, enabled: Boolean): Boolean

    @JvmStatic
    external fun getOptionalAssetCatalogJson(worldId: String): String

    @JvmStatic
    external fun registerOptionalAssetPack(worldId: String, packId: String, localPath: String): String

    @JvmStatic
    external fun removeOptionalAssetPack(worldId: String, packId: String): Boolean

    @JvmStatic
    external fun setCicadaLanguage(playerId: String, lang: String, optIn: Boolean): Boolean

    @JvmStatic
    external fun purgeVoiceConsent(playerId: String): Boolean

    @JvmStatic
    external fun getServerConfigJson(worldBase: String): String

    @JvmStatic
    external fun updateServerConfigJson(worldBase: String, configJson: String): String

    @JvmStatic
    external fun inspectBdpackPlan(srcPath: String): String

    @JvmStatic
    external fun importAndActivateBdpack(srcPath: String, engineDir: String, autoActivate: Boolean): String

    @JvmStatic
    external fun listInstalledBdpacksJson(engineDir: String): String

    @JvmStatic
    external fun setBdpackActive(engineDir: String, packId: String, active: Boolean): Boolean
}
