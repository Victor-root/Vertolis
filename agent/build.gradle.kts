plugins {
    id("com.android.application") version "9.5.3"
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

    lint {
        // Only the Vertolis image runs this app, which grants it system permissions.
        disable += "ProtectedPermissions"
    }
}

kotlin {
    jvmToolchain(21)
}
