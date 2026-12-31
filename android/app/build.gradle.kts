import java.io.ByteArrayOutputStream
import org.gradle.internal.os.OperatingSystem

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("kotlin-parcelize")
    id("kotlin-kapt")
}

fun getGitHash(): String {
    return try {
        val stdout = ByteArrayOutputStream()
        project.exec {
            commandLine("git", "rev-parse", "--short", "HEAD")
            standardOutput = stdout
        }
        stdout.toString().trim()
    } catch (e: Exception) {
        "unknown"
    }
}

// The app's ABIs. A release build makes one APK per ABI (16 MB instead of 36: one ABI's native libraries) and a
// universal one, for older updaters (they take a release's first APK) and for anyone unsure. Other builds make one
// APK with all of them (AGP refuses ndk.abiFilters next to ABI splits).
val appAbis = listOf("arm64-v8a", "armeabi-v7a", "x86", "x86_64")
val splitApks = gradle.startParameter.taskNames.any { it.contains("Release", ignoreCase = true) }

android {
    namespace = "dev.xacnio.kciktv"
    compileSdk = 34
    // NDK r27: its libc++_shared.so (packaged next to the Rust core) and what it builds have 16 KB-aligned
    // segments, which Android 15+ devices with 16 KB pages need.
    ndkVersion = "27.0.12077973"

    defaultConfig {
        applicationId = "dev.xacnio.kciktv"
        minSdk = 23
        targetSdk = 34
        versionCode = 21
        val baseVersion = "3.0.1"
        versionName = "$baseVersion-${getGitHash()}"

        // Native RNNoise noise-suppression library (see src/main/cpp).
        externalNativeBuild {
            cmake {
                cppFlags += ""
                // The Rust core links BoringSSL (Chrome's TLS fingerprint) against the shared C++
                // runtime: this makes the build package libc++_shared.so next to it.
                arguments += "-DANDROID_STL=c++_shared"
                // RNNoise's library with 16 KB-aligned segments (NDK r27 needs asking; r28 does it by default).
                arguments += "-DANDROID_SUPPORT_FLEXIBLE_PAGE_SIZES=ON"
            }
        }
        if (!splitApks) {
            ndk {
                abiFilters += appAbis
            }
        }
    }

    splits {
        abi {
            isEnable = splitApks
            reset()
            include(*appAbis.toTypedArray())
            isUniversalApk = true
        }
    }

    // Native libraries go compressed and are extracted at install: AGP 8.2 aligns uncompressed ones in the APK
    // to 4 KB only, which Android 15+ reports as not 16 KB page size compatible (AGP 8.5.1+ aligns them to
    // 16 KB, but needs Gradle 8.7).
    packaging {
        jniLibs {
            useLegacyPackaging = true
            // JNA ships libraries for ABIs the app has no build of; the universal APK would carry them.
            excludes += listOf("lib/armeabi/**", "lib/mips/**", "lib/mips64/**")
        }
    }

    externalNativeBuild {
        cmake {
            path = file("src/main/cpp/CMakeLists.txt")
            version = "3.22.1"
        }
    }

    sourceSets {
        getByName("main") {
            res.setSrcDirs(
                listOf(
                    "src/main/res/mobile",
                    "src/main/res/tv",
                    "src/main/res/shared"
                )
            )
            // The Unicode emoji list the desktop app and the browser extension share.
            assets.srcDirs("src/main/assets", "../../data/emoji")
        }
    }

    buildTypes {
        release {
            // R8 minify + resource shrink: removes unused code + unreferenced resources.
            // Typical savings on this app: APK ~25-40% smaller, fewer classes loaded at
            // startup, lower steady-state RAM. proguard-rules.pro covers IVS Player,
            // Gson model reflection, Glide AppGlideModule, Parcelize CREATORs, JNI
            // entry points, and WebView @JavascriptInterface methods.
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro"
            )
        }
        debug {
            applicationIdSuffix = ".debug"
            versionNameSuffix = "-debug"
            resValue("string", "app_name", "KCIKTV-TEST")
            resValue("string", "app_name_caps", "KCIKTV-TEST")
        }
    }
    
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_11
        targetCompatibility = JavaVersion.VERSION_11
    }
    
    kotlinOptions {
        jvmTarget = "11"
    }
    
    buildFeatures {
        viewBinding = true
        buildConfig = true
    }
}

