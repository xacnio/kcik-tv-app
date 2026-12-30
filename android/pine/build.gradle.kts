// Pine (github.com/canyie/pine, core module) built from source: Maven's top.canyie.pine:core:0.3.0 ships a
// libpine.so with 4 KB-aligned segments, which Android 15+ flags as not 16 KB page size compatible. Built
// here with the app's NDK and 16 KB alignment; the sources are Pine's master (after 0.3.0: Android 15 QPR1
// and 17 fixes). See NOTICE.md.
plugins {
    id("com.android.library")
}

android {
    namespace = "top.canyie.pine"
    compileSdk = 34
    ndkVersion = "27.0.12077973"

    defaultConfig {
        minSdk = 23
        consumerProguardFiles("consumer-rules.pro")
        externalNativeBuild {
            cmake {
                // Pine brings its own exception-free libc++ (the cxx prefab), as upstream builds it.
                arguments += listOf("-DANDROID_STL=none", "-DANDROID_SUPPORT_FLEXIBLE_PAGE_SIZES=ON")
                targets += "pine"
            }
        }
        // Pine's trampolines exist for ARM only (as upstream's own builds); x86 devices go without the hook.
        ndk {
            abiFilters += listOf("armeabi-v7a", "arm64-v8a")
        }
    }

    externalNativeBuild {
        cmake {
            path = file("src/main/cpp/CMakeLists.txt")
            version = "3.22.1"
        }
    }

    buildFeatures {
        prefab = true
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_11
        targetCompatibility = JavaVersion.VERSION_11
    }
}

dependencies {
    implementation("dev.rikka.ndk.thirdparty:cxx:1.2.0")
}
