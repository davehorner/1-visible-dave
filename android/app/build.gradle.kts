plugins { id("com.android.application") }
val releaseSigningReady = listOf(
    "ANDROID_KEYSTORE_PATH", "ANDROID_KEYSTORE_PASSWORD", "ANDROID_KEY_ALIAS", "ANDROID_KEY_PASSWORD"
).all { !System.getenv(it).isNullOrBlank() }
android {
    namespace = "org.visibledave.brain"
    compileSdk = 35
    ndkVersion = "28.2.13676358"
    defaultConfig {
        applicationId = "org.visibledave.brain"
        minSdk = 26
        targetSdk = 35
        versionCode = System.getenv("VISIBLE_DAVE_VERSION_CODE")?.toInt() ?: 1
        versionName = System.getenv("VISIBLE_DAVE_VERSION") ?: "0.1.0"
        ndk { abiFilters += "arm64-v8a" }
    }
    packaging { jniLibs { useLegacyPackaging = true } }
    sourceSets["main"].java.srcDir("../../vendor/zeroconf/android/src")
    if (releaseSigningReady) {
        signingConfigs.create("release") {
            storeFile = file(System.getenv("ANDROID_KEYSTORE_PATH"))
            storePassword = System.getenv("ANDROID_KEYSTORE_PASSWORD")
            keyAlias = System.getenv("ANDROID_KEY_ALIAS")
            keyPassword = System.getenv("ANDROID_KEY_PASSWORD")
        }
    }
    buildTypes.getByName("release") {
        if (releaseSigningReady) { signingConfig = signingConfigs.getByName("release") }
        proguardFiles("../../vendor/zeroconf/android/consumer-rules.pro")
    }
}
gradle.taskGraph.whenReady {
    if (allTasks.any { it.name in listOf("assembleRelease", "bundleRelease", "packageRelease") }) {
        check(releaseSigningReady) { "Release signing is missing. See docs/releases.md." }
    }
}
