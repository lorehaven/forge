package dev.quench.shell

import android.app.Activity
import android.content.Intent
import android.content.res.Configuration
import android.os.Bundle

/**
 * An activity whose whole screen is drawn by the app's Rust program ([QuenchSurfaceView]), with no WebView. An app's
 * own activity extends it and says what the app offers ([offered]); everything else (the program, the plugin bridge,
 * dark mode, visibility, Back, results of permissions and of other activities, intents) is done here. It is exported
 * so it can be started with `adb shell am start -n <package>/.SurfaceActivity`.
 *
 * An app adds to it by overriding: [beforeStart] (before the program starts), [configure] (environment variables of
 * the program), and the activity's own `onResume`, `onNewIntent` ... (call `super`).
 */
abstract class QuenchSurfaceActivity : Activity() {
    protected lateinit var surface: QuenchSurfaceView
    protected lateinit var bridge: Bridge

    /** The plugins this app offers its program (what the app's `plugins(activity)` lists). */
    protected lateinit var plugins: List<Plugin>

    /** The plugins the program may call. Called once, in `onCreate`. */
    protected abstract fun offered(): List<Plugin>

    /** Called in `onCreate` once the activity exists and before the program starts. */
    protected open fun beforeStart() {}

    /** Adds to the program's environment (`HOME`, `TZ` are set already): the app's own variables. */
    protected open fun configure(environment: MutableMap<String, String>) {}

    /** What Back does: the program decides (closes a sheet, goes back a screen) and asks to leave when it has nothing left. */
    protected open fun goBack() = surface.back()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        beforeStart()
        surface = QuenchSurfaceView(this)
        surface.exitHandler = { finish() }
        surface.configure = { configure(it) }
        // The program calls the app's plugins as a page does; their answers and events go back to it.
        plugins = offered()
        bridge = Bridge(this, null, plugins, { surface.reply(it.toString()) }) { false }
        surface.bridge = bridge
        setContentView(surface)
        surface.setDark(isDark())
        surface.start()
    }

    private fun isDark(): Boolean =
        (resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK) == Configuration.UI_MODE_NIGHT_YES

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        surface.setDark(isDark())
    }

    override fun onResume() {
        super.onResume()
        surface.setVisible(true)
    }

    override fun onPause() {
        surface.setVisible(false)
        super.onPause()
    }

    @Deprecated("the platform's back handling")
    override fun onBackPressed() {
        goBack()
    }

    @Deprecated("the platform's result handling")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        bridge.onActivityResult(requestCode, resultCode, data)
    }

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        bridge.onPermissionResult(requestCode, grantResults)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        bridge.onIntent(intent)
    }

    override fun onDestroy() {
        surface.stop()
        super.onDestroy()
    }
}
