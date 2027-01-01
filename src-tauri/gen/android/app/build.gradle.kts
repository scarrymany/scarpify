import java.util.Properties
import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("rust")
}

val tauriProperties = Properties().apply {
    val propFile = file("tauri.properties")
    if (propFile.exists()) {
        propFile.inputStream().use { load(it) }
    }
}

// The signing key is never committed. When the keystore folder is present, every APK
// gets that key, so a later build installs over the previous one. Without it, builds
// fall back to the local debug key.
val keystoreProperties = file("../keystore/scarpify-release.properties")
val scarpifyKeystore = Properties().apply {
    if (keystoreProperties.exists()) keystoreProperties.inputStream().use { load(it) }
}

android {
    compileSdk = 37
    ndkVersion = "27.2.12479018"
    sourceSets.getByName("main").java.srcDir("../../../android/src/main/java")
    namespace = "com.scarpify.app"
    defaultConfig {
        manifestPlaceholders["usesCleartextTraffic"] = "false"
        applicationId = "com.scarpify.app"
        minSdk = 26
        // Target 37 blocks the local network without ACCESS_LOCAL_NETWORK, which breaks
        // library transfer. Raise this together with a runtime request for it.
        targetSdk = 36
        versionCode = tauriProperties.getProperty("tauri.android.versionCode", "1").toInt()
        versionName = tauriProperties.getProperty("tauri.android.versionName", "1.0")
    }
    signingConfigs {
        if (keystoreProperties.exists()) create("scarpify") {
            storeFile = file(scarpifyKeystore.getProperty("storeFile"))
            storePassword = scarpifyKeystore.getProperty("storePassword")
            keyAlias = scarpifyKeystore.getProperty("keyAlias")
            keyPassword = scarpifyKeystore.getProperty("keyPassword")
        }
    }
    buildTypes {
        getByName("debug") {
            signingConfig = signingConfigs.findByName("scarpify") ?: signingConfigs.getByName("debug")
            manifestPlaceholders["usesCleartextTraffic"] = "true"
            isDebuggable = true
            isJniDebuggable = true
            isMinifyEnabled = false
            packaging {
                jniLibs.keepDebugSymbols.add("*/arm64-v8a/*.so")
                jniLibs.keepDebugSymbols.add("*/armeabi-v7a/*.so")
                jniLibs.keepDebugSymbols.add("*/x86/*.so")
                jniLibs.keepDebugSymbols.add("*/x86_64/*.so")
            }
        }
        getByName("release") {
            signingConfig = signingConfigs.findByName("scarpify") ?: signingConfigs.getByName("debug")
            optimization {
               enable = true
            }
            proguardFiles(
                *fileTree(".") {
                  include("**/*.pro")
                  exclude("build/**")
                }.files.toTypedArray()
            )
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_1_8
        targetCompatibility = JavaVersion.VERSION_1_8
    }
    buildFeatures {
        buildConfig = true
    }
}

kotlin {
    compilerOptions {
        jvmTarget = JvmTarget.JVM_1_8
    }
}

rust {
    rootDirRel = "../../../"
}

dependencies {
    implementation("androidx.webkit:webkit:1.14.0")
    implementation("androidx.appcompat:appcompat:1.7.1")
    implementation("androidx.activity:activity-ktx:1.10.1")
    implementation("com.google.android.material:material:1.12.0")
    implementation("androidx.lifecycle:lifecycle-process:2.10.0")
    testImplementation("junit:junit:4.13.2")
    androidTestImplementation("androidx.test.ext:junit:1.1.4")
    androidTestImplementation("androidx.test.espresso:espresso-core:3.5.0")
}

apply(from = file("tauri.build.gradle.kts"))
