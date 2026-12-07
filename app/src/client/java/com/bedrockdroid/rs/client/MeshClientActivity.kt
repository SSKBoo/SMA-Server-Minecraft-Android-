package com.bedrockdroid.rs.client

import android.Manifest
import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.PowerManager
import android.provider.Settings
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ContentCopy
import androidx.compose.material.icons.filled.ContentPaste
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.PowerSettingsNew
import androidx.compose.material.icons.filled.Public
import androidx.compose.material.icons.filled.QrCodeScanner
import androidx.compose.material.icons.filled.SportsEsports
import androidx.compose.material.icons.filled.Stop
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.ElevatedCard
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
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
import androidx.core.app.ActivityCompat
import androidx.core.content.ContextCompat
import com.bedrockdroid.rs.model.MeshInviteValidator
import com.bedrockdroid.rs.nativebridge.RustCoreBridge
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject

class MeshClientActivity : ComponentActivity() {
    private var incomingInvite by mutableStateOf("")

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            if (ContextCompat.checkSelfPermission(this, Manifest.permission.POST_NOTIFICATIONS) !=
                PackageManager.PERMISSION_GRANTED
            ) {
                ActivityCompat.requestPermissions(
                    this,
                    arrayOf(Manifest.permission.POST_NOTIFICATIONS),
                    1002
                )
            }
        }
        incomingInvite = extractInviteFromIntent(intent)
        setContent {
            MaterialTheme(
                colorScheme = lightColorScheme(
                    primary = Color(0xFF0F766E),
                    background = Color(0xFFF8FAFC),
                    surface = Color.White
                )
            ) {
                MeshClientScreen(initialInvite = incomingInvite)
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        val nextInvite = extractInviteFromIntent(intent)
        if (nextInvite.isNotBlank()) {
            incomingInvite = nextInvite
        }
    }

    private fun extractInviteFromIntent(intent: Intent?): String {
        val rawUri = intent?.data?.toString()
        if (!rawUri.isNullOrBlank() && rawUri.contains("invite=")) {
            return MeshInviteValidator.normalizeBase64(rawUri)
        }
        val dataInvite = intent?.data?.getQueryParameter("invite")
        if (!dataInvite.isNullOrBlank()) return MeshInviteValidator.normalizeBase64(dataInvite)
        val sharedText = intent?.getStringExtra(Intent.EXTRA_TEXT)
        if (!sharedText.isNullOrBlank()) return MeshInviteValidator.normalizeBase64(sharedText)
        return ""
    }
}

