package dev.lorehaven.signet

import dev.quench.shell.*

import android.app.Activity

/** The plugins this app offers its program. */
fun plugins(activity: Activity): List<Plugin> = listOf(
    SignetPlugin(activity),
    // quench:plugins
)
