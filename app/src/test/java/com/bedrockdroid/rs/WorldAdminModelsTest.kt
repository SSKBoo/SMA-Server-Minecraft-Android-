package com.bedrockdroid.rs

import com.bedrockdroid.rs.model.HardwareTierOption
import com.bedrockdroid.rs.model.LauncherPrefs
import com.bedrockdroid.rs.model.isAdminActionAllowed
import com.bedrockdroid.rs.model.mergeServerPropertiesIntoConfig
import com.bedrockdroid.rs.model.parseConfiguredHardwareTier
import com.bedrockdroid.rs.model.parseMcworldPlanJson
import com.bedrockdroid.rs.model.requiredOpLevel
import com.bedrockdroid.rs.model.selectHardwareTier
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class WorldAdminModelsTest {
    @Test
    fun hardwareTierSelectionResolvesAutoAndExplicitProfiles() {
        assertEquals(HardwareTierOption.ECO, selectHardwareTier("Auto", ramMb = 3072, cpuCores = 4))
        assertEquals(HardwareTierOption.STANDARD, selectHardwareTier("Auto", ramMb = 6144, cpuCores = 6))
        assertEquals(HardwareTierOption.FULL, selectHardwareTier("Auto", ramMb = 12288, cpuCores = 8))
        assertEquals(HardwareTierOption.ECO, selectHardwareTier("eco", ramMb = 12288, cpuCores = 8))
        assertEquals(HardwareTierOption.FULL, selectHardwareTier("Full", ramMb = 2048, cpuCores = 2))
    }

    @Test
    fun terrPlanGateParsesObserverJsonCorrectly() {
        val raw = """
            {
              "valid": true,
              "world_name": "Survival Isla",
              "target_world_id": "Survival_Isla",
              "chunks_detected": 42,
              "size_bytes": 1048576,
              "entry_count": 18,
              "warnings": ["El mundo ya existe; se creará backup previo"],
              "backup_required": true
            }
        """.trimIndent()
        val plan = parseMcworldPlanJson(raw)
        assertTrue(plan.valid)
        assertEquals("Survival Isla", plan.worldName)
        assertEquals("Survival_Isla", plan.targetWorldId)
        assertEquals(42, plan.chunksDetected)
        assertEquals(1048576L, plan.sizeBytes)
        assertEquals(18, plan.entryCount)
        assertTrue(plan.backupRequired)
        assertEquals(1, plan.warnings.size)
    }

    @Test
    fun adminPermissionLevelsValidate0To4Correctly() {
        assertEquals(0, requiredOpLevel("/help"))
        assertEquals(1, requiredOpLevel("/say Hola"))
        assertEquals(2, requiredOpLevel("/gamemode creative"))
        assertEquals(3, requiredOpLevel("/kick Steve"))
        assertEquals(4, requiredOpLevel("/stop"))

        assertTrue(isAdminActionAllowed(0, "/help"))
        assertFalse(isAdminActionAllowed(0, "/gamemode creative"))
        assertTrue(isAdminActionAllowed(2, "/gamemode creative"))
        assertFalse(isAdminActionAllowed(2, "/kick Steve"))
        assertTrue(isAdminActionAllowed(3, "/kick Steve"))
        assertFalse(isAdminActionAllowed(3, "/stop"))
        assertTrue(isAdminActionAllowed(4, "/stop"))
    }

    @Test
    fun parseConfiguredHardwareTierHydratesExplicitAndFallbackValues() {
        assertEquals(
            HardwareTierOption.FULL,
            parseConfiguredHardwareTier("""{"configured_tier":"Full","effective_tier":"Eco"}""")
        )
        assertEquals(
            HardwareTierOption.STANDARD,
            parseConfiguredHardwareTier("""{"effective_tier":"Standard"}""")
        )
        assertEquals(null, parseConfiguredHardwareTier("{}"))
    }

    @Test
    fun mergeServerPropertiesIntoConfigSyncsNameAndJavaPortSafely() {
        val base = LauncherPrefs.defaultConfig()
        val synced = mergeServerPropertiesIntoConfig(
            current = base,
            propsJson = """{"server_name":"Mi Reino ARM64","java_port":25575}""",
            allowJavaPortUpdate = true
        )
        assertEquals("Mi Reino ARM64", synced.serverName)
        assertEquals(25575, synced.javaPort)

        val runningLocked = mergeServerPropertiesIntoConfig(
            current = base,
            propsJson = """{"server_name":"Nombre En Vivo","java_port":25575}""",
            allowJavaPortUpdate = false
        )
        assertEquals("Nombre En Vivo", runningLocked.serverName)
        assertEquals(base.javaPort, runningLocked.javaPort)

        val invalidPortIgnored = mergeServerPropertiesIntoConfig(
            current = base,
            propsJson = """{"server_name":"Valido","java_port":80}""",
            allowJavaPortUpdate = true
        )
        assertEquals("Valido", invalidPortIgnored.serverName)
        assertEquals(base.javaPort, invalidPortIgnored.javaPort)
    }
}
