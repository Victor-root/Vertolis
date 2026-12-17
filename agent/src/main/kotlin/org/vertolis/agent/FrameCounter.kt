package org.vertolis.agent

import android.content.Context
import android.content.res.Configuration
import android.content.res.Resources
import android.graphics.Color
import android.graphics.PixelFormat
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.util.TypedValue
import android.view.Gravity
import android.view.WindowManager
import android.widget.TextView
import android.window.TaskFpsCallback
import java.util.concurrent.Executor
import kotlin.math.roundToInt

/** Shows over the app in front how many images it draws each second. */
class FrameCounter(private val context: Context) {

    private val windows = context.getSystemService(WindowManager::class.java)
    private var view: TextView? = null
    private var task: Int? = null
    private var callback: TaskFpsCallback? = null

    /** The methods of this class may be called from any thread. */
    private val executor = Executor { context.mainExecutor.execute(it) }

    fun show(wanted: Boolean) = executor.execute {
        if (wanted == (view != null)) return@execute
        if (wanted) {
            view = label().also { windows.addView(it, parameters()) }
        } else {
            windows.removeView(view)
            view = null
        }
        count()
    }

    fun follow(newTask: Int?) = executor.execute {
        if (task == newTask) return@execute
        task = newTask
        count()
    }

    private fun count() {
        callback?.let { UNREGISTER.invoke(windows, it) }
        callback = null
        val label = view ?: return
        label.text = "0"
        val counted = task ?: return
        callback = object : TaskFpsCallback() {
            override fun onFpsReported(fps: Float) {
                label.text = fps.roundToInt().toString()
            }
        }.also { REGISTER.invoke(windows, counted, executor, it) }
    }

    private inner class Label : TextView(context) {
        /** The system bars come and go with the whole phone. */
        override fun onConfigurationChanged(configuration: Configuration) {
            super.onConfigurationChanged(configuration)
            if (isAttachedToWindow) windows.updateViewLayout(this, parameters())
        }
    }

    private fun label() = Label().apply {
        setTextSize(TypedValue.COMPLEX_UNIT_DIP, TEXT_SIZE)
        setTextColor(TEXT_COLOR)
        typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
        fontFeatureSettings = "tnum"
        gravity = Gravity.CENTER
        minWidth = pixels(MIN_WIDTH)
        setPadding(pixels(PADDING), pixels(PADDING / 4), pixels(PADDING), pixels(PADDING / 4))
        background = GradientDrawable().apply {
            setColor(BACKGROUND_COLOR)
            cornerRadius = pixels(RADIUS).toFloat()
        }
    }

    private fun parameters() = WindowManager.LayoutParams(
        WindowManager.LayoutParams.WRAP_CONTENT,
        WindowManager.LayoutParams.WRAP_CONTENT,
        TYPE_SYSTEM_OVERLAY,
        WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE,
        PixelFormat.TRANSLUCENT,
    ).apply {
        title = "VertolisFrames"
        gravity = Gravity.TOP or Gravity.END
        x = pixels(MARGIN)
        y = pixels(MARGIN) + context.resources.getDimensionPixelSize(STATUS_BAR_HEIGHT)
    }

    private fun pixels(size: Int) =
        TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, size.toFloat(), context.resources.displayMetrics).roundToInt()

    private companion object {
        /** `WindowManager.LayoutParams.TYPE_SYSTEM_OVERLAY`, deprecated for other apps only. */
        const val TYPE_SYSTEM_OVERLAY = 2006

        val STATUS_BAR_HEIGHT = Resources.getSystem().getIdentifier("status_bar_height", "dimen", "android")

        // In dp.
        const val TEXT_SIZE = 13f
        const val MIN_WIDTH = 40
        const val PADDING = 10
        const val RADIUS = 12
        const val MARGIN = 10

        val TEXT_COLOR = Color.rgb(0x8C, 0xF2, 0xBA)
        val BACKGROUND_COLOR = Color.argb(0xEB, 0x05, 0x20, 0x17)

        // These methods are not in the public SDK.
        val REGISTER = WindowManager::class.java.getMethod(
            "registerTaskFpsCallback", Int::class.java, Executor::class.java, TaskFpsCallback::class.java,
        )
        val UNREGISTER =
            WindowManager::class.java.getMethod("unregisterTaskFpsCallback", TaskFpsCallback::class.java)
    }
}
