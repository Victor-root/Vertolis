package org.vertolis.agent

import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.os.PersistableBundle
import org.json.JSONObject

/** Shares copied text with the desktop. Android lets the input method see it at any time. */
class Clipboard(context: Context) {

    private val manager = context.getSystemService(ClipboardManager::class.java)
    private var listener: ((JSONObject) -> Unit)? = null

    /** The last text that went from one side to the other, which must not come back. */
    @Volatile
    private var shared: String? = null

    private val changed = ClipboardManager.OnPrimaryClipChangedListener(::send)

    var isEnabled = false
        set(wanted) {
            if (field == wanted) return
            field = wanted
            if (wanted) manager.addPrimaryClipChangedListener(changed) else manager.removePrimaryClipChangedListener(changed)
        }

    fun listen(listener: (JSONObject) -> Unit) {
        this.listener = listener
    }

    fun receive(text: String, isSecret: Boolean) {
        if (!isEnabled || text == shared) return
        shared = text
        val clip = ClipData.newPlainText(null, text)
        clip.description.extras = PersistableBundle().apply { putBoolean(ClipDescription.EXTRA_IS_SENSITIVE, isSecret) }
        manager.setPrimaryClip(clip)
    }

    private fun send() {
        val clip = manager.primaryClip ?: return
        val text = clip.takeIf { it.itemCount > 0 }?.getItemAt(0)?.text?.toString() ?: return
        if (text == shared || text.length > LONGEST) return
        shared = text
        val isSecret = clip.description.extras?.getBoolean(ClipDescription.EXTRA_IS_SENSITIVE) == true
        listener?.invoke(JSONObject().put("type", "clipboard").put("text", text).put("secret", isSecret))
    }

    private companion object {
        const val LONGEST = 200_000
    }
}
