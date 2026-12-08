package dev.lorehaven.songbook

import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import android.window.OnBackInvokedDispatcher
import dev.lorehaven.forge.ForgeSurfaceActivity

/** The app's activity: the screen is drawn by the app's Rust program; the shell and `forge-android` do the rest. */
class SurfaceActivity : ForgeSurfaceActivity() {
    private var players: List<PlayerPlugin> = emptyList()

    override fun offered() = plugins(this).also { players = it.filterIsInstance<PlayerPlugin>() }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // The notification of what plays needs the person's leave (Android 13 and later).
        if (Build.VERSION.SDK_INT >= 33 && checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
            requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 1)
        }
        // To know that a connecting Bluetooth device is a car (and play again): asked once.
        val asked = getSharedPreferences("asked", MODE_PRIVATE)
        if (Build.VERSION.SDK_INT >= 31 && !asked.getBoolean("bluetooth", false) &&
            checkSelfPermission(Manifest.permission.BLUETOOTH_CONNECT) != PackageManager.PERMISSION_GRANTED
        ) {
            asked.edit().putBoolean("bluetooth", true).apply()
            requestPermissions(arrayOf(Manifest.permission.BLUETOOTH_CONNECT), 2)
        }
        // Back is a callback from Android 13 on (and always for an app made for 16), not `onBackPressed`.
        if (Build.VERSION.SDK_INT >= 33) {
            onBackInvokedDispatcher.registerOnBackInvokedCallback(OnBackInvokedDispatcher.PRIORITY_DEFAULT) { surface.back() }
        }
    }

    override fun goBack() {
        if (Build.VERSION.SDK_INT < 33) surface.back()
    }

    override fun onDestroy() {
        players.forEach { it.close() }
        super.onDestroy()
    }
}
