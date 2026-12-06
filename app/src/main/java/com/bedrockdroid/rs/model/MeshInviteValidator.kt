package com.bedrockdroid.rs.model

import java.net.InetAddress
import java.nio.charset.StandardCharsets
import java.util.Base64

data class ParsedMeshInvite(
    val hostPubkeyB64: String,
    val pskB64: String,
    val relayUrl: String,
    val directAddr: String,
    val roomId: String
)

object MeshInviteValidator {
    fun validateBase64(rawInvite: String): Result<ParsedMeshInvite> {
        val trimmed = rawInvite.trim()
        if (trimmed.isEmpty()) {
            return Result.failure(IllegalArgumentException("Invitación vacía"))
        }
        val decodedBytes = runCatching { Base64.getDecoder().decode(trimmed) }
            .getOrElse { return Result.failure(IllegalArgumentException("Base64 inválido")) }
        val jsonText = String(decodedBytes, StandardCharsets.UTF_8).trim()
        if (!jsonText.startsWith("{") || !jsonText.endsWith("}")) {
            return Result.failure(IllegalArgumentException("JSON de invitación inválido"))
        }

        val hostPubkey = extractJsonString(jsonText, "host_pubkey")
            ?: return Result.failure(IllegalArgumentException("Falta host_pubkey"))
        val psk = extractJsonString(jsonText, "psk")
            ?: return Result.failure(IllegalArgumentException("Falta psk"))
        val directAddr = extractJsonString(jsonText, "direct_addr")
            ?: return Result.failure(IllegalArgumentException("Falta direct_addr"))
        val relayUrl = extractJsonString(jsonText, "relay_url").orEmpty()
        val roomId = extractJsonString(jsonText, "room_id").orEmpty().ifBlank { "bedrockdroid-room" }

        val pubBytes = runCatching { Base64.getDecoder().decode(hostPubkey.trim()) }.getOrNull()
        if (pubBytes == null || pubBytes.size != 32) {
            return Result.failure(IllegalArgumentException("host_pubkey debe medir 32 bytes"))
        }

        val pskBytes = runCatching { Base64.getDecoder().decode(psk.trim()) }.getOrNull()
        if (pskBytes == null || pskBytes.size != 32) {
            return Result.failure(IllegalArgumentException("psk debe medir 32 bytes"))
        }

        if (!isValidHostPort(directAddr.trim())) {
            return Result.failure(IllegalArgumentException("direct_addr inválido"))
        }

        return Result.success(
            ParsedMeshInvite(
                hostPubkeyB64 = hostPubkey.trim(),
                pskB64 = psk.trim(),
                relayUrl = relayUrl.trim(),
                directAddr = directAddr.trim(),
                roomId = roomId
            )
        )
    }

    private fun isValidHostPort(addr: String): Boolean {
        val colonIdx = addr.lastIndexOf(':')
        if (colonIdx <= 0 || colonIdx >= addr.length - 1) return false
        val hostPart = addr.substring(0, colonIdx).removePrefix("[").removeSuffix("]")
        val portPart = addr.substring(colonIdx + 1).toIntOrNull() ?: return false
        if (portPart !in 1..65535 || hostPart.isBlank()) return false
        return runCatching { InetAddress.getByName(hostPart) }.isSuccess
    }

    private fun extractJsonString(json: String, key: String): String? {
        val pattern = Regex("\"${Regex.escape(key)}\"\\s*:\\s*\"([^\"]*)\"")
        return pattern.find(json)?.groupValues?.getOrNull(1)
    }
}
