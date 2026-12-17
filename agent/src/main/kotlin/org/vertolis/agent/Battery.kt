package org.vertolis.agent

import android.content.Context
import android.os.Bundle
import android.os.PowerManager
import org.json.JSONObject

/** What the battery says: its own values, or those that the developer chose on the desktop. */
class Battery(private val context: Context) {

    /** The screen of Android stays on while it believes it is plugged in, which a simulation may change. */
    private val awake = context.getSystemService(PowerManager::class.java)
        .newWakeLock(SCREEN_ON, "Vertolis:battery")
        .apply { setReferenceCounted(false) }

    @Synchronized
    fun simulate(wanted: JSONObject?) {
        val extras = Bundle().apply {
            putInt("level", wanted?.getInt("level") ?: REAL)
            putBoolean("plugged", wanted?.getBoolean("plugged") ?: false)
        }
        context.contentResolver.call(SYSTEM_PROVIDER, "battery", null, extras)
        if (wanted != null && !wanted.getBoolean("plugged")) awake.acquire() else awake.release()
    }

    private companion object {
        /** Understood by the system component as the values of the battery itself. */
        const val REAL = -1

        /** Deprecated for apps, which have their windows for that. The agent has none to show. */
        @Suppress("DEPRECATION")
        const val SCREEN_ON = PowerManager.SCREEN_BRIGHT_WAKE_LOCK or PowerManager.ACQUIRE_CAUSES_WAKEUP
    }
}
