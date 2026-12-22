package dev.lorehaven.scriptorium

import android.os.Build
import android.view.KeyEvent
import dev.lorehaven.forge.ForgeSurfaceActivity
import dev.quench.shell.Plugin

/**
 * The app's activity: the screen is drawn by the app's Rust program; the shell and `forge-android` do the rest. Here
 * the program is told what kind of device it is on, and a reader's side buttons turn pages.
 */
class SurfaceActivity : ForgeSurfaceActivity() {
    override fun offered(): List<Plugin> = plugins(this)

    override fun configure(environment: MutableMap<String, String>) {
        super.configure(environment)
        val reader = Build.MANUFACTURER.equals("ONYX", ignoreCase = true)
        environment["SCRIPTORIUM_DEVICE_KIND"] = when {
            reader -> "eink"
            resources.configuration.smallestScreenWidthDp >= 600 -> "tablet"
            else -> "phone"
        }
        environment["SCRIPTORIUM_DEVICE_NAME"] = Build.MODEL
    }

    // A reader's page buttons send the volume keys unless told otherwise; here they are the page keys.
    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        val page = when (event.keyCode) {
            KeyEvent.KEYCODE_VOLUME_UP -> KeyEvent.KEYCODE_PAGE_UP
            KeyEvent.KEYCODE_VOLUME_DOWN -> KeyEvent.KEYCODE_PAGE_DOWN
            else -> return super.dispatchKeyEvent(event)
        }
        return super.dispatchKeyEvent(KeyEvent(event.downTime, event.eventTime, event.action, page, event.repeatCount))
    }
}
