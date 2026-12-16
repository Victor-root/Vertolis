package org.vertolis.agent

import android.content.Context
import android.graphics.PointF
import android.hardware.input.InputManagerGlobal
import android.os.SystemClock
import android.view.InputDevice
import android.view.InputEvent
import android.view.KeyCharacterMap
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.ViewConfiguration
import kotlin.math.hypot

/**
 * The mouse of the desktop. Apps see a real one, so text is selected as on a computer, until it drags
 * something: most apps only scroll under a finger.
 */
class Pointer(private val context: Context) {

    private class State {
        var keys = 0
        var downTime = 0L
        var hovering = false
        var start = PointF()
        var gesture = Gesture.CLICK
    }

    private enum class Gesture { CLICK, MOUSE_DRAG, FINGER_DRAG }

    /** Phones have no right button, and most apps would take it for the left one. */
    @Volatile
    var rightClickGoesBack = true

    @Volatile
    var dragScrolls = true

    private val states = mutableMapOf<Int, State>()
    private var rightButtonHeld = false

    /** [keys] holds the mouse buttons and the modifier keys, as Windows counts them. */
    fun move(display: Int, x: Float, y: Float, allKeys: Int) {
        val state = states.getOrPut(display, ::State)
        val keys = if (rightClickGoesBack) allKeys and KEY_RIGHT_BUTTON.inv() else allKeys
        if (keys != allKeys && !rightButtonHeld && buttons(keys) == 0) goBack(display)
        rightButtonHeld = keys != allKeys
        val send = { action: Int, button: Int -> send(display, state, action, x, y, button) }

        if (buttons(state.keys) == buttons(keys)) {
            state.keys = keys
            state.hovering = buttons(keys) == 0
            if (!state.hovering && state.gesture == Gesture.CLICK) startDrag(display, state, x, y)
            if (state.gesture == Gesture.FINGER_DRAG) return touch(display, state, MotionEvent.ACTION_MOVE, x, y)
            send(if (state.hovering) MotionEvent.ACTION_HOVER_MOVE else MotionEvent.ACTION_MOVE, 0)
            return
        }
        if (state.gesture == Gesture.FINGER_DRAG) {
            // Other buttons do nothing until the finger is up.
            if (keys and KEY_LEFT_BUTTON != 0) return
            touch(display, state, MotionEvent.ACTION_UP, x, y)
            state.gesture = Gesture.CLICK
            state.keys = state.keys and MODIFIERS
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
                state.start = PointF(x, y)
                state.gesture = Gesture.CLICK
                Probe.acted("click")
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
        state.keys = state.keys and MODIFIERS.inv() or (keys and MODIFIERS)
        Probe.acted("wheel")
        send(display, state, MotionEvent.ACTION_SCROLL, x, y, 0) {
            setAxisValue(MotionEvent.AXIS_HSCROLL, horizontal)
            setAxisValue(MotionEvent.AXIS_VSCROLL, vertical)
        }
    }

    /** A button that moves away soon after it went down scrolls, except where it selects text. */
    private fun startDrag(display: Int, state: State, x: Float, y: Float) {
        val start = state.start
        if (hypot(x - start.x, y - start.y) <= ViewConfiguration.get(context).scaledTouchSlop) return
        val isLong = SystemClock.uptimeMillis() - state.downTime >= ViewConfiguration.getLongPressTimeout()
        val selects = KeyboardService.instance?.edits(start) == true
        if (!dragScrolls || buttons(state.keys) != MotionEvent.BUTTON_PRIMARY || isLong || selects) {
            state.gesture = Gesture.MOUSE_DRAG
            return
        }
        send(display, state, MotionEvent.ACTION_CANCEL, start.x, start.y, 0)
        state.gesture = Gesture.FINGER_DRAG
        state.downTime = SystemClock.uptimeMillis()
        touch(display, state, MotionEvent.ACTION_DOWN, start.x, start.y)
    }

    private fun touch(display: Int, state: State, action: Int, x: Float, y: Float) = inject(
        display,
        MotionEvent.obtain(
            state.downTime, SystemClock.uptimeMillis(), action, x, y, 1f, 1f, 0, 1f, 1f, 0, 0,
        ).apply { source = InputDevice.SOURCE_TOUCHSCREEN },
    )

    private fun goBack(display: Int) {
        Probe.acted("back")
        val now = SystemClock.uptimeMillis()
        for (action in listOf(KeyEvent.ACTION_DOWN, KeyEvent.ACTION_UP)) {
            val event = KeyEvent(
                now, now, action, KeyEvent.KEYCODE_BACK, 0, 0,
                KeyCharacterMap.VIRTUAL_KEYBOARD, 0, 0, InputDevice.SOURCE_KEYBOARD,
            )
            inject(display, event)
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
        if (button != 0) SET_ACTION_BUTTON.invoke(event, button)
        inject(display, event)
    }

    private fun inject(display: Int, event: InputEvent) {
        SET_DISPLAY.invoke(event, display)
        InputManagerGlobal.getInstance().injectInputEvent(event, WITHOUT_WAITING)
        if (event is MotionEvent) event.recycle()
    }

    private fun buttons(keys: Int) = BUTTONS.entries.sumOf { (key, button) -> if (keys and key != 0) button else 0 }

    private fun modifiers(keys: Int) =
        (if (keys and KEY_SHIFT != 0) KeyEvent.META_SHIFT_ON or KeyEvent.META_SHIFT_LEFT_ON else 0) or
            (if (keys and KEY_CONTROL != 0) KeyEvent.META_CTRL_ON or KeyEvent.META_CTRL_LEFT_ON else 0)

    private companion object {
        // `MK_*` in Windows.
        const val KEY_LEFT_BUTTON = 0x1
        const val KEY_RIGHT_BUTTON = 0x2
        const val KEY_SHIFT = 0x4
        const val KEY_CONTROL = 0x8
        const val MODIFIERS = KEY_SHIFT or KEY_CONTROL
        val BUTTONS = mapOf(
            KEY_LEFT_BUTTON to MotionEvent.BUTTON_PRIMARY,
            KEY_RIGHT_BUTTON to MotionEvent.BUTTON_SECONDARY,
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
