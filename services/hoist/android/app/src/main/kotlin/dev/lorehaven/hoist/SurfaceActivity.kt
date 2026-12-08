package dev.lorehaven.hoist

import android.os.Bundle
import dev.lorehaven.forge.ForgeSurfaceActivity

/** The app's activity: the screen is drawn by the app's Rust program; the shell and `forge-android` do the rest. */
class SurfaceActivity : ForgeSurfaceActivity() {
    override fun offered() = plugins(this)

    override fun configure(environment: MutableMap<String, String>) {
        super.configure(environment)
        // What the app asked of the network and what came back (paths and statuses only).
        if (BuildConfig.DEBUG) environment["HOIST_TRACE"] = "1"
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // The look for updates that goes on while the app is closed (the setting in the app decides whether it says anything).
        UpdateCheck.schedule(this)
        askToNotifyOnce()
    }
}
