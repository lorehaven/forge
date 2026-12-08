// What the forge apps that sign in to Gatehouse share on Android: the key the program seals its session with, the
// "you are signed out" notice, the base activity. An app includes it from its settings.gradle.kts (see any
// services/*/android) and depends on it from app/build.gradle.kts.
plugins {
    id("com.android.library")
}

android {
    namespace = "dev.lorehaven.forge"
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

dependencies {
    // The shell is the app's own module (quench writes it): the app's settings include it.
    api(project(":quench-shell"))
}
