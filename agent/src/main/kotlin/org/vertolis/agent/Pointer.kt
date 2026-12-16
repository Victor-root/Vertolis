package org.vertolis.agent

import android.hardware.input.InputManagerGlobal
import android.os.SystemClock
import android.view.InputDevice
import android.view.InputEvent
import android.view.KeyEvent
import android.view.MotionEvent

/** The mouse of the desktop. Apps see a real one, so text is selected as on a computer. */
class Pointer {

    private class State(var keys: Int = 0, var downTime: Long = 0, var hovering: Boolean = false)

    private val states = mutableMapOf<Int, State>()

    /** [keys] holds the mouse buttons and the modifier keys, as Windows counts them. */
    fun move(display: Int, x: Float, y: Float, keys: Int) {
        val state = states.getOrPut(display, ::State)
        val send = { action: Int, button: Int -> send(display, state, action, x, y, button) }

        if (buttons(state.keys) == buttons(keys)) {
            state.keys = keys
            state.hovering = buttons(keys) == 0
            send(if (state.hovering) MotionEvent.ACTION_HOVER_MOVE else MotionEvent.ACTION_MOVE, 0)
            return
        }
        for ((key, button) in BUTTONS) {
            if (state.keys and key == 0 || keys and key != 0) continue
            state.keys = state.keys and key.inv()
            send(MotionEvent.ACTION_BUTTON_RELEASE, button)
            if (buttons(state.keys) == 0) send(MotionEvent.ACTION_UP, 0)
        }
        for ((key, button) in BUTTONS) {
            if (state.keys and key != 0 || keys and key == 0) continue
            val isFirst = buttons(state.keys) == 0
            if (isFirst) leave(display, x, y)
            state.keys = state.keys and MODIFIERS.inv() or (keys and MODIFIERS) or key
            if (isFirst) {
                state.downTime = SystemClock.uptimeMillis()
                send(MotionEvent.ACTION_DOWN, 0)
            }
            send(MotionEvent.ACTION_BUTTON_PRESS, button)
        }
        state.keys = keys
    }

    fun leave(display: Int, x: Float, y: Float) {
        val state = states[display] ?: return
        if (!state.hovering) return
        state.hovering = false
        send(display, state, MotionEvent.ACTION_HOVER_EXIT, x, y, 0)
    }

    /** Movements are in steps of the wheel, positive to the right and away from the user. */
    fun scroll(display: Int, x: Float, y: Float, keys: Int, horizontal: Float, vertical: Float) {
        val state = states.getOrPut(display, ::State)
        state.keys = keys
        send(display, state, MotionEvent.ACTION_SCROLL, x, y, 0) {
            setAxisValue(MotionEvent.AXIS_HSCROLL, horizontal)
            setAxisValue(MotionEvent.AXIS_VSCROLL, vertical)
        }
    }

    private fun send(
        display: Int,
        state: State,
        action: Int,
        x: Float,
        y: Float,
        button: Int,
        describe: MotionEvent.PointerCoords.() -> Unit = {},
    ) {
        val now = SystemClock.uptimeMillis()
        val buttons = buttons(state.keys)
        val pointer = MotionEvent.PointerProperties().apply {
            id = 0
            toolType = MotionEvent.TOOL_TYPE_MOUSE
        }
        val position = MotionEvent.PointerCoords().apply {
            this.x = x
            this.y = y
            pressure = if (buttons != 0) 1f else 0f
            describe()
        }
        val event = MotionEvent.obtain(
            if (action in HOVERING) now else state.downTime, now, action,
            1, arrayOf(pointer), arrayOf(position), modifiers(state.keys), buttons,
            1f, 1f, 0, 0, InputDevice.SOURCE_MOUSE, 0,
        )
        SET_DISPLAY.invoke(event, display)
        if (button != 0) SET_ACTION_BUTTON.invoke(event, button)
        InputManagerGlobal.getInstance().injectInputEvent(event, WITHOUT_WAITING)
        event.recycle()
    }

    private fun buttons(keys: Int) = BUTTONS.entries.sumOf { (key, button) -> if (keys and key != 0) button else 0 }

    private fun modifiers(keys: Int) =
        (if (keys and KEY_SHIFT != 0) KeyEvent.META_SHIFT_ON or KeyEvent.META_SHIFT_LEFT_ON else 0) or
            (if (keys and KEY_CONTROL != 0) KeyEvent.META_CTRL_ON or KeyEvent.META_CTRL_LEFT_ON else 0)

    private companion object {
        // `MK_*` in Windows.
        const val KEY_SHIFT = 0x4
        const val KEY_CONTROL = 0x8
        const val MODIFIERS = KEY_SHIFT or KEY_CONTROL
        val BUTTONS = mapOf(
            0x1 to MotionEvent.BUTTON_PRIMARY,
            0x2 to MotionEvent.BUTTON_SECONDARY,
            0x10 to MotionEvent.BUTTON_TERTIARY,
        )

        val HOVERING = setOf(
            MotionEvent.ACTION_HOVER_MOVE,
            MotionEvent.ACTION_HOVER_EXIT,
            MotionEvent.ACTION_SCROLL,
        )

        /** `InputManager.INJECT_INPUT_EVENT_MODE_ASYNC`. */
        const val WITHOUT_WAITING = 0

        // These methods are not in the public SDK.
        val SET_DISPLAY = InputEvent::class.java.getMethod("setDisplayId", Int::class.java)
        val SET_ACTION_BUTTON = MotionEvent::class.java.getMethod("setActionButton", Int::class.java)
    }
}