dependencies {
    // AndroidX Core
    implementation("androidx.core:core-ktx:1.13.1")
    implementation("androidx.appcompat:appcompat:1.7.0")
    implementation("androidx.core:core-splashscreen:1.0.1")
    implementation("androidx.swiperefreshlayout:swiperefreshlayout:1.1.0")

    // Leanback for Android TV
    implementation("androidx.leanback:leanback:1.0.0")

    // Material Design
    implementation("com.google.android.material:material:1.12.0")

    // Lifecycle
    implementation("androidx.lifecycle:lifecycle-runtime-ktx:2.8.7")
    implementation("androidx.lifecycle:lifecycle-viewmodel-ktx:2.8.7")

    // WorkManager
    implementation("androidx.work:work-runtime-ktx:2.10.0")

    // Retrofit for API calls
    implementation("com.squareup.retrofit2:retrofit:2.11.0")
    implementation("com.squareup.retrofit2:converter-gson:2.11.0")
    implementation("com.squareup.okhttp3:okhttp:4.12.0")
    implementation("com.squareup.okhttp3:logging-interceptor:4.12.0")

    // Coroutines
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.9.0")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-core:1.9.0")
    
    // Glide for image loading
    implementation("com.github.bumptech.glide:glide:4.16.0")
    implementation("com.github.bumptech.glide:okhttp3-integration:4.16.0")
    implementation("jp.wasabeef:glide-transformations:4.3.0")
    kapt("com.github.bumptech.glide:compiler:4.16.0")
    
    // Amazon IVS Player for ultra-low latency.
    // 1.52.0 ships 16 KB page-aligned native libs (libplayercore.so) — required for
    // Android 15+ devices that use 16 KB memory pages (e.g. Pixel 8/9).
    implementation("com.amazonaws:ivs-player:1.52.0")

    // Pine: in-process ART method hooking to tap IVS decoded PCM at AudioTrackRenderer.render() for AI
    // noise suppression. Built from source (../pine): Maven's 0.3.0 has a 4 KB-aligned libpine.so.
    implementation(project(":pine"))

    // Gson
    implementation("com.google.code.gson:gson:2.11.0")

    // AndroidX WebKit - Provides WebSettingsCompat to remove X-Requested-With header
    implementation("androidx.webkit:webkit:1.12.1")
    
    // QR Code Generation
    implementation("com.google.zxing:core:3.5.3")
    
    // APNG for animated badges (with shared instance caching)
    implementation("com.github.penfeizhou.android.animation:apng:3.0.5")

    // Flexbox: the emote panel packs items of differing widths (collectibles are card-shaped),
    // which a fixed-cell GridLayoutManager can't do without leaving ragged gaps.
    implementation("com.google.android.flexbox:flexbox:3.0.0")
    
    // Firebase Analytics (Privacy-focused configuration)
    // Using 32.x for Kotlin 1.9.x compatibility
    implementation(platform("com.google.firebase:firebase-bom:32.7.0"))
    implementation("com.google.firebase:firebase-analytics")
    
    // Jsoup for HTML parsing (Link Previews)
    implementation("org.jsoup:jsoup:1.18.3")

    // QR Code Scanning
    implementation("com.journeyapps:zxing-android-embedded:4.3.0")

    // The Rust core (crates/kciktv-mobile): UniFFI's Kotlin bindings call it through JNA.
    // 5.17+: its libjnidispatch.so is 16 KB-aligned on every 64-bit ABI (5.15's x86_64 one wasn't).
    implementation("net.java.dev.jna:jna:5.17.0@aar")
}

// ---- Rust core -------------------------------------------------------------------------------
// cargoAndroid builds libkciktv_mobile.so for every ABI into src/main/jniLibs; kotlinBindings
// writes uniffi.kciktv_core / uniffi.kciktv_mobile into src/main/java/uniffi. Both outputs are
// git-ignored. -PskipCargo uses the last build.
val repoRoot: File = rootDir.parentFile
val cargo = if (OperatingSystem.current().isWindows) "cargo.exe" else "cargo"
val hostLibrary = when {
    OperatingSystem.current().isWindows -> "kciktv_mobile.dll"
    OperatingSystem.current().isMacOsX -> "libkciktv_mobile.dylib"
    else -> "libkciktv_mobile.so"
}
val rustSources = fileTree(repoRoot.resolve("crates")) { include("**/*.rs", "**/Cargo.toml") } +
    files(repoRoot.resolve("Cargo.toml"), repoRoot.resolve("Cargo.lock"))

