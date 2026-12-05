package com.bedrockdroid.rs.security

import android.content.Context
import android.os.Build
import androidx.biometric.BiometricManager
import androidx.biometric.BiometricPrompt
import androidx.core.content.ContextCompat
import androidx.fragment.app.FragmentActivity

object BiometricAuthManager {
    private val allowedAuthenticators: Int
        get() = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            BiometricManager.Authenticators.BIOMETRIC_STRONG or
                BiometricManager.Authenticators.DEVICE_CREDENTIAL
        } else {
            BiometricManager.Authenticators.BIOMETRIC_WEAK or
                BiometricManager.Authenticators.DEVICE_CREDENTIAL
        }

    fun isDeviceSecured(context: Context): Boolean {
        val bm = BiometricManager.from(context)
        return bm.canAuthenticate(allowedAuthenticators) == BiometricManager.BIOMETRIC_SUCCESS
    }

    fun requireAuth(
        activity: FragmentActivity,
        title: String = "Autorización requerida",
        subtitle: String = "Confirma con tu huella, rostro o PIN del dispositivo",
        onSuccess: () -> Unit,
        onError: (String) -> Unit = {}
    ) {
        val bm = BiometricManager.from(activity)
        val status = bm.canAuthenticate(allowedAuthenticators)
        if (status != BiometricManager.BIOMETRIC_SUCCESS) {
            onError("Configura un PIN, patrón o biometría en Ajustes del teléfono (código=$status).")
            return
        }

        val executor = ContextCompat.getMainExecutor(activity)
        val prompt = BiometricPrompt(
            activity,
            executor,
            object : BiometricPrompt.AuthenticationCallback() {
                override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) {
                    onSuccess()
                }

                override fun onAuthenticationError(errorCode: Int, errString: CharSequence) {
                    onError(errString.toString())
                }
            }
        )

        // Nota Android: cuando se combina DEVICE_CREDENTIAL, NO llamar a setNegativeButtonText().
        val promptInfo = BiometricPrompt.PromptInfo.Builder()
            .setTitle(title)
            .setSubtitle(subtitle)
            .setAllowedAuthenticators(allowedAuthenticators)
            .build()

        prompt.authenticate(promptInfo)
    }
}
