package com.bedrockdroid.rs.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.net.URLEncoder
import java.nio.charset.StandardCharsets
import java.util.Base64

class MeshInviteValidatorTest {
    private fun sampleStandardInvite(): String {
        val keyBytes = ByteArray(32) { i -> (i * 7 + 3).toByte() }
        val pskBytes = ByteArray(32) { i -> (i * 11 + 5).toByte() }
        // Bytes elegidos para producir '+' y '/' en Base64 estándar
        keyBytes[0] = 0xFB.toByte()
        keyBytes[1] = 0xFF.toByte()
        val pubB64 = Base64.getEncoder().encodeToString(keyBytes)
        val pskB64 = Base64.getEncoder().encodeToString(pskBytes)
        val json = """{"host_pubkey":"$pubB64","psk":"$pskB64","direct_addr":"192.168.1.50:19150","relay_url":"","room_id":"sala-47b>?"}"""
        return Base64.getEncoder().encodeToString(json.toByteArray(StandardCharsets.UTF_8))
    }

    @Test
    fun acceptsStandardUrlSafeWhitespaceAndDeepLinkInvites() {
        val standard = sampleStandardInvite()
        assertTrue(standard.contains("+") || standard.contains("/") || standard.contains("="))

        // a) Base64 estándar con padding '='
        val resA = MeshInviteValidator.validateBase64(standard)
        assertTrue("Standard Base64 should pass: $resA", resA.isSuccess)
        assertEquals("sala-47b>?", resA.getOrThrow().roomId)

        // b) Base64 URL-safe ('-' y '_') sin padding
        val urlSafe = standard.replace('+', '-').replace('/', '_').trimEnd('=')
        val resB = MeshInviteValidator.validateBase64(urlSafe)
        assertTrue("URL-safe Base64 without padding should pass: $resB", resB.isSuccess)
        assertEquals(standard, resB.getOrThrow().normalizedInviteB64)

        // c) Token con saltos de línea y espacios
        val withSpaces = standard.chunked(12).joinToString("\n  ")
        val resC = MeshInviteValidator.validateBase64(withSpaces)
        assertTrue("Whitespace/newline token should pass: $resC", resC.isSuccess)
        assertEquals(standard, resC.getOrThrow().normalizedInviteB64)

        // d) Deep-link completo URL-encoded y con '+' convertido a espacio
        val encoded = URLEncoder.encode(standard, "UTF-8")
        val deepLink = "bedrockdroid://mesh?invite=$encoded&source=qr"
        val resD1 = MeshInviteValidator.validateBase64(deepLink)
        assertTrue("URL-encoded deep-link should pass: $resD1", resD1.isSuccess)
        assertEquals(standard, resD1.getOrThrow().normalizedInviteB64)

        val plusAsSpaceDeepLink = "bedrockdroid://mesh?invite=${standard.replace('+', ' ')}"
        val resD2 = MeshInviteValidator.validateBase64(plusAsSpaceDeepLink)
        assertTrue("Deep-link with '+' turned into space should pass: $resD2", resD2.isSuccess)
        assertEquals(standard, resD2.getOrThrow().normalizedInviteB64)
    }
}
