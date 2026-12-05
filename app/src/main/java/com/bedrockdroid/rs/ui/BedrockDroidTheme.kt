package com.bedrockdroid.rs.ui

import androidx.compose.runtime.Composable
import com.bedrockdroid.rs.ui.theme.MinecraftTheme
import com.bedrockdroid.rs.ui.theme.MinecraftThemeKind

@Composable
fun BedrockDroidTheme(
    themeKind: MinecraftThemeKind = MinecraftThemeKind.OVERWORLD,
    content: @Composable () -> Unit
) {
    MinecraftTheme(kind = themeKind, content = content)
}
