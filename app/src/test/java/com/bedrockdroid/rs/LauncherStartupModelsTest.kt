package com.bedrockdroid.rs

import com.bedrockdroid.rs.model.HardwareTierQuota
import com.bedrockdroid.rs.model.LauncherStartupUiState
import com.bedrockdroid.rs.model.ServerRuntimeState
import com.bedrockdroid.rs.model.resolveMeshPlayPort
import com.bedrockdroid.rs.security.BiometricAuthManager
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

    @Test
    fun resolveMeshPlayPortSurvivesTabSwitchAndUsesClientPortWhenActive() {
        ServerRuntimeState.setActiveClientMeshPort(null)
        assertEquals(
            19132,
            resolveMeshPlayPort(
                meshRole = "off",
                meshStatusPort = 19134,
                storedClientMeshPort = 19134,
                bedrockPort = 19132,
                serverRunning = true
            )
        )
        assertEquals(
            19134,
            resolveMeshPlayPort(
                meshRole = "client",
                meshStatusPort = 19134,
                storedClientMeshPort = null,
                bedrockPort = 19132,
                serverRunning = true
            )
        )
        ServerRuntimeState.setActiveClientMeshPort(19134)
        assertEquals(
            19134,
            resolveMeshPlayPort(
                meshRole = "client",
                meshStatusPort = null,
                storedClientMeshPort = ServerRuntimeState.activeClientMeshPort.value,
                bedrockPort = 19132,
                serverRunning = false
            )
        )
        ServerRuntimeState.setActiveClientMeshPort(null)
        assertEquals(
            19134,
            resolveMeshPlayPort(
                meshRole = "client",
                meshStatusPort = null,
                storedClientMeshPort = null,
                bedrockPort = 19132,
                serverRunning = true
            )
        )
    }

    @Test
    fun biometricAuthBypassesInDebugAndDefaultsOffInRelease() {
        assertTrue(BiometricAuthManager.shouldBypassAuth(isDebugBuild = true, lockEnabled = false, forcePrompt = false))
        assertTrue(BiometricAuthManager.shouldBypassAuth(isDebugBuild = true, lockEnabled = true, forcePrompt = true))
        assertTrue(BiometricAuthManager.shouldBypassAuth(isDebugBuild = false, lockEnabled = false, forcePrompt = false))
        assertFalse(BiometricAuthManager.shouldBypassAuth(isDebugBuild = false, lockEnabled = true, forcePrompt = false))
        assertFalse(BiometricAuthManager.shouldBypassAuth(isDebugBuild = false, lockEnabled = false, forcePrompt = true))
    }

    @Test
    fun meshPlayPortFallsBackBelowWhenPlusTwoOverflows() {
        val nearTop = resolveMeshPlayPort(
            meshRole = "client",
            meshStatusPort = null,
            storedClientMeshPort = null,
            bedrockPort = 65534,
            serverRunning = true
        )
        assertEquals(65532, nearTop)
        assertTrue(nearTop in 1024..65535)

        val top = resolveMeshPlayPort(
            meshRole = "client",
            meshStatusPort = null,
            storedClientMeshPort = null,
            bedrockPort = 65535,
            serverRunning = true
        )
        assertEquals(65533, top)
        assertTrue(top in 1024..65535)
    }

    @Test
    fun destructiveConfirmationNeverForcesPromptWithoutLock() {
        // Release sin bloqueo: sin prompt biometrico; la UI pide confirmacion explicita.
        assertTrue(BiometricAuthManager.shouldBypassAuth(isDebugBuild = false, lockEnabled = false, forcePrompt = false))
        // Release con bloqueo: se mantiene el prompt.
        assertFalse(BiometricAuthManager.shouldBypassAuth(isDebugBuild = false, lockEnabled = true, forcePrompt = false))
        // Debug: bypass automatico incluso con bloqueo (bots/agy).
        assertTrue(BiometricAuthManager.shouldBypassAuth(isDebugBuild = true, lockEnabled = true, forcePrompt = false))
    }
}