// The Rust core is built with NDK r25: its BoringSSL built with r27 (the app's own C++ uses r27
// for 16 KB pages) times out every request. r25 already links its 64-bit library 16 KB aligned.
val rustNdk: File = android.sdkDirectory.resolve("ndk/25.1.8937393").takeIf { it.isDirectory } ?: android.ndkDirectory

val cargoAndroid by tasks.registering(Exec::class) {
    description = "Builds libkciktv_mobile.so for the app's ABIs"
    workingDir = repoRoot
    inputs.files(rustSources)
    outputs.dir("src/main/jniLibs")
    doFirst {
        environment("ANDROID_HOME", android.sdkDirectory.path)
        environment("ANDROID_NDK_HOME", rustNdk.path)
        // BoringSSL (the core's browser TLS) is built with CMake: the SDK's CMake and its Ninja,
        // since a Visual Studio generator can't target Android.
        val sdkCmake = android.sdkDirectory.resolve("cmake").listFiles()?.filter { it.resolve("bin").isDirectory }?.maxByOrNull { it.name }
        if (sdkCmake != null) {
            environment("PATH", sdkCmake.resolve("bin").path + File.pathSeparator + System.getenv("PATH"))
            environment("CMAKE_GENERATOR", "Ninja")
        }
    }
    val rustTargets = listOf("aarch64-linux-android", "armv7-linux-androideabi", "i686-linux-android", "x86_64-linux-android")
    // On Windows cargo-ndk names the NDK's clang with backslashes, which CMake reads as escapes in
    // the files it writes: BoringSSL's build is given the same compilers with forward slashes.
    val windowsCompilers = if (OperatingSystem.current().isWindows) {
        val bin = rustNdk.resolve("toolchains/llvm/prebuilt/windows-x86_64/bin").path.replace('\\', '/')
        rustTargets.flatMap { t ->
            listOf(
                "--config", "env.CC_$t.value='$bin/clang.exe'", "--config", "env.CC_$t.force=true",
                "--config", "env.CXX_$t.value='$bin/clang++.exe'", "--config", "env.CXX_$t.force=true",
            )
        }
    } else {
        emptyList()
    }
    commandLine(
        listOf(
            cargo, "ndk",
            "-t", "arm64-v8a", "-t", "armeabi-v7a", "-t", "x86", "-t", "x86_64",
            "--platform", "23",
            "-o", "android/app/src/main/jniLibs",
            "build", "--release", "-p", "kciktv-mobile", "--lib",
        ) + windowsCompilers,
    )
}

val cargoHost by tasks.registering(Exec::class) {
    description = "Builds kciktv-mobile for this computer, to read its interface"
    workingDir = repoRoot
    inputs.files(rustSources)
    outputs.file(repoRoot.resolve("target/debug/$hostLibrary"))
    commandLine(cargo, "build", "-p", "kciktv-mobile", "--lib")
}

val kotlinBindings by tasks.registering(Exec::class) {
    description = "Writes the Kotlin side of kciktv-mobile"
    dependsOn(cargoHost)
    workingDir = repoRoot
    inputs.file(repoRoot.resolve("target/debug/$hostLibrary"))
    outputs.dir("src/main/java/uniffi")
    commandLine(
        cargo, "run", "-q", "-p", "kciktv-mobile", "--bin", "uniffi-bindgen", "--",
        "generate", "--library", "target/debug/$hostLibrary", "--language", "kotlin",
        "--out-dir", "android/app/src/main/java", "--no-format",
    )
}

tasks.named("preBuild") {
    if (!project.hasProperty("skipCargo")) {
        dependsOn(cargoAndroid, kotlinBindings)
    }
}

if (file("google-services.json").exists()) {
    apply(plugin = "com.google.gms.google-services")
}
