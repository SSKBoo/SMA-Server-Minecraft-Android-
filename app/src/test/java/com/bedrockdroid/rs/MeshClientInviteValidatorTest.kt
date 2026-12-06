package com.bedrockdroid.rs

import com.bedrockdroid.rs.model.MeshInviteValidator
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.nio.charset.StandardCharsets
import java.util.Base64

class MeshClientInviteValidatorTest {
    @Test
    fun rejectsCorruptBase64AndInvalidFieldsFailClosed() {
        assertTrue(MeshInviteValidator.validateBase64("").isFailure)
        assertTrue(MeshInviteValidator.validateBase64("!!!not-b64!!!").isFailure)

        val shortKeyJson = """{"host_pubkey":"AAAA","psk":"${b64Of(ByteArray(32) { 2 })}","relay_url":"","direct_addr":"127.0.0.1:19150","room_id":"sala"}"""
        assertTrue(MeshInviteValidator.validateBase64(b64Str(shortKeyJson)).isFailure)

        val shortPskJson = """{"host_pubkey":"${b64Of(ByteArray(32) { 1 })}","psk":"BBBB","relay_url":"","direct_addr":"127.0.0.1:19150","room_id":"sala"}"""
        assertTrue(MeshInviteValidator.validateBase64(b64Str(shortPskJson)).isFailure)

        val badAddrJson = """{"host_pubkey":"${b64Of(ByteArray(32) { 1 })}","psk":"${b64Of(ByteArray(32) { 2 })}","relay_url":"","direct_addr":"invalid-addr","room_id":"sala"}"""
        assertTrue(MeshInviteValidator.validateBase64(b64Str(badAddrJson)).isFailure)
    }

    @Test
    fun acceptsValidInviteAndExtractsRoomAndDirectAddr() {
        val validJson = """{"host_pubkey":"${b64Of(ByteArray(32) { 7 })}","psk":"${b64Of(ByteArray(32) { 9 })}","relay_url":"wss://relay.local","direct_addr":"192.168.1.50:19150","room_id":"sala-consolas"}"""
        val res = MeshInviteValidator.validateBase64(b64Str(validJson))
        assertTrue(res.isSuccess)
        val parsed = res.getOrThrow()
        assertEquals("sala-consolas", parsed.roomId)
        assertEquals("192.168.1.50:19150", parsed.directAddr)
    }

    private fun b64Of(bytes: ByteArray): String = Base64.getEncoder().encodeToString(bytes)
    private fun b64Str(text: String): String = b64Of(text.toByteArray(StandardCharsets.UTF_8))
}
