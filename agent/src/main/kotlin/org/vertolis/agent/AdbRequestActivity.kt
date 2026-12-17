package org.vertolis.agent

import android.app.Activity
import android.os.Bundle

/**
 * Android opens it to ask whether a computer with an unknown key may use adb. The desktop has already
 * given the only one that may.
 */
class AdbRequestActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        Adb(this).refuse()
        Journal.say(Journal.Tag.ADB, "a computer with an unknown key was refused")
        finish()
    }
}
