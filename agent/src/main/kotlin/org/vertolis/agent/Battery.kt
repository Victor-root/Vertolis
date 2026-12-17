package org.vertolis.agent

import android.content.Context
import android.os.Bundle
import org.json.JSONObject

/** What the battery says: its own values, or those that the developer chose on the desktop. */
class Battery(private val context: Context) {

    @Synchronized
    fun simulate(wanted: JSONObject?) {
        val extras = Bundle().apply {
            putInt("level", wanted?.getInt("level") ?: REAL)
            putBoolean("plugged", wanted?.getBoolean("plugged") ?: false)
        }
        context.contentResolver.call(SYSTEM_PROVIDER, "battery", null, extras)
    }

    private companion object {
        /** Understood by the system component as the values of the battery itself. */
        const val REAL = -1
    }
}
