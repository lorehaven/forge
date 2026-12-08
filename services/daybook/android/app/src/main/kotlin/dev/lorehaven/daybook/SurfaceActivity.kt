package dev.lorehaven.daybook

import android.content.Intent
import android.os.Bundle
import dev.lorehaven.forge.ForgeSurfaceActivity
import dev.lorehaven.forge.SignedOutNotice
import java.io.File

/** The app's activity: the screen is drawn by the app's Rust program; the shell and `forge-android` do the rest. */
class SurfaceActivity : ForgeSurfaceActivity() {
    override fun offered() = plugins(this)

    override fun beforeStart() {
        handleLink(intent)
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Keeps the home-screen widget fresh with the app closed (a no-op while the job is already scheduled).
        WidgetRefresh.schedule(this)
    }

    /**
     * A tap on the widget (`daybook://add?list=...` or `daybook://open?list=...&task=...`) says what to show: the program
     * reads it from the `launch` file in its data directory, which the program deletes as it reads.
     */
    private fun handleLink(intent: Intent?) {
        val link = intent?.data ?: return
        if (link.scheme != "daybook") return
        val action = link.host ?: return
        if (action != "add" && action != "open") return
        val text = "$action\n${link.getQueryParameter("list") ?: "inbox"}\n${link.getQueryParameter("task") ?: ""}\n"
        val dir = WidgetData.dataDir(this)
        dir.mkdirs()
        File(dir, "launch.tmp").writeText(text)
        File(dir, "launch.tmp").renameTo(File(dir, "launch"))
    }

    override fun onNewIntent(intent: Intent) {
        handleLink(intent)
        super.onNewIntent(intent)
    }
}
