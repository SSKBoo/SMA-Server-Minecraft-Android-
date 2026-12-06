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
import com.bedrockdroid.rs.model.*
import com.bedrockdroid.rs.nativebridge.RustCoreBridge
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File

@Composable
fun ExperimentalLabScreen(
    hardwareReport: HardwareScanReport?,
    modifier: Modifier = Modifier
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val expWorldId = "LabDefault"

    var packs by remember { mutableStateOf(defaultCreativePacks10()) }
    var catalog by remember { mutableStateOf(defaultOptionalCatalog()) }
    var statusBanner by remember { mutableStateOf("") }
    var reconnectNoticeBanner by remember { mutableStateOf("") }
    var showHelpDialog by remember { mutableStateOf(false) }

    var pendingImportPackId by remember { mutableStateOf<String?>(null) }
    var pendingDownloadPack by remember { mutableStateOf<OptionalAssetPackUi?>(null) }

    var voiceState by remember {
        mutableStateOf(VoiceConsentState(playerId = "LocalAdmin", langCode = "es", optIn = false))
    }

    fun refreshLab() {
        scope.launch(Dispatchers.IO) {
            val loadedPacks = parseExperimentalPacksJson(RustCoreBridge.getExperimentalPacksJsonSafe(expWorldId))
            val loadedCat = parseOptionalAssetCatalogJson(RustCoreBridge.getOptionalAssetCatalogJsonSafe(expWorldId))
            withContext(Dispatchers.Main) {
                if (loadedPacks.isNotEmpty()) packs = loadedPacks
                if (loadedCat.isNotEmpty()) catalog = loadedCat
            }
        }
    }

    LaunchedEffect(Unit) {
        refreshLab()
    }

    LaunchedEffect(reconnectNoticeBanner) {
        if (reconnectNoticeBanner.isNotBlank()) {
            kotlinx.coroutines.delay(5_000L)
            reconnectNoticeBanner = ""
        }
    }

    val mcpackPicker = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.OpenDocument()
    ) { uri: Uri? ->
        val targetPackId = pendingImportPackId ?: return@rememberLauncherForActivityResult
        pendingImportPackId = null
        if (uri == null) return@rememberLauncherForActivityResult
        scope.launch(Dispatchers.IO) {
            val tmpFile = File(context.cacheDir, "${targetPackId}_import.mcpack")
            val copied = runCatching {
                context.contentResolver.openInputStream(uri)?.use { input ->
                    tmpFile.outputStream().use { output -> input.copyTo(output) }
                }
                tmpFile.exists() && tmpFile.length() > 0L
            }.getOrDefault(false)
            if (!copied) {
                withContext(Dispatchers.Main) {
                    statusBanner = "No se pudo leer el .mcpack seleccionado"
                }
                return@launch
            }
            val res = RustCoreBridge.registerOptionalAssetPackSafe(expWorldId, targetPackId, tmpFile.absolutePath)
            val isOk = res.isNotBlank() && !res.contains("\"error\"") && !res.startsWith("Error", ignoreCase = true)
            withContext(Dispatchers.Main) {
                statusBanner = "Pack '$targetPackId' procesado: $res"
                if (isOk) {
                    reconnectNoticeBanner = "Recurso actualizado. Reconecta tu cliente de Minecraft para aplicar las nuevas texturas o audio (no hace falta reiniciar el servidor)."
                }
            }
            refreshLab()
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
            Column(modifier = Modifier.weight(1f)) {
                Text("Laboratorio Experimental (Aislado)", fontWeight = FontWeight.Bold)
                Text(
                    "Solo afecta experimental_worlds/ · Vanilla intacto",
                    style = MaterialTheme.typography.bodySmall
                )
            }
            IconButton(onClick = { showHelpDialog = true }) {
                Icon(
                    imageVector = Icons.AutoMirrored.Filled.HelpOutline,
                    contentDescription = "Ayuda Laboratorio Experimental"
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

        if (reconnectNoticeBanner.isNotBlank()) {
            Card(colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.tertiaryContainer)) {
                Text(
                    text = reconnectNoticeBanner,
                    modifier = Modifier.padding(10.dp),
                    style = MaterialTheme.typography.bodySmall
                )
            }
        }

        // 10 Creative Packs Switches
        Card(modifier = Modifier.fillMaxWidth()) {
            Column(modifier = Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text("10 Packs Creativos Modulares", fontWeight = FontWeight.Bold)
                packs.forEach { pack ->
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.SpaceBetween
                    ) {
                        Column(modifier = Modifier.weight(1f)) {
                            Text(pack.displayName, fontWeight = FontWeight.Medium)
                            Text(
                                "ID: ${pack.packId} · Carga: ${pack.loadLabel}",
                                style = MaterialTheme.typography.bodySmall
                            )
                        }
                        Switch(
                            checked = pack.enabled,
                            onCheckedChange = { next ->
                                packs = packs.map { if (it.packId == pack.packId) it.copy(enabled = next) else it }
                                scope.launch(Dispatchers.IO) {
                                    RustCoreBridge.setExperimentalPackEnabledSafe(expWorldId, pack.packId, next)
                                }
                            }
                        )
                    }
                }
            }
        }

        // Optional Heavy Packs (Deferred)
        Card(modifier = Modifier.fillMaxWidth()) {
            Column(modifier = Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text("Packs Pesados Opcionales (Descargar después)", fontWeight = FontWeight.Bold)
                Text(
                    "APK liviano: 0 audios/texturas embebidas. Importa o descarga bajo demanda.",
                    style = MaterialTheme.typography.bodySmall
                )
                catalog.forEach { item ->
                    Column(
                        modifier = Modifier.fillMaxWidth(),
                        verticalArrangement = Arrangement.spacedBy(4.dp)
                    ) {
                        Text(item.displayName, fontWeight = FontWeight.Medium)
                        val statusText = when (item.status) {
                            AssetInstallStatus.Installed -> "Instalado"
                            AssetInstallStatus.HashMismatch -> "Hash inválido"
                            AssetInstallStatus.NotInstalled -> "No instalado"
                        }
                        Text(
                            "${item.category.uppercase()} · ~${item.estimatedSizeMb} MB · Licencia ${item.license} · Estado: $statusText",
                            style = MaterialTheme.typography.bodySmall
                        )
                        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            OutlinedButton(onClick = {
                                pendingImportPackId = item.packId
                                mcpackPicker.launch(arrayOf("*/*"))
                            }) { Text("Importar .mcpack") }

                            OutlinedButton(onClick = { pendingDownloadPack = item }) {
                                Text("Descargar después")
                            }

                            if (item.status == AssetInstallStatus.Installed) {
                                TextButton(onClick = {
                                    scope.launch(Dispatchers.IO) {
                                        val ok = RustCoreBridge.removeOptionalAssetPackSafe(expWorldId, item.packId)
                                        withContext(Dispatchers.Main) {
                                            statusBanner = if (ok) "Pack '${item.packId}' eliminado" else "No encontrado"
                                            if (ok) {
                                                reconnectNoticeBanner = "Recurso actualizado. Reconecta tu cliente de Minecraft para aplicar las nuevas texturas o audio (no hace falta reiniciar el servidor)."
                                            }
                                        }
                                        refreshLab()
                                    }
                                }) { Text("Eliminar") }
                            }
                        }
                    }
                    HorizontalDivider()
                }
            }
        }

        // Cicada & VoiceConsent
        Card(modifier = Modifier.fillMaxWidth()) {
            Column(modifier = Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text("Cicada (ES / EN) y VoiceConsent", fontWeight = FontWeight.Bold)
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    listOf("es" to "Español", "en" to "English").forEach { (code, label) ->
                        FilterChip(
                            selected = voiceState.langCode == code,
                            onClick = {
                                voiceState = voiceState.copy(langCode = code, purged = false)
                                scope.launch(Dispatchers.IO) {
                                    RustCoreBridge.setCicadaLanguageSafe(voiceState.playerId, code, voiceState.optIn)
                                }
                            },
                            label = { Text(label) }
                        )
                    }
                }
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween
                ) {
                    Text("Opt-in explícito para persistir perfil/voz")
                    Switch(
                        checked = voiceState.optIn,
                        onCheckedChange = { checked ->
                            voiceState = voiceState.copy(optIn = checked, purged = false)
                            scope.launch(Dispatchers.IO) {
                                RustCoreBridge.setCicadaLanguageSafe(voiceState.playerId, voiceState.langCode, checked)
                            }
                        }
                    )
                }
                Button(
                    colors = ButtonDefaults.buttonColors(containerColor = MaterialTheme.colorScheme.error),
                    onClick = {
                        voiceState = applyVoiceConsentPurge(voiceState)
                        scope.launch(Dispatchers.IO) {
                            val ok = RustCoreBridge.purgeVoiceConsentSafe(voiceState.playerId)
                            withContext(Dispatchers.Main) {
                                statusBanner = if (ok) {
                                    "VoiceConsent purgado en RAM y disco"
                                } else {
                                    "VoiceConsent purgado (sin perfil previo en disco)"
                                }
                            }
                        }
                    }
                ) { Text("Purgar VoiceConsent (1 toque)") }
            }
        }
    }

    val dlPack = pendingDownloadPack
    if (dlPack != null) {
        AlertDialog(
            onDismissRequest = { pendingDownloadPack = null },
            title = { Text("Terr PlanGate · Descarga Opcional") },
            text = {
                Text(
                    if (dlPack.downloadUrl != null) {
                        "Se descargará '${dlPack.displayName}' (~${dlPack.estimatedSizeMb} MB, ${dlPack.license}) desde ${dlPack.downloadUrl}."
                    } else {
                        "'${dlPack.displayName}' (~${dlPack.estimatedSizeMb} MB, ${dlPack.license}) no tiene espejo remoto configurado aún; usa 'Importar .mcpack' para instalarlo localmente."
                    }
                )
            },
            confirmButton = {
                TextButton(onClick = { pendingDownloadPack = null }) { Text("Cerrar") }
            }
        )
    }

    if (showHelpDialog) {
        val tier = selectHardwareTier(
            "Auto",
            hardwareReport?.ramTotalMb ?: 4096,
            Runtime.getRuntime().availableProcessors()
        )
        AlertDialog(
            onDismissRequest = { showHelpDialog = false },
            title = { Text("Guía Experimental (${tier.label})") },
            text = { Text(labHelpTextForTier(tier)) },
            confirmButton = {
                TextButton(onClick = { showHelpDialog = false }) { Text("Entendido") }
            }
        )
    }
}
