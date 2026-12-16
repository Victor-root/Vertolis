package org.vertolis.agent

import android.inputmethodservice.InputMethodService
import android.text.InputType
import android.view.KeyEvent
import android.view.inputmethod.EditorInfo

/**
 * The only input method of Android. It shows nothing at all: text comes from the keyboard of the
 * desktop, with the characters that Windows gives to each key.
 */
class KeyboardService : InputMethodService() {

    private val heldKeys = mutableSetOf<Int>()
    private var accent: String? = null

    override fun onCreate() {
        super.onCreate()
        instance = this
    }

    override fun onDestroy() {
        instance = null
        super.onDestroy()
    }

    override fun onEvaluateFullscreenMode() = false

    override fun onEvaluateInputViewShown(): Boolean {
        super.onEvaluateInputViewShown()
        return false
    }

    override fun onShowInputRequested(flags: Int, configChange: Boolean) = false

    override fun onStartInput(attribute: EditorInfo?, restarting: Boolean) {
        super.onStartInput(attribute, restarting)
        if (!restarting) accent = null
    }

    override fun onKeyDown(keyCode: Int, event: KeyEvent): Boolean {
        if (KeyEvent.isModifierKey(keyCode) || !isEditing()) return false
        val entry = entry(event)
        val pending = accent
        accent = null
        when {
            entry == null -> {
                // Backspace takes back an accent that still waits for its letter.
                if (pending == null || keyCode != KeyEvent.KEYCODE_DEL) return false
            }
            pending != null -> type(Keymap.current?.combine(pending, entry.text) ?: entry.text)
            entry.isDead -> accent = entry.text
            else -> type(entry.text)
        }
        heldKeys.add(event.scanCode)
        return true
    }

    override fun onKeyUp(keyCode: Int, event: KeyEvent): Boolean = heldKeys.remove(event.scanCode)

    /** Types text that has no key, such as an emoji picked on the desktop. */
    fun typeLater(text: String) = mainExecutor.execute { if (isEditing()) type(text) }

    private fun type(text: String) {
        currentInputConnection?.commitText(text, 1)
    }

    /** Games and terminals read the keys themselves. */
    private fun isEditing(): Boolean =
        currentInputConnection != null &&
            currentInputEditorInfo.let { it != null && it.inputType != InputType.TYPE_NULL }

    private fun entry(event: KeyEvent): Keymap.Entry? {
        // Windows reports AltGr as Ctrl and Alt together.
        val altGr = event.metaState and KeyEvent.META_ALT_RIGHT_ON != 0 || event.isCtrlPressed && event.isAltPressed
        if (event.isMetaPressed || !altGr && (event.isCtrlPressed || event.isAltPressed)) return null
        return Keymap.current?.entry(event.scanCode, event.isShiftPressed, altGr, event.isCapsLockOn)
    }

    companion object {
        @Volatile
        var instance: KeyboardService? = null
            private set
    }
}
