package dev.lorehaven.sage

import dev.lorehaven.forge.ForgeSurfaceActivity

/** The app's activity: the screen is drawn by the app's Rust program; the shell and `forge-android` do the rest. */
class SurfaceActivity : ForgeSurfaceActivity() {
    override fun offered() = plugins(this)
}
