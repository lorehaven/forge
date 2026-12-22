package dev.lorehaven.signet

import dev.quench.shell.*

import android.app.Activity
import android.content.Intent
import android.hardware.biometrics.BiometricManager
import android.hardware.biometrics.BiometricPrompt
import android.os.CancellationSignal
import android.view.WindowManager
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyPermanentlyInvalidatedException
import android.security.keystore.KeyProperties
import org.json.JSONObject
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * What the program needs from the phone.
 *
 * [link]: the `forge-phone://` or `otpauth://` link that opened the app (a code scanned with the camera), once.
 *
 * [secure]: while the authenticator codes (or a secret being typed) are on the screen, the window is marked secure, so the
 * system takes no screenshots of it and shows no preview in the recent-apps list.
 *
 * [vault_seal] and [vault_open]: the authenticator's accounts, sealed by a key that does not depend on the screen lock (see
 * [vaultKey]), after the app has asked for the fingerprint or screen lock.
 *
 * [seal] and [open]: the phone's signing key (a 32-byte seed, in hex) is encrypted by a key in the Android Keystore that
 * **can only be used right after the person has confirmed with a fingerprint or the screen lock**, one use per
 * confirmation, and that never leaves the secure hardware. What is kept on the phone is only the encrypted seed; to sign,
 * the program has it opened, and the system asks the person first. If the person adds a fingerprint or removes the screen
 * lock the key is gone for good (the phone is added to the account again, which is the safe way to lose a key).
 */
class SignetPlugin(private val activity: Activity) : Plugin("signet") {
    @Volatile
    private var link: String = ""

    init {
        remember(activity.intent)
    }

    override fun onIntent(intent: Intent) = remember(intent)

    private fun remember(intent: Intent?) {
        val data = intent?.data ?: return
        if (intent.action == Intent.ACTION_VIEW && (data.scheme == "forge-phone" || data.scheme == "otpauth")) {
            link = data.toString()
            // Not again when the screen turns or the app is brought back.
            intent.data = null
        }
    }

    override fun call(method: String, args: JSONObject, call: Call) {
        when (method) {
            "link" -> {
                val taken = link
                link = ""
                call.resolve(JSONObject().put("url", taken))
            }
            "secure" -> activity.runOnUiThread {
                // No screenshots, screen recording or recent-apps preview while secrets are on the screen.
                if (args.optBoolean("on")) {
                    activity.window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
                } else {
                    activity.window.clearFlags(WindowManager.LayoutParams.FLAG_SECURE)
                }
                call.resolve(JSONObject())
            }
            "seal" -> activity.runOnUiThread { seal(args.optString("seed"), args.optString("title", "Confirm"), args.optString("subtitle"), call) }
            "vault_seal" -> activity.runOnUiThread { vaultSeal(args.optString("text"), args.optString("title", "Confirm"), args.optString("subtitle"), call) }
            "vault_open" -> activity.runOnUiThread { vaultOpen(args.optString("blob"), args.optString("title", "Confirm"), args.optString("subtitle"), call) }
            "open" -> activity.runOnUiThread { open(args.optString("blob"), args.optString("title", "Confirm"), args.optString("subtitle"), call) }
            else -> call.reject("unknown_method", "signet has no method `$method`")
        }
    }

