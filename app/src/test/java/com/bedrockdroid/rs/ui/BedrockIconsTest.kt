package com.bedrockdroid.rs.ui

import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Fuerza la evaluacion de los 36 `ImageVector` (todos son `by lazy`) para detectar
 * `IllegalArgumentException` de `addPathNodes` antes de abrir una pantalla.
 */
class BedrockIconsTest {
    @Test
    fun allBedrockIconsParseWithoutIllegalArgument() {
        val icons = listOf(
            BedrockIcons.AccountCircle,
            BedrockIcons.Add,
            BedrockIcons.ArrowBack,
            BedrockIcons.Build,
            BedrockIcons.Check,
            BedrockIcons.CheckCircle,
            BedrockIcons.Close,
            BedrockIcons.ContentCopy,
            BedrockIcons.ContentPaste,
            BedrockIcons.Delete,
            BedrockIcons.Fullscreen,
            BedrockIcons.FullscreenExit,
            BedrockIcons.HelpOutline,
            BedrockIcons.History,
            BedrockIcons.Home,
            BedrockIcons.Hub,
            BedrockIcons.Info,
            BedrockIcons.Person,
            BedrockIcons.PhoneAndroid,
            BedrockIcons.PlayArrow,
            BedrockIcons.PowerSettingsNew,
            BedrockIcons.Public,
            BedrockIcons.QrCode2,
            BedrockIcons.QrCodeScanner,
            BedrockIcons.Router,
            BedrockIcons.Science,
            BedrockIcons.Search,
            BedrockIcons.Send,
            BedrockIcons.Settings,
            BedrockIcons.Share,
            BedrockIcons.SportsEsports,
            BedrockIcons.Stop,
            BedrockIcons.VpnKey,
            BedrockIcons.Warning,
            BedrockIcons.Wifi,
            BedrockIcons.WifiOff,
        )

        assertEquals(36, icons.size)
        icons.forEach { vector ->
            assertEquals(24.dp, vector.defaultWidth)
            assertEquals(24.dp, vector.defaultHeight)
            assertEquals(24f, vector.viewportWidth, 0f)
            assertEquals(24f, vector.viewportHeight, 0f)
            assertTrue("${vector.name} sin nodos", vector.root.iterator().hasNext())
        }
    }
}
