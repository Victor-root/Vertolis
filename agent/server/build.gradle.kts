// What only the system itself can do. Runs inside its main process, so it stays as small as possible.
plugins {
    id("com.android.application")
}

android {
    namespace = "org.vertolis.server"
    compileSdk = 37

    defaultConfig {
        minSdk = 37
        targetSdk = 37
        versionCode = 1
        versionName = "1"
    }
}

dependencies {
    compileOnly(project(":hidden-api"))
}

kotlin {
    jvmToolchain(21)
}
