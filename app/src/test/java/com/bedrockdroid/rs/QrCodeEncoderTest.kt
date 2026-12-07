package com.bedrockdroid.rs

import com.bedrockdroid.rs.ui.QrCodeEncoder
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.util.Base64

class QrCodeEncoderTest {
    @Test
    fun encodesMeshInviteDeterministicallyWithValidQrStructure() {
        val fakeInviteJson = """{"v":1,"room_id":"bd-room-1234","relay":"192.168.1.50:19150","psk":"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=","exp":1999999999}"""
        val b64 = Base64.getEncoder().encodeToString(fakeInviteJson.toByteArray(Charsets.UTF_8))
        val payload = "bedrockdroid://mesh?invite=$b64"

        val m1 = QrCodeEncoder.encode(payload)
        val m2 = QrCodeEncoder.encode(payload)

        val version = QrCodeEncoder.selectVersion(payload.toByteArray(Charsets.UTF_8).size)
        val expectedCoreSize = 17 + 4 * version
        val expectedSize = expectedCoreSize + 8 // quiet zone 4 en cada lado

        assertEquals(expectedSize, m1.size)
        assertEquals(expectedSize, m1[0].size)

        // Determinista
        for (y in m1.indices) {
            assertTrue("Row $y must match deterministically", m1[y].contentEquals(m2[y]))
        }

        // Quiet zone de 4 módulos en los bordes
        for (i in 0 until expectedSize) {
            for (q in 0 until 4) {
                assertFalse(m1[q][i])
                assertFalse(m1[expectedSize - 1 - q][i])
                assertFalse(m1[i][q])
                assertFalse(m1[i][expectedSize - 1 - q])
            }
        }

        // Finder patterns (top-left, top-right, bottom-left) con offset de quiet zone = 4
        val qz = 4
        fun assertFinderAt(ox: Int, oy: Int) {
            for (dy in 0 until 7) {
                for (dx in 0 until 7) {
                    val expectedDark = dx == 0 || dx == 6 || dy == 0 || dy == 6 || (dx in 2..4 && dy in 2..4)
                    assertEquals("Finder ($ox,$oy) at ($dx,$dy)", expectedDark, m1[oy + dy][ox + dx])
                }
            }
        }
        assertFinderAt(qz, qz)
        assertFinderAt(qz + expectedCoreSize - 7, qz)
        assertFinderAt(qz, qz + expectedCoreSize - 7)

        // Timing patterns (fila 6 y columna 6 del core)
        for (i in 8 until expectedCoreSize - 8) {
            val expectedDark = i % 2 == 0
            assertEquals("Horizontal timing at $i", expectedDark, m1[qz + 6][qz + i])
            assertEquals("Vertical timing at $i", expectedDark, m1[qz + i][qz + 6])
        }
    }
}
