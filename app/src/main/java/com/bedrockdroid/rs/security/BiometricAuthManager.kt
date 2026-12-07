package com.bedrockdroid.rs.security

import android.content.Context
import android.os.Build
import androidx.biometric.BiometricManager
import androidx.biometric.BiometricPrompt
import androidx.core.content.ContextCompat
import androidx.fragment.app.FragmentActivity
import com.bedrockdroid.rs.BuildConfig

object BiometricAuthManager {
    private const val PREFS_NAME = "bedrockdroid_rs_prefs"
    private const val KEY_BIOMETRIC_LOCK_ENABLED = "biometricLockEnabled"

    private val allowedAuthenticators: Int
        get() = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            BiometricManager.Authenticators.BIOMETRIC_STRONG or
                BiometricManager.Authenticators.DEVICE_CREDENTIAL
        } else {
            BiometricManager.Authenticators.BIOMETRIC_WEAK or
                BiometricManager.Authenticators.DEVICE_CREDENTIAL
        }

    fun isLockEnabled(context: Context): Boolean =
        context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
            .getBoolean(KEY_BIOMETRIC_LOCK_ENABLED, false)

    fun setLockEnabled(context: Context, enabled: Boolean) {
        context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
            .edit()
            .putBoolean(KEY_BIOMETRIC_LOCK_ENABLED, enabled)
            .apply()
    }

    internal fun shouldBypassAuth(
        isDebugBuild: Boolean,
        lockEnabled: Boolean,
        forcePrompt: Boolean = false
    ): Boolean {
        if (isDebugBuild) return true
        return !lockEnabled && !forcePrompt
    }

    fun isAuthRequired(context: Context): Boolean =
        !shouldBypassAuth(BuildConfig.DEBUG, isLockEnabled(context))

    fun isDeviceSecured(context: Context): Boolean {
        val bm = BiometricManager.from(context)
        return bm.canAuthenticate(allowedAuthenticators) == BiometricManager.BIOMETRIC_SUCCESS
    }

    fun requireAuth(
        activity: FragmentActivity,
        title: String = "Autorización requerida",
        subtitle: String = "Confirma con tu huella, rostro o PIN del dispositivo",
        forcePrompt: Boolean = false,
        onSuccess: () -> Unit,
        onError: (String) -> Unit = {}
    ) {
        if (shouldBypassAuth(BuildConfig.DEBUG, isLockEnabled(activity), forcePrompt)) {
            onSuccess()
            return
        }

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
