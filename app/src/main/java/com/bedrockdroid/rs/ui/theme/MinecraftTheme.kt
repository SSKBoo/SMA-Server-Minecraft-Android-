package com.bedrockdroid.rs.ui.theme

import android.content.Context
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color

enum class MinecraftThemeKind(
    val label: String,
    val background: Color,
    val surface: Color,
    val accent: Color
) {
    OVERWORLD("Overworld", Color(0xFF121714), Color(0xFF1A221D), Color(0xFF2ECC71)),
    NETHER("Nether", Color(0xFF171111), Color(0xFF241817), Color(0xFFFF6B35)),
    THE_END("The End", Color(0xFF121018), Color(0xFF1D1928), Color(0xFFB388FF)),
    DEEP_DARK("Deep Dark", Color(0xFF0B1215), Color(0xFF122026), Color(0xFF00D2D3)),
    REDSTONE_LAB("Redstone Lab", Color(0xFF151314), Color(0xFF221C1E), Color(0xFFF87171))
}

object MinecraftThemePrefs {
    private const val PREFS_NAME = "bedrockdroid_theme"
    private const val KEY_THEME = "selected_theme"
    private const val KEY_OLED_MODE = "oled_mode"
    private const val KEY_NAV_ICONS_ONLY = "nav_icons_only"

    fun load(context: Context): MinecraftThemeKind {
        val sp = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        val raw = sp.getString(KEY_THEME, MinecraftThemeKind.OVERWORLD.name)
        return runCatching {
            MinecraftThemeKind.valueOf(raw ?: MinecraftThemeKind.OVERWORLD.name)
        }.getOrDefault(MinecraftThemeKind.OVERWORLD)
    }

    fun save(context: Context, kind: MinecraftThemeKind) {
        context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
            .edit()
            .putString(KEY_THEME, kind.name)
            .apply()
    }

    fun loadOledMode(context: Context): Boolean =
        context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
            .getBoolean(KEY_OLED_MODE, false)

    fun saveOledMode(context: Context, enabled: Boolean) {
        context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
            .edit()
            .putBoolean(KEY_OLED_MODE, enabled)
            .apply()
    }

    fun loadNavIconsOnly(context: Context): Boolean =
        context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
            .getBoolean(KEY_NAV_ICONS_ONLY, true)

    fun saveNavIconsOnly(context: Context, iconsOnly: Boolean) {
        context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
            .edit()
            .putBoolean(KEY_NAV_ICONS_ONLY, iconsOnly)
            .apply()
    }
}

@Composable
fun MinecraftTheme(
    kind: MinecraftThemeKind = MinecraftThemeKind.OVERWORLD,
    oledMode: Boolean = false,
    content: @Composable () -> Unit
) {
    val bgColor = if (oledMode) Color(0xFF000000) else kind.background
    val surfaceColor = if (oledMode) Color(0xFF0A0A0A) else kind.surface
    val variantColor = if (oledMode) Color(0xFF121212) else kind.surface
    val scheme = darkColorScheme(
        primary = kind.accent,
        onPrimary = Color(0xFF090D0B),
        primaryContainer = surfaceColor,
        onPrimaryContainer = kind.accent,
        secondary = kind.accent.copy(alpha = 0.85f),
        onSecondary = Color(0xFF090D0B),
        background = bgColor,
        onBackground = Color(0xFFE2E8F0),
        surface = surfaceColor,
        onSurface = Color(0xFFE2E8F0),
        surfaceVariant = variantColor,
        onSurfaceVariant = Color(0xFF94A3B8),
        outline = Color(0xFF334155),
        error = Color(0xFFEF4444),
        onError = Color(0xFF1A0707)
    )
    MaterialTheme(
        colorScheme = scheme,
        content = content
    )
}
