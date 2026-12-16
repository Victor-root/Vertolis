package org.vertolis.agent

import android.graphics.PointF
import android.graphics.RectF
import android.inputmethodservice.InputMethodService
import android.os.SystemClock
import android.text.InputType
import android.view.KeyEvent
import android.view.inputmethod.CursorAnchorInfo
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection

/**
 * The only input method of Android. It shows nothing at all: text comes from the keyboard of the
 * desktop, with the characters that Windows gives to each key.
 */
class KeyboardService : InputMethodService() {

    private val heldKeys = mutableSetOf<Int>()
    private var accent: String? = null

    /** The place on the screen of the field that has the keyboard, if its app tells it. */
    @Volatile
    private var field: RectF? = null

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
        field = null
        currentInputConnection?.requestCursorUpdates(
            InputConnection.CURSOR_UPDATE_IMMEDIATE or InputConnection.CURSOR_UPDATE_MONITOR,
            InputConnection.CURSOR_UPDATE_FILTER_EDITOR_BOUNDS,
        )
        Journal.detail(Journal.Tag.KEYBOARD) {
            "field of ${attribute?.packageName}, type ${attribute?.inputType?.toString(16)}, restarting $restarting"
        }
    }

    override fun onFinishInput() {
        field = null
        super.onFinishInput()
    }

    override fun onUpdateCursorAnchorInfo(info: CursorAnchorInfo) {
        val bounds = info.editorBoundsInfo?.editorBounds?.let { RectF(it).also(info.matrix::mapRect) }
        if (bounds == field) return
        field = bounds
        Journal.detail(Journal.Tag.KEYBOARD) { "the field is at $bounds" }
    }

    fun edits(place: PointF) = field?.contains(place.x, place.y) == true

    override fun onKeyDown(keyCode: Int, event: KeyEvent): Boolean {
        if (KeyEvent.isModifierKey(keyCode)) return false
        Probe.acted("key")
        // Never which key it is.
        Journal.detail(Journal.Tag.KEYBOARD) {
            "key received ${SystemClock.uptimeMillis() - event.eventTime} ms after it was pressed, " +
                if (isEditing()) "for a text" else "for the app"
        }
        if (!isEditing()) return false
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
