package com.bedrockdroid.rs

import com.bedrockdroid.rs.model.AssetInstallStatus
import com.bedrockdroid.rs.model.VoiceConsentState
import com.bedrockdroid.rs.model.applyVoiceConsentPurge
import com.bedrockdroid.rs.model.defaultCreativePacks10
import com.bedrockdroid.rs.model.defaultOptionalCatalog
import com.bedrockdroid.rs.model.isWcagFlashQuotaValid
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ExperimentalLabModelsTest {
    @Test
    fun tenCreativePacksStartDisabledByDefault() {
        val packs = defaultCreativePacks10()
        assertEquals(10, packs.size)
        assertTrue(packs.all { !it.enabled })
    }

    @Test
    fun optionalHeavyPacksStartNotInstalledWithZeroAutoDownloads() {
        val catalog = defaultOptionalCatalog()
        assertEquals(3, catalog.size)
        assertTrue(catalog.all { it.status == AssetInstallStatus.NotInstalled })
        assertTrue(catalog.all { it.downloadUrl == null })
    }

    @Test
    fun wcagFlashQuotaEnforcesMax3PerSecondAndBlocksFullscreenRed() {
        assertTrue(isWcagFlashQuotaValid(0, fullscreenRed = false))
        assertTrue(isWcagFlashQuotaValid(3, fullscreenRed = false))
        assertFalse(isWcagFlashQuotaValid(4, fullscreenRed = false))
        assertFalse(isWcagFlashQuotaValid(1, fullscreenRed = true))
    }

    @Test
    fun voiceConsentPurgeClearsOptInAndMarksPurged() {
        val initial = VoiceConsentState(playerId = "Steve", langCode = "en", optIn = true, purged = false)
        val purged = applyVoiceConsentPurge(initial)
        assertFalse(purged.optIn)
        assertTrue(purged.purged)
        assertEquals("Steve", purged.playerId)
    }
}
