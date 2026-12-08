plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
}

android {
    namespace = "com.bedrockdroid.rs"
    val resolvedSdkDir = System.getenv("ANDROID_HOME")
        ?: System.getenv("ANDROID_SDK_ROOT")
        ?: "${System.getenv("LOCALAPPDATA")}/Android/Sdk"
    val hasApi36Platform = file("$resolvedSdkDir/platforms/android-36").isDirectory
    compileSdk = if (hasApi36Platform) 36 else 35
    ndkVersion = "27.2.12479018"

    defaultConfig {
        applicationId = "com.bedrockdroid.rs"
        minSdk = 26
        targetSdk = 36
        versionCode = 15
        versionName = "0.21.1"
    }

    flavorDimensions += "mode"
    productFlavors {
        create("server") {
            dimension = "mode"
            applicationId = "com.bedrockdroid.rs"
            resValue("string", "app_name", "BedrockDroid RS")
        }
        create("client") {
            dimension = "mode"
            applicationId = "com.bedrockdroid.rs.client"
            resValue("string", "app_name", "BedrockDroid Mesh")
        }
    }

    splits {
        abi {
            isEnable = true
            reset()
            include("arm64-v8a")
            isUniversalApk = false
        }
    }

    signingConfigs {
        create("release") {
            val keystorePath = System.getenv("BDROID_KEYSTORE_PATH")
            if (!keystorePath.isNullOrBlank()) {
                storeFile = file(keystorePath)
                storePassword = System.getenv("BDROID_KEYSTORE_PASS")
                keyAlias = System.getenv("BDROID_KEY_ALIAS")
                keyPassword = System.getenv("BDROID_KEY_PASS")
            }
        }
    }

    buildTypes {
        release {
            val keystorePath = System.getenv("BDROID_KEYSTORE_PATH")
            if (!keystorePath.isNullOrBlank()) {
                signingConfig = signingConfigs.getByName("release")
            }
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro"
            )
        }
        debug {
            isMinifyEnabled = false
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    kotlinOptions {
        jvmTarget = "17"
    }

    buildFeatures {
        compose = true
        buildConfig = true
    }

    packaging {
        jniLibs {
            useLegacyPackaging = false
        }
    }

    sourceSets {
        // Ola 49: cada flavor usa su propio .so (server-full vs mesh-client-only).
        getByName("server") {
            jniLibs.srcDirs("src/server/jniLibs")
        }
        getByName("client") {
            jniLibs.srcDirs("src/client/jniLibs")
        }
    }
}

dependencies {
    val composeBom = platform("androidx.compose:compose-bom:2025.05.00")
    implementation(composeBom)
    implementation("androidx.core:core-ktx:1.15.0")
    implementation("androidx.lifecycle:lifecycle-runtime-ktx:2.8.7")
    implementation("androidx.activity:activity-compose:1.9.3")
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.material:material-icons-core")
    implementation("androidx.compose.material:material-icons-extended")
    implementation("androidx.compose.ui:ui-tooling-preview")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.9.0")
    implementation("androidx.biometric:biometric:1.1.0")
    testImplementation("junit:junit:4.13.2")
}
