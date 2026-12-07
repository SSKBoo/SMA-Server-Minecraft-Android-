package com.bedrockdroid.rs.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.util.Base64

class QrCodeEncoderTest {
    @Test
    fun encodesDeepLinkWithValidFindersDarkModuleAndBchFormatInfo() {
        val payload = "bedrockdroid://mesh?invite=eyJyb29tIjoiYWJjIn0%3D"
        val matrix = QrCodeEncoder.encode(payload)
        val qz = 4
        val coreSize = matrix.size - qz * 2

        assertEquals(matrix.size, matrix[0].size)

        // Quiet zone de 4 módulos
        for (i in 0 until matrix.size) {
            for (q in 0 until qz) {
                assertFalse(matrix[q][i])
                assertFalse(matrix[matrix.size - 1 - q][i])
                assertFalse(matrix[i][q])
                assertFalse(matrix[i][matrix.size - 1 - q])
            }
        }

        // Finder patterns 7x7 en (0,0), (coreSize-7, 0), (0, coreSize-7)
        fun assertFinderAt(ox: Int, oy: Int) {
            for (dy in 0 until 7) {
                for (dx in 0 until 7) {
                    val expectedDark = dx == 0 || dx == 6 || dy == 0 || dy == 6 || (dx in 2..4 && dy in 2..4)
                    assertEquals("Finder ($ox,$oy) at ($dx,$dy)", expectedDark, matrix[qz + oy + dy][qz + ox + dx])
                }
            }
        }
        assertFinderAt(0, 0)
        assertFinderAt(coreSize - 7, 0)
        assertFinderAt(0, coreSize - 7)

        // Dark module en (8, coreSize - 8)
        assertTrue("Dark module must be true", matrix[qz + coreSize - 8][qz + 8])

        // Copia 1 de format info: col 8 filas 0..5,7,8 + fila 8 cols 7,5..0
        var copy1 = 0
        for (i in 0..5) {
            if (matrix[qz + i][qz + 8]) copy1 = copy1 or (1 shl i)
        }
        if (matrix[qz + 7][qz + 8]) copy1 = copy1 or (1 shl 6)
        if (matrix[qz + 8][qz + 8]) copy1 = copy1 or (1 shl 7)
        if (matrix[qz + 8][qz + 7]) copy1 = copy1 or (1 shl 8)
        for (i in 9..14) {
            if (matrix[qz + 8][qz + 14 - i]) copy1 = copy1 or (1 shl i)
        }

        // Copia 2 de format info: fila 8 cols coreSize-1..coreSize-8 + col 8 filas coreSize-7..coreSize-1
        var copy2 = 0
        for (i in 0..5) {
            if (matrix[qz + 8][qz + coreSize - 1 - i]) copy2 = copy2 or (1 shl i)
        }
        if (matrix[qz + 8][qz + coreSize - 7]) copy2 = copy2 or (1 shl 6)
        if (matrix[qz + 8][qz + coreSize - 8]) copy2 = copy2 or (1 shl 7)
        if (matrix[qz + coreSize - 7][qz + 8]) copy2 = copy2 or (1 shl 8)
        for (i in 9..14) {
            if (matrix[qz + coreSize - 15 + i][qz + 8]) copy2 = copy2 or (1 shl i)
        }

        assertEquals("Both format info copies must be identical", copy1, copy2)

        // Desenmascarar con 0x5412 y verificar ECC Level L (0b01) + resto BCH(15,5) == 0
        val unmasked = copy1 xor 0x5412
        val eccLevel = (unmasked ushr 13) and 0b11
        assertEquals("ECC Level must be L (0b01)", 0b01, eccLevel)

        var rem = unmasked
        for (bit in 14 downTo 10) {
            if (((rem ushr bit) and 1) == 1) {
                rem = rem xor (0x537 shl (bit - 10))
            }
        }
        assertEquals("BCH(15,5) remainder must be 0", 0, rem)
    }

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
