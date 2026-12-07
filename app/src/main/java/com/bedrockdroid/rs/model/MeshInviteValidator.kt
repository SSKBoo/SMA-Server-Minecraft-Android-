package com.bedrockdroid.rs.model

import java.net.InetAddress
import java.net.URLDecoder
import java.nio.charset.StandardCharsets
import java.util.Base64

data class ParsedMeshInvite(
    val hostPubkeyB64: String,
    val pskB64: String,
    val relayUrl: String,
    val directAddr: String,
    val roomId: String,
    val normalizedInviteB64: String = "",
    val wanAddr: String = ""
)

object MeshInviteValidator {
    fun normalizeBase64(raw: String): String {
        var working = raw.trim()
        if (working.contains("bedrockdroid://") || working.contains("invite=")) {
            val idx = working.indexOf("invite=")
            if (idx >= 0) {
                var part = working.substring(idx + "invite=".length)
                val ampIdx = part.indexOf('&')
                if (ampIdx >= 0) {
                    part = part.substring(0, ampIdx)
                }
                part = runCatching { URLDecoder.decode(part, "UTF-8") }.getOrDefault(part)
                if (part.contains("%2B", ignoreCase = true) ||
                    part.contains("%2F", ignoreCase = true) ||
                    part.contains("%3D", ignoreCase = true)
                ) {
                    part = runCatching { URLDecoder.decode(part, "UTF-8") }.getOrDefault(part)
                }
                working = part
            }
        }
        working = working
            .replace(Regex("\\s+"), "")
            .replace('-', '+')
            .replace('_', '/')
        val pad = (4 - (working.length % 4)) % 4
        if (pad != 0) {
            working += "=".repeat(pad)
        }
        return working
    }

    fun validateBase64(rawInvite: String): Result<ParsedMeshInvite> {
        val norm = normalizeBase64(rawInvite)
        if (norm.isEmpty()) {
            return Result.failure(IllegalArgumentException("Invitación vacía"))
        }
        val decodedBytes = runCatching { Base64.getDecoder().decode(norm) }
            .getOrElse { err ->
                return Result.failure(
                    IllegalArgumentException("Base64 inválido (len=${norm.length}): ${err.message}")
                )
            }
        val jsonText = String(decodedBytes, StandardCharsets.UTF_8).trim()
        if (!jsonText.startsWith("{") || !jsonText.endsWith("}")) {
            return Result.failure(IllegalArgumentException("JSON de invitación inválido"))
        }

        val hostPubkeyRaw = extractJsonString(jsonText, "host_pubkey")
            ?: return Result.failure(IllegalArgumentException("Falta host_pubkey"))
        val pskRaw = extractJsonString(jsonText, "psk")
            ?: return Result.failure(IllegalArgumentException("Falta psk"))
        val directAddr = extractJsonString(jsonText, "direct_addr").orEmpty()
        val wanAddr = extractJsonString(jsonText, "wan_addr").orEmpty()
        val relayUrl = extractJsonString(jsonText, "relay_url").orEmpty()
        val roomId = extractJsonString(jsonText, "room_id").orEmpty().ifBlank { "bedrockdroid-room" }

        val hostPubkeyNorm = normalizeBase64(hostPubkeyRaw)
        val pubBytes = runCatching { Base64.getDecoder().decode(hostPubkeyNorm) }.getOrNull()
        if (pubBytes == null || pubBytes.size != 32) {
            return Result.failure(IllegalArgumentException("host_pubkey debe medir 32 bytes"))
        }

        val pskNorm = normalizeBase64(pskRaw)
        val pskBytes = runCatching { Base64.getDecoder().decode(pskNorm) }.getOrNull()
        if (pskBytes == null || pskBytes.size != 32) {
            return Result.failure(IllegalArgumentException("psk debe medir 32 bytes"))
        }

        val hasValidDirect = directAddr.isNotBlank() && isValidHostPort(directAddr.trim())
        val hasValidWan = wanAddr.isNotBlank() && isValidHostPort(wanAddr.trim())
        val hasValidRelay = relayUrl.isNotBlank()
        if (!hasValidDirect && !hasValidWan && !hasValidRelay) {
            return Result.failure(IllegalArgumentException("direct_addr inválido"))
        }

        return Result.success(
            ParsedMeshInvite(
                hostPubkeyB64 = hostPubkeyNorm,
                pskB64 = pskNorm,
                relayUrl = relayUrl.trim(),
                directAddr = directAddr.trim(),
                roomId = roomId,
                normalizedInviteB64 = norm,
                wanAddr = wanAddr.trim()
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
