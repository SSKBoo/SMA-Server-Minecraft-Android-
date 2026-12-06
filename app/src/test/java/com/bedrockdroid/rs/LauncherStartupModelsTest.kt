package com.bedrockdroid.rs

import com.bedrockdroid.rs.model.HardwareTierQuota
import com.bedrockdroid.rs.model.LauncherStartupUiState
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class LauncherStartupModelsTest {
    @Test
    fun startupUiStateOpensReadyWithoutBlockingSplash() {
        val state = LauncherStartupUiState()
        assertFalse(state.isBlockingSplash)
        assertTrue(state.isHydratingBackground)
    }

    @Test
    fun chunkPayloadCacheAndTickingAreaQuotasAlignWithHardwareTier() {
        assertEquals(64, HardwareTierQuota.fromTierName("eco").chunkCacheCapacity)
        assertEquals(2, HardwareTierQuota.fromTierName("eco").maxTickingAreas)

        assertEquals(128, HardwareTierQuota.fromTierName("standard").chunkCacheCapacity)
        assertEquals(4, HardwareTierQuota.fromTierName("standard").maxTickingAreas)

        assertEquals(256, HardwareTierQuota.fromTierName("full").chunkCacheCapacity)
        assertEquals(8, HardwareTierQuota.fromTierName("full").maxTickingAreas)
    }
}
