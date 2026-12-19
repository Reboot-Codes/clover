plugins {
    id("com.android.application")
    id("kotlin-android")
    // The Flutter Gradle Plugin must be applied after the Android and Kotlin Gradle plugins.
    id("dev.flutter.flutter-gradle-plugin")
}

android {
    namespace = "com.example.spanner"
    compileSdk = flutter.compileSdkVersion
    ndkVersion = flutter.ndkVersion

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    kotlinOptions {
        jvmTarget = JavaVersion.VERSION_17.toString()
    }

    defaultConfig {
        // TODO: Specify your own unique Application ID (https://developer.android.com/studio/build/application-id.html).
        applicationId = "com.example.spanner"
        // You can update the following values to match your application needs.
        // For more information, see: https://flutter.dev/to/review-gradle-config.
        minSdk = flutter.minSdkVersion
        targetSdk = flutter.targetSdkVersion
        versionCode = flutter.versionCode
        versionName = flutter.versionName
    }

    buildTypes {
        release {
            // TODO: Add your own signing config for the release build.
            // Signing with the debug keys for now, so `flutter run --release` works.
            signingConfig = signingConfigs.getByName("debug")
        }
    }
}

flutter {
    source = "../.."
}

val buildCarbonSteelAndroid by tasks.registering(Exec::class) {
    val workspaceRoot = file("../../..")
    val jniLibsDir = file("src/main/jniLibs")
    val prebuiltDir = System.getenv("CARBON_STEEL_PREBUILT_ANDROID_DIR")
    workingDir = workspaceRoot

    if (!prebuiltDir.isNullOrBlank()) {
        commandLine("sh", "-c", "mkdir -p '${jniLibsDir.absolutePath}' && cp -r '${prebuiltDir}/.' '${jniLibsDir.absolutePath}/'")
    } else {
        commandLine(
            "cargo", "ndk",
            "-t", "arm64-v8a",
            "-t", "armeabi-v7a",
            "-t", "x86_64",
            "-o", jniLibsDir.absolutePath,
            "build", "-p", "carbon-steel", "--release"
        )
    }
}

tasks.matching { it.name == "preBuild" }.configureEach {
    dependsOn(buildCarbonSteelAndroid)
}
