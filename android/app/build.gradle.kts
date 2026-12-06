plugins { id("com.android.application") }
android {
    namespace = "org.visibledave.brain"
    compileSdk = 35
    ndkVersion = "28.2.13676358"
    defaultConfig {
        applicationId = "org.visibledave.brain"
        minSdk = 26
        targetSdk = 35
        versionCode = 1
        versionName = "0.1.0"
        ndk { abiFilters += "arm64-v8a" }
    }
    packaging { jniLibs { useLegacyPackaging = true } }
    sourceSets["main"].java.srcDir("../../vendor/zeroconf/android/src")
    buildTypes.getByName("release") {
        proguardFiles("../../vendor/zeroconf/android/consumer-rules.pro")
    }
}
