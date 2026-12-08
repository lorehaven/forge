// The part of the host every Quench app shares: the plugin bridge, the surface program's host and view, the base
// activity. `quench` writes it (and `quench plugin update` writes it again); do not edit it, an app's own code is in
// ../app.
plugins {
    id("com.android.library")
}

android {
    namespace = "dev.quench.shell"
    compileSdk = 36

    defaultConfig {
        minSdk = 26
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

kotlin {
    compilerOptions {
        jvmTarget = org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17
    }
}
