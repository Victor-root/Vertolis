package org.vertolis.agent

import android.app.ActivityTaskManager
import android.content.Context
import android.hardware.display.DisplayManager
import android.os.Parcel
import android.os.RemoteCallback
import android.os.SystemClock
import android.view.KeyEvent
import android.widget.Toast
import android.window.BackAnimationAdapter
import android.window.BackNavigationInfo

/**
 * In the window of a single app, going back from its first screen would close the app and its window. As
 * many apps do, the first time only warns, and going back again soon after closes it.
 */
class BackGuard(private val context: Context, private val showsPhone: (Int) -> Boolean) {

    private var warnedDisplay: Int? = null
    private var warnedAt = 0L

    @Synchronized
    fun goBack(display: Int) {
        val isWarned = warnedDisplay == display && SystemClock.uptimeMillis() - warnedAt < WARNING_MS
        if (!isWarned && !showsPhone(display) && wouldLeave(display)) {
            warnedDisplay = display
            warnedAt = SystemClock.uptimeMillis()
            val shown = context.getSystemService(DisplayManager::class.java).getDisplay(display)
            context.mainExecutor.execute {
                // On the display of the window, where the toast is drawn.
                val there = shown?.let(context::createDisplayContext) ?: context
                Toast.makeText(there, R.string.back_closes_app, Toast.LENGTH_SHORT).show()
            }
            return
        }
        warnedDisplay = null
        Input.press(display, KeyEvent.KEYCODE_BACK)
    }

    /** Asks Android where going back leads, as the back gesture does, and cancels it. */
    private fun wouldLeave(display: Int): Boolean = try {
        val tasks = ActivityTaskManager.getService()
        tasks.focusTopTask(display)
        val navigation = tasks.startBackNavigation(RemoteCallback {}, withoutAnimation(display))
        navigation?.onBackNavigationFinished(false)
        navigation?.type == BackNavigationInfo.TYPE_RETURN_TO_HOME
    } catch (e: RuntimeException) {
        Journal.say(Journal.Tag.WINDOW, "where going back leads is unknown: $e")
        false
    }

    /** Says where the back gesture starts, and plays no animation. */
    private fun withoutAnimation(display: Int): BackAnimationAdapter {
        val parcel = Parcel.obtain()
        try {
            parcel.writeStrongBinder(null)
            // The size of the animations, then the animations: none.
            parcel.writeInt(0)
            parcel.writeIntArray(IntArray(0))
            parcel.writeInt(display)
            parcel.setDataPosition(0)
            return BackAnimationAdapter.CREATOR.createFromParcel(parcel)
        } finally {
            parcel.recycle()
        }
    }

    private companion object {
        /** As long as the warning shows. */
        const val WARNING_MS = 2000L
    }
}
