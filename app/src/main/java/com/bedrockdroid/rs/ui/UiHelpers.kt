package com.bedrockdroid.rs.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.HelpOutline
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.json.JSONArray
import java.io.File

@Composable
fun HelpTooltipIcon(
    title: String,
    explanation: String,
    modifier: Modifier = Modifier
) {
    var open by remember { mutableStateOf(false) }
    IconButton(
        onClick = { open = true },
        modifier = modifier.size(28.dp)
    ) {
        Icon(
            imageVector = Icons.AutoMirrored.Filled.HelpOutline,
            contentDescription = "Ayuda: $title",
            tint = MaterialTheme.colorScheme.primary,
            modifier = Modifier.size(18.dp)
        )
    }
    if (open) {
        AlertDialog(
            onDismissRequest = { open = false },
            title = { Text(title, fontWeight = FontWeight.Bold) },
            text = { Text(explanation, fontSize = 13.sp) },
            confirmButton = {
                TextButton(onClick = { open = false }) { Text("Entendido") }
            }
        )
    }
}

@Composable
fun StatusBadge(
    text: String,
    containerColor: Color,
    contentColor: Color,
    modifier: Modifier = Modifier
) {
    Surface(
        color = containerColor,
        shape = RoundedCornerShape(6.dp),
        modifier = modifier
    ) {
        Text(
            text = text,
            color = contentColor,
            fontSize = 10.sp,
            fontWeight = FontWeight.Bold,
            modifier = Modifier.padding(horizontal = 6.dp, vertical = 2.dp)
        )
    }
}

data class MeshOnlinePlayerUi(
    val name: String,
    val addr: String,
    val x: Double,
    val y: Double,
    val z: Double
)

fun parseMeshOnlinePlayersJson(raw: String): List<MeshOnlinePlayerUi> = runCatching {
    val arr = JSONArray(raw)
    List(arr.length()) { i ->
        val obj = arr.getJSONObject(i)
        MeshOnlinePlayerUi(
            name = obj.optString("name", "Jugador"),
            addr = obj.optString("addr", ""),
            x = obj.optDouble("x", 0.0),
            y = obj.optDouble("y", 64.0),
            z = obj.optDouble("z", 0.0)
        )
    }
}.getOrDefault(emptyList())

@Composable
fun OnlinePlayersDialog(
    playersJson: String,
    onOp: (String) -> Unit,
    onKick: (String) -> Unit,
    onDismiss: () -> Unit
) {
    val players = remember(playersJson) { parseMeshOnlinePlayersJson(playersJson) }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Jugadores conectados (${players.size})", fontWeight = FontWeight.Bold) },
        text = {
            if (players.isEmpty()) {
                Text("No hay jugadores conectados en este momento.", fontSize = 13.sp)
            } else {
                LazyColumn(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    items(players) { p ->
                        Surface(
                            color = MaterialTheme.colorScheme.surfaceVariant,
                            shape = RoundedCornerShape(8.dp),
                            modifier = Modifier.fillMaxWidth()
                        ) {
                            Column(modifier = Modifier.padding(10.dp)) {
                                Text(p.name, fontWeight = FontWeight.SemiBold, fontSize = 14.sp)
                                Text(
                                    "Pos: (${p.x.toInt()}, ${p.y.toInt()}, ${p.z.toInt()}) · ${p.addr}",
                                    fontSize = 11.sp,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant
                                )
                                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                    OutlinedButton(onClick = { onOp(p.name) }) {
                                        Text("OP 4", fontSize = 11.sp)
                                    }
                                    OutlinedButton(onClick = { onKick(p.name) }) {
                                        Text("Expulsar", fontSize = 11.sp)
                                    }
                                }
                            }
                        }
                    }
                }
            }
        },
        confirmButton = {
            TextButton(onClick = onDismiss) { Text("Cerrar") }
        }
    )
}

fun copyUriToTempFile(context: android.content.Context, uri: android.net.Uri, targetName: String): File? =
    runCatching {
        val dest = File(context.cacheDir, targetName)
        context.contentResolver.openInputStream(uri)?.use { input ->
            dest.outputStream().use { out -> input.copyTo(out) }
        }
        dest.takeIf { it.exists() && it.length() > 0L }
    }.getOrNull()
