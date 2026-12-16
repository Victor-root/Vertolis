package org.vertolis.agent

import android.content.Context
import android.hardware.input.InputManager
import android.os.SystemClock
import android.view.InputDevice
import android.view.InputEvent
import android.view.MotionEvent

/** What a mouse can do and the touchscreen of the engine cannot. */
class Pointer(context: Context) {

    private val inputs = context.getSystemService(InputManager::class.java)

    /** Movements are in steps of the wheel, positive to the right and away from the user. */
    fun scroll(display: Int, x: Float, y: Float, horizontal: Float, vertical: Float) {
        val now = SystemClock.uptimeMillis()
        val pointer = MotionEvent.PointerProperties().apply {
            id = 0
            toolType = MotionEvent.TOOL_TYPE_MOUSE
        }
        val position = MotionEvent.PointerCoords().apply {
            this.x = x
            this.y = y
            setAxisValue(MotionEvent.AXIS_HSCROLL, horizontal)
            setAxisValue(MotionEvent.AXIS_VSCROLL, vertical)
        }
        val event = MotionEvent.obtain(
            now, now, MotionEvent.ACTION_SCROLL, 1, arrayOf(pointer), arrayOf(position),
            0, 0, 1f, 1f, 0, 0, InputDevice.SOURCE_MOUSE, 0,
        )
        SET_DISPLAY.invoke(event, display)
        val accepted = INJECT.invoke(inputs, event, WITHOUT_WAITING) as Boolean
        event.recycle()
        check(accepted) { "Android refused to scroll" }
    }

    private companion object {
        /** `InputManager.INJECT_INPUT_EVENT_MODE_ASYNC`. */
        const val WITHOUT_WAITING = 0

        // These methods are not in the public SDK.
        val SET_DISPLAY = InputEvent::class.java.getMethod("setDisplayId", Int::class.java)
        val INJECT = InputManager::class.java.getMethod("injectInputEvent", InputEvent::class.java, Int::class.java)
    }
}