    private fun key(): SecretKey {
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (store.getKey(ALIAS, null) as? SecretKey)?.let { return it }
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").run {
            init(
                KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                    .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                    .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                    .setKeySize(256)
                    .setUserAuthenticationRequired(true)
                    // Every single use needs a fresh confirmation.
                    .setUserAuthenticationParameters(0, KeyProperties.AUTH_BIOMETRIC_STRONG or KeyProperties.AUTH_DEVICE_CREDENTIAL)
                    .setInvalidatedByBiometricEnrollment(true)
                    .build(),
            )
            generateKey()
        }
    }

    private fun seal(seed: String, title: String, subtitle: String, call: Call) {
        if (seed.length != 64) return call.reject("bad_input", "not a key")
        val cipher = try {
            Cipher.getInstance(TRANSFORM).apply { init(Cipher.ENCRYPT_MODE, key()) }
        } catch (e: Exception) {
            return call.reject("no_key", unusable(e))
        }
        confirm(cipher, title, subtitle, call) { done ->
            val sealed = done.iv.toHex() + done.doFinal(seed.toByteArray(Charsets.UTF_8)).toHex()
            call.resolve(JSONObject().put("sealed", sealed))
        }
    }

    private fun open(blob: String, title: String, subtitle: String, call: Call) {
        val bytes = try {
            blob.fromHex()
        } catch (e: Exception) {
            return call.reject("bad_input", "not a sealed key")
        }
        if (bytes.size < 13) return call.reject("bad_input", "not a sealed key")
        val cipher = try {
            Cipher.getInstance(TRANSFORM).apply {
                init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, bytes.copyOfRange(0, 12)))
            }
        } catch (e: Exception) {
            return call.reject("no_key", unusable(e))
        }
        confirm(cipher, title, subtitle, call) { done ->
            val seed = String(done.doFinal(bytes, 12, bytes.size - 12), Charsets.UTF_8)
            call.resolve(JSONObject().put("seed", seed))
        }
    }

    /**
     * The key of the authenticator's accounts. Unlike the signing key it needs no fingerprint for each use, so it is **not**
     * lost when fingerprints are added or the screen lock is changed or removed (the system deletes keys that demand a
     * confirmation when that happens, and losing the accounts would lock people out of their services). It is still
     * hardware-backed and cannot leave the phone; the fingerprint or screen lock is asked for by the app ([gate]) before
     * the accounts are opened or changed, instead of by the key.
     */
    private fun vaultKey(): SecretKey {
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (store.getKey(VAULT_ALIAS, null) as? SecretKey)?.let { return it }
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").run {
            init(
                KeyGenParameterSpec.Builder(VAULT_ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                    .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                    .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                    .setKeySize(256)
                    .build(),
            )
            generateKey()
        }
    }

    private fun vaultSeal(text: String, title: String, subtitle: String, call: Call) {
        if (text.isEmpty() || text.length > MAX_TEXT) return call.reject("bad_input", "nothing to seal, or too much")
        gate(title, subtitle, call) {
            val cipher = Cipher.getInstance(TRANSFORM).apply { init(Cipher.ENCRYPT_MODE, vaultKey()) }
            val sealed = cipher.iv.toHex() + cipher.doFinal(text.toByteArray(Charsets.UTF_8)).toHex()
            call.resolve(JSONObject().put("sealed", sealed))
        }
    }

    private fun vaultOpen(blob: String, title: String, subtitle: String, call: Call) {
        val bytes = try {
            blob.fromHex()
        } catch (e: Exception) {
            return call.reject("bad_input", "not sealed accounts")
        }
        if (bytes.size < 13) return call.reject("bad_input", "not sealed accounts")
        gate(title, subtitle, call) {
            val cipher = Cipher.getInstance(TRANSFORM).apply {
                init(Cipher.DECRYPT_MODE, vaultKey(), GCMParameterSpec(128, bytes.copyOfRange(0, 12)))
            }
            val text = String(cipher.doFinal(bytes, 12, bytes.size - 12), Charsets.UTF_8)
            call.resolve(JSONObject().put("text", text))
        }
    }

    /**
     * Asks for the fingerprint or screen lock, then runs [then]. A phone with no screen lock at all cannot ask: there is
     * nothing to ask with, and the accounts are then no safer than the phone is.
     */
    private fun gate(title: String, subtitle: String, call: Call, then: () -> Unit) {
        val authenticators = BiometricManager.Authenticators.BIOMETRIC_STRONG or BiometricManager.Authenticators.DEVICE_CREDENTIAL
        val manager = activity.getSystemService(BiometricManager::class.java)
        val run = {
            try {
                then()
            } catch (e: Exception) {
                call.reject("crypto", "the accounts could not be used (${e.javaClass.simpleName})")
            }
        }
        if (manager == null || manager.canAuthenticate(authenticators) != BiometricManager.BIOMETRIC_SUCCESS) {
            run()
            return
        }
        BiometricPrompt.Builder(activity)
            .setTitle(title)
            .setSubtitle(subtitle)
            .setAllowedAuthenticators(authenticators)
            .build()
            .authenticate(
                CancellationSignal(),
                activity.mainExecutor,
                object : BiometricPrompt.AuthenticationCallback() {
                    override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) {
                        run()
                    }

                    override fun onAuthenticationError(errorCode: Int, errString: CharSequence) {
                        call.reject("not_confirmed", errString.toString())
                    }
                },
            )
    }

    private fun unusable(e: Exception) = when (e) {
        is KeyPermanentlyInvalidatedException ->
            "the key was lost because the fingerprints or screen lock changed: add this phone to the account again"
        else -> "set a screen lock (or a fingerprint) on this phone first, then try again (${e.javaClass.simpleName})"
    }

    /** Asks for the fingerprint or screen lock; `then` runs with the cipher the system has now unlocked. */
    private fun confirm(cipher: Cipher, title: String, subtitle: String, call: Call, then: (Cipher) -> Unit) {
        val prompt = BiometricPrompt.Builder(activity)
            .setTitle(title)
            .setSubtitle(subtitle)
            .setAllowedAuthenticators(
                BiometricManager.Authenticators.BIOMETRIC_STRONG or BiometricManager.Authenticators.DEVICE_CREDENTIAL,
            )
            .build()
        prompt.authenticate(
            BiometricPrompt.CryptoObject(cipher),
            CancellationSignal(),
            activity.mainExecutor,
            object : BiometricPrompt.AuthenticationCallback() {
                override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) {
                    try {
                        then(result.cryptoObject!!.cipher!!)
                    } catch (e: Exception) {
                        call.reject("crypto", "the key could not be used (${e.javaClass.simpleName})")
                    }
                }

                override fun onAuthenticationError(errorCode: Int, errString: CharSequence) {
                    call.reject("not_confirmed", errString.toString())
                }
            },
        )
    }

    private fun ByteArray.toHex() = joinToString("") { "%02x".format(it) }

    private fun String.fromHex(): ByteArray {
        require(length % 2 == 0)
        return ByteArray(length / 2) { substring(it * 2, it * 2 + 2).toInt(16).toByte() }
    }

    private companion object {
        const val ALIAS = "signet-seed"
        const val VAULT_ALIAS = "signet-vault"
        const val TRANSFORM = "AES/GCM/NoPadding"
        /** The most characters one sealing takes (fifty accounts are well under 20 000). */
        const val MAX_TEXT = 200_000
    }
}
