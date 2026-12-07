package com.bedrockdroid.rs.ui

import android.app.Activity
import android.content.Intent
import android.widget.Toast
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Share
import androidx.compose.material.icons.filled.Warning
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.bedrockdroid.rs.crash.CrashHandler
import com.bedrockdroid.rs.crash.CrashLogFileManager
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

@Composable
fun CrashScreen(
    onCrashCleared: () -> Unit = {},
    modifier: Modifier = Modifier
) {
    val context = LocalContext.current
    val coroutineScope = rememberCoroutineScope()
    val protectionEnabled by CrashHandler.protectionEnabled.collectAsState()
    val crashLogText by CrashHandler.crashLogContent.collectAsState()
    val hasPendingCrash by CrashHandler.hasPendingCrash.collectAsState()
    val crashFile = remember(context) { CrashLogFileManager.getCrashLogFile(context) }

    val vScroll = rememberScrollState()
    val hScroll = rememberScrollState()

    val exportLauncher = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.StartActivityForResult()
    ) { result ->
        try {
            if (result.resultCode == Activity.RESULT_OK) {
                val uri = result.data?.data ?: return@rememberLauncherForActivityResult
                coroutineScope.launch {
                    val exportResult = withContext(Dispatchers.IO) {
                        CrashLogFileManager.exportCrashLogToUri(context, uri)
                    }
                    exportResult
                        .onSuccess { bytes ->
                            Toast.makeText(
                                context,
                                "Log de error exportado ($bytes bytes)",
                                Toast.LENGTH_LONG
                            ).show()
                        }
                        .onFailure { err ->
                            Toast.makeText(
                                context,
                                "Error al exportar: ${err.message}",
                                Toast.LENGTH_LONG
                            ).show()
                        }
                }
            }
        } catch (oom: OutOfMemoryError) {
            CrashHandler.logCriticalThrowable(context, "CrashScreen.export", oom)
        } catch (t: Throwable) {
            CrashHandler.logCriticalThrowable(context, "CrashScreen.export", t)
        }
    }

    LaunchedEffect(Unit) {
        try {
            withContext(Dispatchers.IO) {
                CrashHandler.refreshState(context)
            }
        } catch (oom: OutOfMemoryError) {
            CrashHandler.logCriticalThrowable(context, "CrashScreen.LaunchedEffect", oom)
        } catch (t: Throwable) {
            CrashHandler.logCriticalThrowable(context, "CrashScreen.LaunchedEffect", t)
        }
    }

    Column(
        modifier = modifier
            .fillMaxSize()
            .padding(12.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp)
    ) {
        Card(
            colors = CardDefaults.cardColors(
                containerColor = if (hasPendingCrash) Color(0xFF3B1219) else if (protectionEnabled) Color(0xFF3B2A09) else MaterialTheme.colorScheme.surfaceVariant,
                contentColor = MaterialTheme.colorScheme.onSurface
            ),
            border = androidx.compose.foundation.BorderStroke(
                1.dp,
                if (hasPendingCrash) Color(0xFFEF4444) else if (protectionEnabled) Color(0xFFF59E0B) else MaterialTheme.colorScheme.outline
            )
        ) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(12.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp)
            ) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp)
                ) {
                    Icon(
                        imageVector = Icons.Default.Warning,
                        contentDescription = null,
                        tint = if (hasPendingCrash) Color(0xFFF87171) else if (protectionEnabled) Color(0xFFFBBF24) else MaterialTheme.colorScheme.onSurfaceVariant
                    )
                    Text(
                        text = when {
                            hasPendingCrash -> "Registro de Crash / Panic Detectado"
                            protectionEnabled -> "Protección ACTIVA (Solo Pruebas)"
                            else -> "Protección Desactivada (Uso Normal)"
                        },
                        fontWeight = FontWeight.Bold,
                        fontSize = 14.sp,
                        color = if (hasPendingCrash) Color(0xFFFCA5A5) else MaterialTheme.colorScheme.onSurface
                    )
                }
                Text(
                    text = if (protectionEnabled) {
                        "Modo pruebas activo: catch_unwind, set_hook y Kotlin/OOM guardan los errores en ${crashFile.absolutePath} (sin interceptar SIGSEGV de ART)"
                    } else {
                        "Desactivada para no guardar todo siempre en disco. Pulsa el botón solo cuando quieras hacer pruebas."
                    },
                    fontSize = 11.sp,
                    color = MaterialTheme.colorScheme.onSurfaceVariant
                )

                Button(
                    onClick = {
                        try {
                            val next = !protectionEnabled
                            CrashHandler.setProtectionEnabled(context, next)
                            Toast.makeText(
                                context,
                                if (next) {
                                    "Protección de pruebas ACTIVADA: capturando Rust Panics y excepciones Kotlin/OOM en crash_log.txt (sin interceptar SIGSEGV de ART)"
                                } else {
                                    "Protección de pruebas DESACTIVADA: modo normal sin guardado"
                                },
                                Toast.LENGTH_SHORT
                            ).show()
                        } catch (oom: OutOfMemoryError) {
                            CrashHandler.logCriticalThrowable(context, "CrashScreen.toggleProtection", oom)
                        } catch (t: Throwable) {
                            CrashHandler.logCriticalThrowable(context, "CrashScreen.toggleProtection", t)
                        }
                    },
                    modifier = Modifier.fillMaxWidth(),
                    colors = ButtonDefaults.buttonColors(
                        containerColor = if (protectionEnabled) Color(0xFFB45309) else Color(0xFF047857)
                    )
                ) {
                    Text(
                        text = if (protectionEnabled) {
                            "Desactivar Protección (Solo Pruebas ACTIVA)"
                        } else {
                            "Activar Protección (Solo Pruebas)"
                        },
                        fontSize = 12.sp,
                        fontWeight = FontWeight.SemiBold
                    )
                }

                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp)
                ) {
                    Button(
                        onClick = {
                            try {
                                val intent = Intent(Intent.ACTION_CREATE_DOCUMENT).apply {
                                    addCategory(Intent.CATEGORY_OPENABLE)
                                    type = "text/plain"
                                    putExtra(Intent.EXTRA_TITLE, "BedrockDroid_Crash_Log.txt")
                                }
                                exportLauncher.launch(intent)
                            } catch (oom: OutOfMemoryError) {
                                CrashHandler.logCriticalThrowable(context, "CrashScreen.exportClick", oom)
                            } catch (t: Throwable) {
                                CrashHandler.logCriticalThrowable(context, "CrashScreen.exportClick", t)
                            }
                        },
                        modifier = Modifier.weight(1f),
                        colors = ButtonDefaults.buttonColors(containerColor = Color(0xFF0F172A))
                    ) {
                        Icon(Icons.Default.Share, contentDescription = null, modifier = Modifier.size(16.dp))
                        Spacer(Modifier.width(6.dp))
                        Text("Exportar Log de Error", fontSize = 12.sp)
                    }

                    OutlinedButton(
                        onClick = {
                            coroutineScope.launch {
                                try {
                                    withContext(Dispatchers.IO) {
                                        CrashHandler.clearLogs(context)
                                    }
                                    onCrashCleared()
                                    Toast.makeText(context, "Archivos crash_log.txt y logcat_pipe.log limpiados", Toast.LENGTH_SHORT).show()
                                } catch (oom: OutOfMemoryError) {
                                    CrashHandler.logCriticalThrowable(context, "CrashScreen.clearLogs", oom)
                                } catch (t: Throwable) {
                                    CrashHandler.logCriticalThrowable(context, "CrashScreen.clearLogs", t)
                                }
                            }
                        },
                        enabled = true
                    ) {
                        Icon(Icons.Default.Delete, contentDescription = null, modifier = Modifier.size(16.dp))
                        Spacer(Modifier.width(4.dp))
                        Text("Limpiar Log", fontSize = 12.sp)
                    }
                }
            }
        }

        Box(
            modifier = Modifier
                .weight(1f)
                .fillMaxWidth()
                .clip(RoundedCornerShape(12.dp))
                .background(Color(0xFF090D16))
                .border(1.dp, Color(0xFF1E293B), RoundedCornerShape(12.dp))
                .padding(12.dp)
        ) {
            SelectionContainer {
                Text(
                    text = crashLogText.ifBlank {
                        "No se han registrado crashes ni pánicos nativos en crash_log.txt.\n\nLa protección inicia DESACTIVADA para no guardar todo continuamente. Activa el botón \"Activar Protección (Solo Pruebas)\" antes de probar la conexión cuando quieras capturar un Rust Panic en crash_log.txt."
                    },
                    fontFamily = FontFamily.Monospace,
                    fontSize = 11.sp,
                    lineHeight = 16.sp,
                    color = if (hasPendingCrash) Color(0xFFFCA5A5) else Color(0xFFCBD5E1),
                    softWrap = false,
                    modifier = Modifier
                        .fillMaxSize()
                        .verticalScroll(vScroll)
                        .horizontalScroll(hScroll)
                )
            }
        }
    }
}
