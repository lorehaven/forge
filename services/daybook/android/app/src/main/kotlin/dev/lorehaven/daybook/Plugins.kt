package dev.lorehaven.daybook

import dev.quench.shell.*

import android.app.Activity

/**
 * The plugins this app offers its web side. `quench plugin add <name>` adds lines at the marker;
 * remove one here (and its Kotlin file) to take a plugin out.
 */
fun plugins(activity: Activity): List<Plugin> = listOf(
    EchoPlugin(),
    NotificationsPlugin(activity),
    DaybookPlugin(activity),
    SharePlugin(activity),
    // quench:plugins
)