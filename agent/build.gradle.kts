plugins {
    id("com.android.application") version "9.5.3"
    id("com.android.library") version "9.5.3" apply false
}

android {
    namespace = "org.vertolis.agent"
    compileSdk = 37

    defaultConfig {
        minSdk = 37
        targetSdk = 37
        versionCode = 1
        versionName = "1"
    }

    // The pictures of the devices that the desktop draws: their screens lie over Android. Only the
    // desktop shows the devices themselves.
    sourceSets["main"].assets.srcDir("../setup/Assets/Frames")
    androidResources {
        ignoreAssetsPattern = "!frame_*"
    }

    lint {
        // Only the Vertolis image runs this app, which grants it system permissions.
        disable += listOf("ProtectedPermissions", "QueryAllPackagesPermission")
    }
}

dependencies {
    compileOnly(project(":hidden-api"))
}

kotlin {
    jvmToolchain(21)
}
