// Signatures of the Android classes that the public SDK leaves out. Nothing here is packaged.
plugins {
    id("com.android.library")
}

android {
    namespace = "org.vertolis.hiddenapi"
    compileSdk = 37

    defaultConfig {
        minSdk = 37
    }
}
