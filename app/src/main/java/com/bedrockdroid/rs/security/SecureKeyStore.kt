package com.bedrockdroid.rs.security

import android.content.Context
import android.os.Build
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import java.io.File
import java.security.KeyStore
import java.security.SecureRandom
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

object SecureKeyStore {
    private const val ANDROID_KEYSTORE = "AndroidKeyStore"
    private const val MASTER_ALIAS = "BedrockDroidMeshMasterKey"
    private const val ENC_FILE_NAME = "mesh_x25519.enc"
    private const val GCM_IV_LEN = 12
    private const val GCM_TAG_BITS = 128

    private fun getOrCreateMasterKey(): SecretKey {
        val ks = KeyStore.getInstance(ANDROID_KEYSTORE).apply { load(null) }
        (ks.getKey(MASTER_ALIAS, null) as? SecretKey)?.let { return it }

        val keyGen = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, ANDROID_KEYSTORE)
        val specBuilder = KeyGenParameterSpec.Builder(
            MASTER_ALIAS,
            KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT
        )
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            specBuilder.setUnlockedDeviceRequired(true)
        }
        keyGen.init(specBuilder.build())
        return keyGen.generateKey()
    }

    fun loadOrCreateSecretKey(context: Context): ByteArray {
        val file = File(context.filesDir, ENC_FILE_NAME)
        if (!file.exists()) {
            return rotateAndSave(context)
        }
        val all = file.readBytes()
        if (all.size <= GCM_IV_LEN) {
            throw IllegalStateException("Archivo KeyStore Mesh corrupto o truncado.")
        }
        val iv = all.copyOfRange(0, GCM_IV_LEN)
        val cipherText = all.copyOfRange(GCM_IV_LEN, all.size)
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.DECRYPT_MODE, getOrCreateMasterKey(), GCMParameterSpec(GCM_TAG_BITS, iv))
        val plain = cipher.doFinal(cipherText)
        if (plain.size != 32) {
            throw IllegalStateException("Llave Mesh descifrada con longitud inválida: ${plain.size}")
        }
        return plain
    }

    fun rotateAndSave(context: Context): ByteArray {
        val secret = ByteArray(32)
        SecureRandom().nextBytes(secret)
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.ENCRYPT_MODE, getOrCreateMasterKey())
        val iv = cipher.iv
        val enc = cipher.doFinal(secret)

        val outFile = File(context.filesDir, ENC_FILE_NAME)
        val tmpFile = File(context.filesDir, "$ENC_FILE_NAME.tmp")
        tmpFile.writeBytes(iv + enc)
        if (!tmpFile.renameTo(outFile)) {
            outFile.writeBytes(iv + enc)
            tmpFile.delete()
        }
        return secret
    }
}
