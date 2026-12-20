package org.vertolis.agent

import android.hardware.input.InputManagerGlobal
import android.os.SystemClock
import android.view.InputDevice
import android.view.InputEvent
import android.view.KeyCharacterMap
import android.view.KeyEvent
import android.view.MotionEvent

/** What the desktop does in Android, as if the user touched it. */
object Input {

    /** The buttons of a phone, which the desktop draws under the whole phone and the mouse stands for. */
    private val BUTTONS = mapOf(
        "back" to KeyEvent.KEYCODE_BACK,
        "home" to KeyEvent.KEYCODE_HOME,
        "recents" to KeyEvent.KEYCODE_APP_SWITCH,
        "notifications" to KeyEvent.KEYCODE_NOTIFICATION,
        "volume_down" to KeyEvent.KEYCODE_VOLUME_DOWN,
        "volume_up" to KeyEvent.KEYCODE_VOLUME_UP,
        "power" to KeyEvent.KEYCODE_POWER,
    )

    /** `InputManager.INJECT_INPUT_EVENT_MODE_ASYNC`. */
    private const val WITHOUT_WAITING = 0

    // Not in the public SDK.
    private val SET_DISPLAY = InputEvent::class.java.getMethod("setDisplayId", Int::class.java)

    fun press(display: Int, button: String) =
        press(display, requireNotNull(BUTTONS[button]) { "unknown button $button" })

    fun press(display: Int, key: Int) {
        val now = SystemClock.uptimeMillis()
        for (action in listOf(KeyEvent.ACTION_DOWN, KeyEvent.ACTION_UP)) {
            val event = KeyEvent(
                now, now, action, key, 0, 0,
                KeyCharacterMap.VIRTUAL_KEYBOARD, 0, 0, InputDevice.SOURCE_KEYBOARD,
            )
            inject(display, event)
        }
    }

    fun inject(display: Int, event: InputEvent) {
        SET_DISPLAY.invoke(event, display)
        InputManagerGlobal.getInstance().injectInputEvent(event, WITHOUT_WAITING)
        if (event is MotionEvent) event.recycle()
    }
}
