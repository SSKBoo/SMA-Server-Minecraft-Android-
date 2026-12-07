package com.bedrockdroid.rs.ui

import android.net.Uri
import android.provider.OpenableColumns
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.Button
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.bedrockdroid.rs.nativebridge.RustCoreBridge
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject

data class JsonPackItemUi(
    val filename: String,
    val id: String,
    val name: String,
    val active: Boolean
)

private fun parsePackList(raw: String): List<JsonPackItemUi> = runCatching {
    val arr = JSONArray(raw)
    List(arr.length()) { i ->
        val o = arr.getJSONObject(i)
        JsonPackItemUi(
            filename = o.optString("filename"),
            id = o.optString("id"),
            name = o.optString("name"),
            active = o.optBoolean("active", false)
        )
    }
}.getOrDefault(emptyList())

@Composable
fun JsonPackSelectorSection(
    title: String,
    area: String,
    defaultExportName: String,
    showApplyButton: Boolean = false
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var packs by remember { mutableStateOf<List<JsonPackItemUi>>(emptyList()) }
    var feedback by remember { mutableStateOf("") }
    var isError by remember { mutableStateOf(false) }

    fun refresh() {
        scope.launch(Dispatchers.IO) {
            val raw = RustCoreBridge.listJsonPacksJsonSafe(area)
            val list = parsePackList(raw)
            withContext(Dispatchers.Main) {
                packs = list
            }
        }
    }

    LaunchedEffect(area) {
        refresh()
    }

    val importLauncher = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.OpenDocument()
    ) { uri: Uri? ->
        if (uri == null) return@rememberLauncherForActivityResult
        scope.launch(Dispatchers.IO) {
            val displayName = runCatching {
                context.contentResolver.query(uri, null, null, null, null)?.use { c ->
                    val idx = c.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                    if (idx >= 0 && c.moveToFirst()) c.getString(idx) else null
                }
            }.getOrNull()?.takeIf { it.isNotBlank() } ?: defaultExportName
            val safeFile = if (displayName.endsWith(".json")) displayName else "$displayName.json"
            val body = runCatching {
                context.contentResolver.openInputStream(uri)?.bufferedReader()?.use { it.readText() }
            }.getOrNull()
            if (body.isNullOrBlank()) {
                withContext(Dispatchers.Main) {
                    isError = true
                    feedback = "No se pudo leer el archivo .json."
                }
                return@launch
            }
            val saveResp = RustCoreBridge.saveJsonPackSafe(area, safeFile, body)
            val err = runCatching { JSONObject(saveResp).optString("error", "") }.getOrDefault("")
            if (err.isNotBlank()) {
                withContext(Dispatchers.Main) {
                    isError = true
                    feedback = "Error de esquema: $err"
                }
            } else {
                RustCoreBridge.selectActiveJsonPackSafe(area, safeFile)
                val list = parsePackList(RustCoreBridge.listJsonPacksJsonSafe(area))
                withContext(Dispatchers.Main) {
                    packs = list
                    isError = false
                    feedback = "Pack '$safeFile' importado y activado."
                }
            }
        }
    }

    val exportLauncher = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.CreateDocument("application/json")
    ) { uri: Uri? ->
        if (uri == null) return@rememberLauncherForActivityResult
        scope.launch(Dispatchers.IO) {
            val activeFile = packs.firstOrNull { it.active }?.filename ?: defaultExportName
            val content = RustCoreBridge.readJsonPackSafe(area, activeFile)
            val err = runCatching { JSONObject(content).optString("error", "") }.getOrDefault("")
            if (err.isNotBlank()) {
                withContext(Dispatchers.Main) {
                    isError = true
                    feedback = err
                }
                return@launch
            }
            val ok = runCatching {
                context.contentResolver.openOutputStream(uri)?.use { out ->
                    out.write(content.toByteArray(Charsets.UTF_8))
                }
                true
            }.getOrDefault(false)
            withContext(Dispatchers.Main) {
                isError = !ok
                feedback = if (ok) "Exportado '$activeFile'." else "Error al escribir archivo."
            }
        }
    }

    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(title, fontWeight = FontWeight.SemiBold, fontSize = 14.sp)
        if (packs.isEmpty()) {
            Text(
                "Sin packs cargados (inicia el servidor o pulsa Recargar).",
                fontSize = 11.sp,
                color = MaterialTheme.colorScheme.onSurfaceVariant
            )
        } else {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(6.dp)
            ) {
                packs.forEach { pack ->
                    FilterChip(
                        selected = pack.active,
                        onClick = {
                            scope.launch(Dispatchers.IO) {
                                val resp = RustCoreBridge.selectActiveJsonPackSafe(area, pack.filename)
                                val err = runCatching { JSONObject(resp).optString("error", "") }.getOrDefault("")
                                val list = parsePackList(RustCoreBridge.listJsonPacksJsonSafe(area))
                                withContext(Dispatchers.Main) {
                                    packs = list
                                    if (err.isNotBlank()) {
                                        isError = true
                                        feedback = err
                                    } else {
                                        isError = false
                                        feedback = "Activo: ${pack.name}"
                                    }
                                }
                            }
                        },
                        label = { Text(pack.name.ifBlank { pack.filename }, fontSize = 11.sp) }
                    )
                }
            }
        }
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(6.dp)
        ) {
            OutlinedButton(
                onClick = { importLauncher.launch(arrayOf("application/json", "text/plain", "*/*")) },
                modifier = Modifier.weight(1f)
            ) { Text("Importar .json", fontSize = 11.sp, maxLines = 1) }

            OutlinedButton(
                onClick = {
                    val activeFile = packs.firstOrNull { it.active }?.filename ?: defaultExportName
                    exportLauncher.launch(activeFile)
                },
                modifier = Modifier.weight(1f)
            ) { Text("Exportar .json", fontSize = 11.sp, maxLines = 1) }

            Button(
                onClick = {
                    scope.launch(Dispatchers.IO) {
                        val resp = RustCoreBridge.reloadJsonPacksSafe()
                        val err = runCatching { JSONObject(resp).optString("error", "") }.getOrDefault("")
                        val list = parsePackList(RustCoreBridge.listJsonPacksJsonSafe(area))
                        withContext(Dispatchers.Main) {
                            packs = list
                            isError = err.isNotBlank()
                            feedback = if (err.isNotBlank()) err else "Packs recargados en caliente."
                        }
                    }
                },
                modifier = Modifier.weight(1f)
            ) {
                Text(if (showApplyButton) "Aplicar" else "Recargar", fontSize = 11.sp, maxLines = 1)
            }
        }
        if (feedback.isNotEmpty()) {
            Text(
                text = feedback,
                fontSize = 11.sp,
                fontFamily = FontFamily.Monospace,
                color = if (isError) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.primary
            )
        }
    }
}
