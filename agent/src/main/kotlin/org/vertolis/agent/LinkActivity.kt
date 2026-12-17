package org.vertolis.agent

import android.app.Activity
import android.os.Bundle

/** The web browser of Android until the user installs another one: links open in the one of the desktop. */
class LinkActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        intent.dataString?.takeIf { it.length <= LONGEST }?.let { listener?.invoke(it) }
        finish()
    }

    companion object {
        private const val LONGEST = 8192

        @Volatile
        var listener: ((String) -> Unit)? = null
    }
}
