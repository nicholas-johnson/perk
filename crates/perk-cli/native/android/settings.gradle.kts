// The Android runtime for Perk native screens.
//
// `core` has no Android in it: it reads a screen's document, evaluates it,
// matches routes and talks to the server. `gradle :core:test` runs it on a
// JVM against the vectors in `../vectors`, which the Rust reference
// evaluator writes.
//
// `ui` draws what `core` resolves, with Jetpack Compose. It is compiled as
// part of the app project that `perk native` generates from `app/`.

pluginManagement {
    repositories {
        gradlePluginPortal()
        mavenCentral()
    }
}

dependencyResolutionManagement {
    repositories {
        mavenCentral()
    }
}

rootProject.name = "perk-android"
include(":core")
