package dev.lorehaven.signet

import dev.quench.shell.Plugin
import dev.quench.shell.QuenchSurfaceActivity

/** The app's activity: the screen is drawn by the app's Rust program; the shell (`quench-shell`) does the rest. */
class SurfaceActivity : QuenchSurfaceActivity() {
    override fun offered(): List<Plugin> = plugins(this)
}
