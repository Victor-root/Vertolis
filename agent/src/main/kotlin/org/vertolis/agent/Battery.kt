package org.vertolis.agent

import android.content.Context
import android.os.Bundle
import org.json.JSONObject

/** The battery that Android shows: the one of the computer, or values chosen by a developer. */
class Battery(private val context: Context) {

    @Synchronized
    fun show(battery: JSONObject) {
        val extras = Bundle().apply {
            putInt("level", battery.getInt("level"))
            putBoolean("plugged", battery.getBoolean("plugged"))
        }
        context.contentResolver.call(SYSTEM_PROVIDER, "battery", null, extras)
    }
}
