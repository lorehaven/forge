package dev.lorehaven.forge

import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import dev.quench.shell.QuenchSurfaceActivity

/**
 * The activity of a forge app that signs in to Gatehouse: [QuenchSurfaceActivity] plus what those apps share. The
 * program gets the key its session file is sealed with (`FORGE_SESSION_KEY`, see [SessionKey]), and a "you are signed
 * out" notice is taken back when the app is opened.
 */
abstract class ForgeSurfaceActivity : QuenchSurfaceActivity() {
    override fun configure(environment: MutableMap<String, String>) {
        super.configure(environment)
        SessionKey.hex(this)?.let { environment["FORGE_SESSION_KEY"] = it }
    }

    override fun onResume() {
        super.onResume()
        // The app is open: a "you are signed out" notice has done its work (a later sign-out is said again).
        SignedOutNotice.clear(this)
    }

    /**
     * From Android 13 a notification needs the person's yes: asked once (per [key]), when the app starts. The answer
     * comes to `onRequestPermissionsResult` with [code], which the bridge's plugins do not use.
     */
    protected fun askToNotifyOnce(key: String = "asked_to_notify", code: Int = NOTIFICATIONS) {
        val asked = getPreferences(MODE_PRIVATE)
        if (Build.VERSION.SDK_INT >= 33 &&
            checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED &&
            !asked.getBoolean(key, false)
        ) {
            asked.edit().putBoolean(key, true).apply()
            requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), code)
        }
    }

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
        // The request this activity made itself is nobody's to answer.
        if (requestCode == NOTIFICATIONS) return
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
    }

    private companion object {
        const val NOTIFICATIONS = 4101
    }
}
