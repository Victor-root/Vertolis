package org.vertolis.agent

import android.content.Context
import android.debug.IAdbManager
import android.os.Bundle
import android.provider.Settings

/** The tools of developers, which the desktop turns on and off. */
class Adb(private val context: Context) {

    private val service by lazy {
        IAdbManager.Stub.asInterface(SystemServices.find("adb") ?: throw IllegalStateException("there is no adb here"))
    }

    fun enable(wanted: Boolean) {
        val resolver = context.contentResolver
        val isEnabled = Settings.Global.getInt(resolver, Settings.Global.ADB_ENABLED, 0) != 0
        if (isEnabled == wanted) return
        if (!wanted) service.clearDebuggingKeys()
        Settings.Global.putInt(resolver, Settings.Global.ADB_ENABLED, if (wanted) 1 else 0)
    }

    /**
     * Only who has the private half of this key can then use adb. Allowing it when it is presented would
     * prove nothing, as adb asks for no signature then.
     */
    fun allow(key: String) {
        val extras = Bundle().apply { putString("key", key) }
        context.contentResolver.call(SYSTEM_PROVIDER, "allow_adb_key", null, extras)
    }

    fun refuse() = service.denyDebugging()
}
