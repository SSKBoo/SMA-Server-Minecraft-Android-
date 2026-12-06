package com.bedrockdroid.rs.model

enum class AssetInstallStatus {
    NotInstalled,
    Installed,
    HashMismatch;

    companion object {
        fun fromRaw(raw: String?): AssetInstallStatus = when (raw?.trim()) {
            "Installed" -> Installed
            "HashMismatch" -> HashMismatch
            else -> NotInstalled
        }
    }
}

data class CreativePackUi(
    val packId: String,
    val displayName: String,
    val enabled: Boolean,
    val loadLabel: String
)

data class OptionalAssetPackUi(
    val packId: String,
    val displayName: String,
    val category: String,
    val estimatedSizeMb: Int,
    val license: String,
    val expectedSha256: String,
    val downloadUrl: String?,
    val status: AssetInstallStatus
)

data class VoiceConsentState(
    val playerId: String,
    val langCode: String = "es",
    val optIn: Boolean = false,
    val purged: Boolean = false
)

fun defaultCreativePacks10(): List<CreativePackUi> = listOf(
    CreativePackUi("action_fx", "ActionFX Combate (WCAG 2.3.1)", false, "Media"),
    CreativePackUi("living_skies", "Cielos Vivos (Auroras/Meteoros)", false, "Baja-Media"),
    CreativePackUi("boss_arena", "Boss Arena (Utility AI / BT)", false, "Alta"),
    CreativePackUi("living_villages", "Aldeas Vivas (Behavior Trees)", false, "Alta"),
    CreativePackUi("wfc_dungeons", "Mazmorras WFC (Terr PlanGate)", false, "Alta"),
    CreativePackUi("dynamic_events", "Eventos Dinámicos (wf-* + Cicada)", false, "Media"),
    CreativePackUi("relic_items", "Reliquias de Laboratorio", false, "Baja-Media"),
    CreativePackUi("tactical_redstone", "Redstone Táctica", false, "Media"),
    CreativePackUi("biome_audio_hooks", "Biome Audio Hooks (Fallback silencioso)", false, "Baja-Media"),
    CreativePackUi("parkour_trials", "Pruebas de Parkour", false, "Baja-Media")
)

fun defaultOptionalCatalog(): List<OptionalAssetPackUi> = listOf(
    OptionalAssetPackUi(
        packId = "audio_bgm_acestep_mit",
        displayName = "BGM Atmosférico (ACE-Step 1.5 MIT)",
        category = "audio",
        estimatedSizeMb = 38,
        license = "MIT",
        expectedSha256 = "",
        downloadUrl = null,
        status = AssetInstallStatus.NotInstalled
    ),
    OptionalAssetPackUi(
        packId = "audio_sfx_actionfx",
        displayName = "SFX Combate ActionFX",
        category = "audio",
        estimatedSizeMb = 14,
        license = "CC0",
        expectedSha256 = "",
        downloadUrl = null,
        status = AssetInstallStatus.NotInstalled
    ),
    OptionalAssetPackUi(
        packId = "skybox_hd_pack",
        displayName = "Cielos HD Living Skies",
        category = "textures",
        estimatedSizeMb = 24,
        license = "CC0",
        expectedSha256 = "",
        downloadUrl = null,
        status = AssetInstallStatus.NotInstalled
    )
)

fun isWcagFlashQuotaValid(flashesInSecond: Int, fullscreenRed: Boolean): Boolean {
    if (fullscreenRed) return false
    return flashesInSecond in 0..3
}

fun applyVoiceConsentPurge(state: VoiceConsentState): VoiceConsentState =
    state.copy(optIn = false, purged = true)

fun labHelpTextForTier(tier: HardwareTierOption): String {
    val rec = when (tier) {
        HardwareTierOption.ECO -> "Eco: activa máx. 2–3 packs ligeros (ej. parkour_trials, relic_items, biome_audio_hooks). Evita wfc_dungeons + boss_arena simultáneos."
        HardwareTierOption.STANDARD -> "Standard: combina bien action_fx, living_skies, dynamic_events y tactical_redstone sin afectar los 20 TPS Vanilla."
        HardwareTierOption.FULL -> "Full: puedes habilitar los 10 packs creativos incluyendo boss_arena, living_villages y wfc_dungeons."
        HardwareTierOption.AUTO -> "Auto: ajusta los límites automáticamente según la RAM y núcleos del SoC."
    }
    return "$rec\n\nPacks pesados (.mcpack): son 100 % opcionales y nunca se incluyen en el APK ni se descargan automáticamente."
}

fun parseExperimentalPacksJson(raw: String): List<CreativePackUi> {
    val arr = SimpleJson.parse(raw) as? List<*> ?: return emptyList()
    return arr.mapNotNull { item ->
        val o = item as? Map<*, *> ?: return@mapNotNull null
        CreativePackUi(
            packId = o["pack_id"]?.toString().orEmpty(),
            displayName = o["display_name"]?.toString().orEmpty(),
            enabled = o["enabled"] as? Boolean ?: false,
            loadLabel = o["load_label"]?.toString().orEmpty()
        )
    }
}

fun parseOptionalAssetCatalogJson(raw: String): List<OptionalAssetPackUi> {
    val arr = SimpleJson.parse(raw) as? List<*> ?: return emptyList()
    return arr.mapNotNull { item ->
        val o = item as? Map<*, *> ?: return@mapNotNull null
        OptionalAssetPackUi(
            packId = o["pack_id"]?.toString().orEmpty(),
            displayName = o["display_name"]?.toString().orEmpty(),
            category = o["category"]?.toString().orEmpty(),
            estimatedSizeMb = (o["estimated_size_mb"] as? Number)?.toInt() ?: 0,
            license = o["license"]?.toString().orEmpty(),
            expectedSha256 = o["expected_sha256"]?.toString().orEmpty(),
            downloadUrl = o["download_url"]?.toString()?.takeIf { it.isNotBlank() && it != "null" },
            status = AssetInstallStatus.fromRaw(o["status"]?.toString())
        )
    }
}
