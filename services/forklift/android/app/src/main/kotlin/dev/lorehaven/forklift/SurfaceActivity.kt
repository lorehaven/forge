package dev.lorehaven.forklift

import android.os.Bundle
import dev.lorehaven.forge.ForgeSurfaceActivity

/** The app's activity: the screen is drawn by the app's Rust program; the shell and `forge-android` do the rest. */
class SurfaceActivity : ForgeSurfaceActivity() {
    override fun offered() = plugins(this)

    // A background run that is going gives way to the window before the program starts.
    override fun beforeStart() {
        Backup.windowOpened(this)
    }

    override fun configure(environment: MutableMap<String, String>) {
        super.configure(environment)
        // What the app asked of the network and what came back (paths and statuses only), in debug builds.
        if (BuildConfig.DEBUG) environment["FORKLIFT_TRACE"] = "1"
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // The backup that goes on while the window is closed: the catch-up, and the wait for new photos.
        Backup.schedule(this)
        askToNotifyOnce()
    }

    override fun onStart() {
        super.onStart()
        Backup.windowOpened(this)
    }

    // Out of sight: what is left is the job's from here on.
    override fun onStop() {
        Backup.windowClosed(this)
        super.onStop()
    }

    override fun onResume() {
        super.onResume()
        // Signed in with automatic backup on: ask once to be left out of battery optimisation.
        Backup.askToStayAwake(this)
    }

    override fun onPause() {
        super.onPause()
        // Still in front for a moment: the one time a foreground service may be started for what is left.
        Backup.windowPaused(this)
    }
}
