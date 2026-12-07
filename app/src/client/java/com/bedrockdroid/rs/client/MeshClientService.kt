package com.bedrockdroid.rs.client

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.wifi.WifiManager
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import com.bedrockdroid.rs.nativebridge.RustCoreBridge
import com.bedrockdroid.rs.security.SecureKeyStore
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import org.json.JSONObject

data class MeshClientUiStatus(
    val connected: Boolean = false,
    val connecting: Boolean = false,
    val roomId: String = "",
    val route: String = "Direct P2P",
    val rttMs: Int = 0,
    val lanBridge: Boolean = true,
    val error: String = ""
)

object MeshClientRuntimeState {
    private val _status = MutableStateFlow(MeshClientUiStatus())
    val status: StateFlow<MeshClientUiStatus> = _status.asStateFlow()

    fun update(next: MeshClientUiStatus) {
        _status.value = next
    }
}

class MeshClientService : Service() {
    private val serviceScope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private var pollJob: Job? = null
    private var wakeLock: PowerManager.WakeLock? = null
    private var wifiLock: WifiManager.WifiLock? = null
    private var multicastLock: WifiManager.MulticastLock? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_DISCONNECT) {
            clearStickyConfig()
            disconnectAndStop()
            return START_NOT_STICKY
        }

        val prefs = getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        val inviteB64 = intent?.getStringExtra(EXTRA_INVITE_B64)
            ?: prefs.getString(EXTRA_INVITE_B64, "").orEmpty()
        val roomId = (intent?.getStringExtra(EXTRA_ROOM_ID)
            ?: prefs.getString(EXTRA_ROOM_ID, "bedrockdroid-room").orEmpty())
            .ifBlank { "bedrockdroid-room" }
        val lanBridge = intent?.getBooleanExtra(EXTRA_LAN_BRIDGE, true)
            ?: prefs.getBoolean(EXTRA_LAN_BRIDGE, true)

        ensureChannel()
        val notif = buildNotification("Conectando a $roomId...", lanBridge)
        val fgsType = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE
        } else {
            0
        }
        runCatching {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                ServiceCompat.startForeground(this, NOTIF_ID, notif, fgsType)
            } else {
                startForeground(NOTIF_ID, notif)
            }
        }

        if (inviteB64.isBlank()) {
            disconnectAndStop()
            return START_NOT_STICKY
        }

        prefs.edit()
            .putString(EXTRA_INVITE_B64, inviteB64)
            .putString(EXTRA_ROOM_ID, roomId)
            .putBoolean(EXTRA_LAN_BRIDGE, lanBridge)
            .apply()

        MeshClientRuntimeState.update(
            MeshClientUiStatus(
                connected = false,
                connecting = true,
                roomId = roomId,
                lanBridge = lanBridge
            )
        )

        acquireAntiKillLocks(lanBridge)

        pollJob?.cancel()
        pollJob = serviceScope.launch {
            // Liberar cualquier socket UDP/TCP previo antes de re-enlazar 19132/25565 (evita os error 98)
            runCatching {
                RustCoreBridge.setMeshRoleJsonSafe("{\"role\":\"off\"}")
            }
            delay(150L)
            runCatching {
                val key = SecureKeyStore.loadOrCreateSecretKey(this@MeshClientService)
                RustCoreBridge.setMeshSecretKeySafe(key)
            }
            val cfg = JSONObject()
                .put("role", "client")
                .put("local_bedrock_port", 19132)
                .put("local_java_port", 25565)
                .put("invite_b64", inviteB64)
                .put("room_id", roomId)
                .put("lan_bridge", lanBridge)
                .toString()

            val resp = RustCoreBridge.setMeshRoleJsonSafe(cfg)
            val err = runCatching { JSONObject(resp).optString("error", "") }.getOrDefault("")
            if (err.isNotBlank()) {
                MeshClientRuntimeState.update(
                    MeshClientUiStatus(
                        connected = false,
                        connecting = false,
                        roomId = roomId,
                        lanBridge = lanBridge,
                        error = err
                    )
                )
                stopSelf()
                return@launch
            }

            while (isActive) {
                val raw = RustCoreBridge.getMeshStatusJsonSafe()
                val obj = runCatching { JSONObject(raw) }.getOrNull()
                if (obj != null) {
                    val peers = obj.optInt("connected_peers", 0)
                    val activeRoom = obj.optString("room_id", roomId).ifBlank { roomId }
                    val routeRaw = obj.optString("route", "direct_p2p")
                    val routeLabel = if (routeRaw == "derp_nm2") "Relay NM2" else "Direct P2P"
                    val rtt = obj.optInt("rtt_ms", 0)
                    val isConn = peers > 0
                    MeshClientRuntimeState.update(
                        MeshClientUiStatus(
                            connected = isConn,
                            connecting = !isConn,
                            roomId = activeRoom,
                            route = routeLabel,
                            rttMs = rtt,
                            lanBridge = lanBridge
                        )
                    )
                    val summary = if (isConn) {
                        "Sala: $activeRoom · $routeLabel · ${rtt} ms"
                    } else {
                        "Conectando a $activeRoom..."
                    }
                    updateNotification(summary, lanBridge)
                }
                delay(2_000L)
            }
        }

        return START_STICKY
    }

    override fun onTimeout(startId: Int, fgsType: Int) {
        clearStickyConfig()
        disconnectAndStop()
    }

    override fun onDestroy() {
        pollJob?.cancel()
        runCatching { RustCoreBridge.setMeshRoleJsonSafe("{\"role\":\"off\"}") }
        releaseAntiKillLocks()
        serviceScope.cancel()
        super.onDestroy()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    private fun clearStickyConfig() {
        runCatching {
            getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE).edit().clear().apply()
        }
    }

    private fun disconnectAndStop() {
        pollJob?.cancel()
        runCatching { RustCoreBridge.setMeshRoleJsonSafe("{\"role\":\"off\"}") }
        releaseAntiKillLocks()
        MeshClientRuntimeState.update(MeshClientUiStatus(connected = false, connecting = false))
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    @Suppress("DEPRECATION")
    private fun acquireAntiKillLocks(lanBridge: Boolean) {
        if (wakeLock?.isHeld != true) {
            val pm = getSystemService(Context.POWER_SERVICE) as? PowerManager
            wakeLock = runCatching {
                pm?.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "BedrockDroidMesh::TunnelWakeLock")
                    ?.apply {
                        setReferenceCounted(false)
                        acquire()
                    }
            }.getOrNull()
        }

        if (wifiLock?.isHeld != true) {
            val wm = applicationContext.getSystemService(Context.WIFI_SERVICE) as? WifiManager
            val mode = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                WifiManager.WIFI_MODE_FULL_LOW_LATENCY
            } else {
                WifiManager.WIFI_MODE_FULL_HIGH_PERF
            }
            wifiLock = runCatching {
                wm?.createWifiLock(mode, "BedrockDroidMesh::LowLatencyWifiLock")?.apply {
                    setReferenceCounted(false)
                    acquire()
                }
            }.getOrNull()
        }

        if (lanBridge) {
            acquireMulticastLock()
        } else {
            releaseMulticastLock()
        }
    }

    private fun releaseAntiKillLocks() {
        runCatching {
            if (wakeLock?.isHeld == true) {
                wakeLock?.release()
            }
        }
        wakeLock = null
        runCatching {
            if (wifiLock?.isHeld == true) {
                wifiLock?.release()
            }
        }
        wifiLock = null
        releaseMulticastLock()
    }

    private fun acquireMulticastLock() {
        if (multicastLock?.isHeld == true) return
        val wm = applicationContext.getSystemService(Context.WIFI_SERVICE) as? WifiManager ?: return
        multicastLock = runCatching {
            wm.createMulticastLock("BedrockDroidMeshLan").apply {
                setReferenceCounted(false)
                acquire()
            }
        }.getOrNull()
    }

    private fun releaseMulticastLock() {
        runCatching {
            if (multicastLock?.isHeld == true) {
                multicastLock?.release()
            }
        }
        multicastLock = null
    }

    private fun ensureChannel() {
        val nm = getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager ?: return
        if (nm.getNotificationChannel(CHANNEL_ID) == null) {
            nm.createNotificationChannel(
                NotificationChannel(
                    CHANNEL_ID,
                    "BedrockDroid Mesh",
                    NotificationManager.IMPORTANCE_LOW
                )
            )
        }
    }

    private fun updateNotification(text: String, lanBridge: Boolean) {
        val nm = getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager ?: return
        nm.notify(NOTIF_ID, buildNotification(text, lanBridge))
    }

    private fun buildNotification(text: String, lanBridge: Boolean): Notification {
        val disconnectIntent = Intent(this, MeshClientService::class.java).apply {
            action = ACTION_DISCONNECT
        }
        val disconnectPending = PendingIntent.getService(
            this,
            1,
            disconnectIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )
        val lanTag = if (lanBridge) "LAN Consolas ON" else "Solo Local"
        return NotificationCompat.Builder(this, CHANNEL_ID)
            .setSmallIcon(android.R.drawable.stat_sys_data_bluetooth)
            .setContentTitle("BedrockDroid Mesh ($lanTag)")
            .setContentText(text)
            .setOngoing(true)
            .addAction(0, "Desconectar", disconnectPending)
            .build()
    }

    companion object {
        const val PREFS_NAME = "bedrockdroid_mesh_client_prefs"
        const val CHANNEL_ID = "bedrockdroid_mesh_client"
        const val NOTIF_ID = 4101
        const val ACTION_DISCONNECT = "com.bedrockdroid.rs.client.DISCONNECT"
        const val EXTRA_INVITE_B64 = "invite_b64"
        const val EXTRA_ROOM_ID = "room_id"
        const val EXTRA_LAN_BRIDGE = "lan_bridge"
    }
}
