package dev.lorehaven.scriptorium

import dev.quench.shell.*

import android.app.Activity

/**
 * The plugins this app offers its Rust side: `share` opens links in other apps (the Signet app, for the
 * phone sign-in).
 */
fun plugins(activity: Activity): List<Plugin> = listOf(
    SharePlugin(activity),
)
