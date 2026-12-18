plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

// `perk native build android` passes these. The passwords come from the
// environment and are never written to a file.
val keystore = providers.gradleProperty("perk.keystore").orNull
val signingAlias = providers.gradleProperty("perk.keyAlias").orNull
val buildTools = providers.gradleProperty("perk.buildTools").orNull

android {
    namespace = "dev.perk.ui"
    compileSdk = 36
    if (buildTools != null) buildToolsVersion = buildTools

    defaultConfig {
        applicationId = "{{id}}"
        minSdk = 26
        targetSdk = 36
        versionCode = {{build}}
        versionName = "{{version}}"
    }

    signingConfigs {
        if (keystore != null) {
            create("release") {
                storeFile = file(keystore)
                storePassword = System.getenv("PERK_ANDROID_KEYSTORE_PASSWORD")
                keyAlias = signingAlias
                keyPassword = System.getenv("PERK_ANDROID_KEY_PASSWORD") ?: System.getenv("PERK_ANDROID_KEYSTORE_PASSWORD")
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"))
            if (keystore != null) signingConfig = signingConfigs.getByName("release")
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    buildFeatures {
        compose = true
    }
}

dependencies {
    implementation(platform("androidx.compose:compose-bom:2026.06.01"))
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.foundation:foundation")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.activity:activity-compose:1.12.4")
    implementation("com.android.billingclient:billing:8.0.0")
    implementation("com.google.firebase:firebase-messaging:24.1.2")
    implementation("androidx.webkit:webkit:1.14.0")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.11.0")
}