@Composable
private fun MeshClientScreen(initialInvite: String = "") {
    val context = LocalContext.current
    val clipboard = LocalClipboard.current
    val scope = rememberCoroutineScope()
    val status by MeshClientRuntimeState.status.collectAsState()

    var inviteText by remember { mutableStateOf(initialInvite) }
    var lanBridge by remember { mutableStateOf(true) }
    var localError by remember { mutableStateOf("") }

    fun connectWithInvite(raw: String) {
        val clean = MeshInviteValidator.normalizeBase64(raw)
        inviteText = clean
        MeshInviteValidator.validateBase64(clean).onSuccess { inv ->
            localError = ""
            val normalizedB64 = inv.normalizedInviteB64.ifBlank { clean }
            val startIntent = Intent(context, MeshClientService::class.java).apply {
                putExtra(MeshClientService.EXTRA_INVITE_B64, normalizedB64)
                putExtra(MeshClientService.EXTRA_ROOM_ID, inv.roomId)
                putExtra(MeshClientService.EXTRA_LAN_BRIDGE, lanBridge)
            }
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                ContextCompat.startForegroundService(context, startIntent)
            } else {
                context.startService(startIntent)
            }
        }.onFailure { err ->
            localError = err.message ?: "Código de invitación inválido"
        }
    }

    LaunchedEffect(initialInvite) {
        if (initialInvite.isNotBlank()) {
            connectWithInvite(initialInvite)
        }
    }

    val qrScannerLauncher = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.StartActivityForResult()
    ) { result ->
        val scanned = result.data?.getStringExtra("SCAN_RESULT")?.trim().orEmpty()
        if (scanned.isNotBlank()) {
            connectWithInvite(scanned)
        }
    }

    val powerManager = remember(context) {
        context.getSystemService(Context.POWER_SERVICE) as? PowerManager
    }
    var isIgnoringBattery by remember {
        mutableStateOf(powerManager?.isIgnoringBatteryOptimizations(context.packageName) ?: true)
    }
    fun checkNotificationPermission(): Boolean = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
        ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) ==
            PackageManager.PERMISSION_GRANTED
    } else {
        true
    }
    var hasNotificationPermission by remember {
        mutableStateOf(checkNotificationPermission())
    }
    val lifecycleOwner = LocalLifecycleOwner.current
    DisposableEffect(lifecycleOwner, powerManager) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_RESUME) {
                isIgnoringBattery =
                    powerManager?.isIgnoringBatteryOptimizations(context.packageName) ?: true
                hasNotificationPermission = checkNotificationPermission()
            }
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose { lifecycleOwner.lifecycle.removeObserver(observer) }
    }

    val isActive = status.connected || status.connecting
    val pillColor = when {
        status.connected -> Color(0xFF047857)
        status.connecting -> Color(0xFFD97706)
        else -> Color(0xFF64748B)
    }
    val pillText = when {
        status.connected -> "Conectado"
        status.connecting -> "Conectando..."
        else -> "Desconectado"
    }

    Scaffold(
        containerColor = Color(0xFFF8FAFC)
    ) { padding ->
        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(padding)
                .padding(20.dp)
                .verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(14.dp)
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically
            ) {
                Text(
                    text = "BedrockDroid Mesh",
                    fontSize = 22.sp,
                    fontWeight = FontWeight.Bold,
                    color = Color(0xFF0F172A)
                )
                Surface(
                    color = pillColor.copy(alpha = 0.14f),
                    shape = RoundedCornerShape(999.dp)
                ) {
                    Row(
                        modifier = Modifier.padding(horizontal = 14.dp, vertical = 6.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp)
                    ) {
                        Box(
                            modifier = Modifier
                                .size(8.dp)
                                .clip(CircleShape)
                                .background(pillColor)
                        )
                        Text(
                            text = pillText,
                            fontSize = 12.sp,
                            fontWeight = FontWeight.SemiBold,
                            color = pillColor,
                            maxLines = 1,
                            softWrap = false
                        )
                    }
                }
            }

            if (!hasNotificationPermission) {
                ElevatedCard(
                    colors = CardDefaults.elevatedCardColors(containerColor = Color(0xFFFFFBEB)),
                    shape = RoundedCornerShape(14.dp)
                ) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(14.dp),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        Column(modifier = Modifier.weight(1f).padding(end = 10.dp)) {
                            Text(
                                text = "Notificaciones requeridas",
                                fontWeight = FontWeight.SemiBold,
                                fontSize = 13.sp,
                                color = Color(0xFF92400E)
                            )
                            Text(
                                text = "Mantén visible la notificación del túnel para evitar cierres en Android 13+",
                                fontSize = 11.sp,
                                color = Color(0xFF78350F)
                            )
                        }
                        OutlinedButton(
                            onClick = {
                                val intent = Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).apply {
                                    putExtra(Settings.EXTRA_APP_PACKAGE, context.packageName)
                                }
                                runCatching { context.startActivity(intent) }
                            }
                        ) {
                            Text("Activar", fontSize = 12.sp)
                        }
                    }
                }
            }

            if (!isIgnoringBattery) {
                ElevatedCard(
                    colors = CardDefaults.elevatedCardColors(containerColor = Color(0xFFFFFBEB)),
                    shape = RoundedCornerShape(14.dp)
                ) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(14.dp),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        Column(modifier = Modifier.weight(1f).padding(end = 10.dp)) {
                            Text(
                                text = "Evitar cortes en segundo plano",
                                fontWeight = FontWeight.SemiBold,
                                fontSize = 13.sp,
                                color = Color(0xFF92400E)
                            )
                            Text(
                                text = "Permite que el túnel siga activo con pantalla apagada",
                                fontSize = 11.sp,
                                color = Color(0xFF78350F)
                            )
                        }
                        OutlinedButton(
                            onClick = {
                                val intent = Intent(
                                    Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS,
                                    Uri.parse("package:${context.packageName}")
                                )
                                runCatching { context.startActivity(intent) }
                            }
                        ) {
                            Text("Permitir", fontSize = 12.sp)
                        }
                    }
                }
            }

            ElevatedCard(
                colors = CardDefaults.elevatedCardColors(containerColor = Color.White),
                shape = RoundedCornerShape(16.dp)
            ) {
                Column(
                    modifier = Modifier.padding(16.dp),
                    verticalArrangement = Arrangement.spacedBy(12.dp)
                ) {
                    Text(
                        text = "Invitación del anfitrión",
                        fontWeight = FontWeight.SemiBold,
                        fontSize = 14.sp,
                        color = Color(0xFF1E293B)
                    )
                    OutlinedTextField(
                        value = inviteText,
                        onValueChange = {
                            inviteText = it
                            localError = ""
                        },
                        enabled = !isActive,
                        label = { Text("Código Base64") },
                        singleLine = false,
                        maxLines = 4,
                        modifier = Modifier.fillMaxWidth()
                    )
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        Column(modifier = Modifier.weight(1f)) {
                            Text(
                                text = "Modo Consolas (Puente LAN Wi-Fi)",
                                fontWeight = FontWeight.Medium,
                                fontSize = 13.sp,
                                color = Color(0xFF0F172A)
                            )
                            Text(
                                text = "Permite a Xbox/PS/Switch unirse en el mismo Wi-Fi",
                                fontSize = 11.sp,
                                color = Color(0xFF64748B)
                            )
                        }
                        Switch(
                            checked = lanBridge,
                            onCheckedChange = { if (!isActive) lanBridge = it }
                        )
                    }
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(10.dp)
                    ) {
                        OutlinedButton(
                            enabled = !isActive,
                            onClick = {
                                val scanIntent = Intent("com.google.zxing.client.android.SCAN").apply {
                                    putExtra("SCAN_MODE", "QR_CODE_MODE")
                                }
                                runCatching { qrScannerLauncher.launch(scanIntent) }.onFailure {
                                    localError = "Usa la cámara de tu teléfono para escanear el QR y tocar el enlace bedrockdroid://mesh"
                                    Toast.makeText(
                                        context,
                                        "Usa la cámara de tu teléfono para escanear el QR y tocar el enlace bedrockdroid://mesh",
                                        Toast.LENGTH_LONG
                                    ).show()
                                }
                            },
                            modifier = Modifier.weight(1f)
                        ) {
                            Icon(Icons.Default.QrCodeScanner, contentDescription = "Escanear QR", modifier = Modifier.size(20.dp))
                        }
                        OutlinedButton(
                            enabled = !isActive,
                            onClick = {
                                scope.launch {
                                    val entry = clipboard.getClipEntry()
                                    val text = entry?.clipData?.getItemAt(0)?.text?.toString().orEmpty()
                                    if (text.isNotBlank()) {
                                        inviteText = MeshInviteValidator.normalizeBase64(text)
                                        localError = ""
                                    } else {
                                        localError = "Portapapeles vacío"
                                    }
                                }
                            },
                            modifier = Modifier.weight(1f)
                        ) {
                            Icon(Icons.Default.ContentPaste, contentDescription = "Pegar", modifier = Modifier.size(20.dp))
                        }
                    }
                    Button(
                        onClick = {
                            if (isActive) {
                                val stopIntent = Intent(context, MeshClientService::class.java).apply {
                                    action = MeshClientService.ACTION_DISCONNECT
                                }
                                context.startService(stopIntent)
                            } else {
                                connectWithInvite(inviteText)
                            }
                        },
                        colors = ButtonDefaults.buttonColors(
                            containerColor = if (isActive) Color(0xFFB91C1C) else Color(0xFF0F766E)
                        ),
                        modifier = Modifier.fillMaxWidth()
                    ) {
                        Icon(
                            Icons.Default.PowerSettingsNew,
                            contentDescription = if (isActive) "Desconectar" else "Conectar",
                            modifier = Modifier.size(18.dp)
                        )
                        Spacer(Modifier.width(6.dp))
                        Text(if (isActive) "Desconectar" else "Conectar")
                    }

                    val shownErr = localError.ifBlank { status.error }
                    if (shownErr.isNotBlank()) {
                        Text(
                            text = shownErr,
                            color = Color(0xFFB91C1C),
                            fontSize = 12.sp
                        )
                    }
                }
            }

            ElevatedCard(
                colors = CardDefaults.elevatedCardColors(containerColor = Color.White),
                shape = RoundedCornerShape(16.dp)
            ) {
                Column(
                    modifier = Modifier.padding(16.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp)
                ) {
                    Text(
                        text = "Estado de conexión",
                        fontWeight = FontWeight.SemiBold,
                        fontSize = 14.sp,
                        color = Color(0xFF1E293B)
                    )
                    Text(
                        text = "Sala: ${status.roomId.ifBlank { "—" }}",
                        fontFamily = FontFamily.Monospace,
                        fontSize = 12.sp
                    )
                    Text(
                        text = "Ruta: ${status.route} · RTT: ${status.rttMs} ms",
                        fontFamily = FontFamily.Monospace,
                        fontSize = 12.sp
                    )
                    Spacer(modifier = Modifier.height(4.dp))
                    Text(
                        text = "Cómo entrar:\n• Xbox / PS / Switch: Amigos -> Partidas LAN (mismo Wi-Fi)\n• Este teléfono / Bedrock: 127.0.0.1:19132\n• Java Edition: 127.0.0.1:25565",
                        fontSize = 12.sp,
                        color = Color(0xFF475569)
                    )
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(10.dp)
                    ) {
                        OutlinedButton(
                            onClick = {
                                scope.launch {
                                    clipboard.setClipEntry(
                                        ClipEntry(ClipData.newPlainText("mesh_addr", "127.0.0.1:19132"))
                                    )
                                }
                                Toast.makeText(context, "Dirección 127.0.0.1:19132 copiada", Toast.LENGTH_SHORT).show()
                            },
                            modifier = Modifier.weight(1f)
                        ) {
                            Icon(Icons.Default.ContentCopy, contentDescription = "Copiar dirección", modifier = Modifier.size(20.dp))
                        }
                        Button(
                            onClick = {
                                val launch = Intent(Intent.ACTION_VIEW, Uri.parse("minecraft://"))
                                runCatching { context.startActivity(launch) }.onFailure {
                                    Toast.makeText(context, "Minecraft no encontrado", Toast.LENGTH_SHORT).show()
                                }
                            },
                            modifier = Modifier.weight(1f)
                        ) {
                            Icon(Icons.Default.SportsEsports, contentDescription = "Abrir Minecraft", modifier = Modifier.size(20.dp))
                        }
                    }
                }
            }

            // Apartado Relay UDP NM2 embebido en el cliente
            var relayStatusRaw by remember { mutableStateOf("{}") }
            var relayError by remember { mutableStateOf("") }
            LaunchedEffect(Unit) {
                while (true) {
                    relayStatusRaw = withContext(Dispatchers.IO) {
                        RustCoreBridge.getEmbeddedRelayStatusJsonSafe()
                    }
                    delay(1500L)
                }
            }
            val relayObj = runCatching { JSONObject(relayStatusRaw) }.getOrNull()
            val relayRunning = relayObj?.optBoolean("running", false) ?: false
            val relayPort = relayObj?.optInt("port", 19151) ?: 19151
            val relayPublicAddr = relayObj?.optString("public_addr", "") ?: ""
            val relayUpnp = relayObj?.optBoolean("upnp_mapped", false) ?: false
            val relayPeers = relayObj?.optInt("registered_peers", 0) ?: 0
            val relayPkts = relayObj?.optLong("relayed_packets", 0L) ?: 0L

            ElevatedCard(
                colors = CardDefaults.elevatedCardColors(containerColor = Color.White),
                shape = RoundedCornerShape(16.dp)
            ) {
                Column(
                    modifier = Modifier.padding(16.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp)
                ) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp)
                    ) {
                        Icon(
                            Icons.Default.Public,
                            contentDescription = null,
                            tint = Color(0xFF0F766E),
                            modifier = Modifier.size(18.dp)
                        )
                        Text(
                            text = "Relay UDP NM2",
                            fontWeight = FontWeight.SemiBold,
                            fontSize = 14.sp,
                            color = Color(0xFF1E293B)
                        )
                    }
                    Text(
                        text = "Estado: ${if (relayRunning) "ACTIVO (UDP $relayPort)" else "DETENIDO"} · UPnP: ${if (relayUpnp) "OK" else "—"} · Nodos: $relayPeers · Pkts: $relayPkts",
                        fontFamily = FontFamily.Monospace,
                        fontSize = 11.sp,
                        color = Color(0xFF475569)
                    )
                    if (relayPublicAddr.isNotEmpty()) {
                        Text(
                            text = "Relay: $relayPublicAddr",
                            fontFamily = FontFamily.Monospace,
                            fontSize = 11.sp,
                            color = Color(0xFF0F766E)
                        )
                    }
                    if (relayError.isNotEmpty()) {
                        Text(text = relayError, fontSize = 11.sp, color = Color(0xFFB91C1C))
                    }
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(10.dp)
                    ) {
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
                            colors = ButtonDefaults.buttonColors(
                                containerColor = if (relayRunning) Color(0xFFB91C1C) else Color(0xFF0F766E)
                            ),
                            modifier = Modifier.weight(1f)
                        ) {
                            Icon(
                                imageVector = if (relayRunning) Icons.Default.Stop else Icons.Default.PlayArrow,
                                contentDescription = if (relayRunning) "Detener Relay" else "Activar Relay",
                                modifier = Modifier.size(18.dp)
                            )
                            Spacer(Modifier.width(6.dp))
                            Text(if (relayRunning) "Detener" else "Activar", maxLines = 1)
                        }
                        if (relayPublicAddr.isNotEmpty()) {
                            OutlinedButton(
                                onClick = {
                                    scope.launch {
                                        clipboard.setClipEntry(
                                            ClipEntry(ClipData.newPlainText("NM2Relay", relayPublicAddr))
                                        )
                                    }
                                    Toast.makeText(context, "Relay $relayPublicAddr copiado", Toast.LENGTH_SHORT).show()
                                }
                            ) {
                                Icon(Icons.Default.ContentCopy, contentDescription = "Copiar Relay", modifier = Modifier.size(18.dp))
                            }
                        }
                    }
                }
            }
        }
    }
}
