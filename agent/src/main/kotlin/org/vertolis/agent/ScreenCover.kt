package org.vertolis.agent

import android.animation.Animator
import android.animation.AnimatorListenerAdapter
import android.animation.ValueAnimator
import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.ImageDecoder
import android.graphics.Paint
import android.graphics.Path
import android.graphics.PixelFormat
import android.graphics.Rect
import android.graphics.RectF
import android.hardware.display.DisplayManager
import android.view.Display
import android.view.View
import android.view.WindowManager
import android.view.animation.LinearInterpolator
import android.view.animation.PathInterpolator
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import org.json.JSONObject

/**
 * What lies over a whole display, above Android itself.
 *
 * Over the phone in the main window of Vertolis: the rounded corners and the camera of the device around
 * it, as Android Studio lays the mask of a device over its screen. In the picture of Android itself, they
 * follow it exactly. Screenshots leave them out, as those of a real phone. The desktop asks for a picture
 * of the assets, or for corners of a color and a radius in pixels.
 *
 * Over any display, a dark veil while Android lays it out anew: the picture fades out and back in, with a
 * spinner if that takes a while, instead of a picture that breaks up.
 */
class ScreenCover(private val context: Context) {

    private val displays = context.getSystemService(DisplayManager::class.java)
    private val views = mutableMapOf<Int, CoverView>()

    /** Over the phone, which shows on the default display. */
    fun show(cover: JSONObject?) = onMainThread {
        val current = views[Display.DEFAULT_DISPLAY]
        if (current?.cover?.toString() == cover?.toString()) return@onMainThread
        val isVeiled = current?.isVeiled == true
        current?.let(::remove)
        if (cover != null || isVeiled) add(Display.DEFAULT_DISPLAY, cover).veil(isVeiled, animated = false)
    }

    /**
     * Returns once the picture is hidden, or as soon as the veil starts to go. It comes at once over a picture
     * that has already lost its shape, as when the window was maximized: fading it would show it.
     */
    fun veil(display: Int, on: Boolean, atOnce: Boolean) {
        val hidden = CountDownLatch(1)
        onMainThread {
            val view = views[display] ?: if (on) add(display, null) else null
            if (view == null) hidden.countDown() else view.veil(on, animated = true, atOnce, hidden::countDown)
        }
        hidden.await(VEIL_TIMEOUT_MS, TimeUnit.MILLISECONDS)
    }

    private fun add(display: Int, cover: JSONObject?): CoverView {
        val shown = requireNotNull(displays.getDisplay(display)) { "display $display is gone" }
        val windowContext = context.createWindowContext(shown, TYPE_NAVIGATION_BAR_PANEL, null)
        val view = CoverView(windowContext, display, cover)
        windowContext.getSystemService(WindowManager::class.java).addView(view, parameters())
        views[display] = view
        return view
    }

    private fun remove(view: CoverView) {
        view.stop()
        view.context.getSystemService(WindowManager::class.java).removeView(view)
        views.remove(view.shownOn)
    }

    private fun onMainThread(action: () -> Unit) = context.mainExecutor.execute(action)

    private inner class CoverView(windowContext: Context, val shownOn: Int, val cover: JSONObject?) : View(windowContext) {
        private val paint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
        private val corners = Path()
        private var picture: Bitmap? = null

        private val spinnerPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.STROKE
            strokeCap = Paint.Cap.ROUND
            strokeWidth = SPINNER_STROKE_DP * resources.displayMetrics.density
        }
        private val spinnerBounds = RectF()

        /** From 0, the picture of Android, to 1, all dark. */
        private var veilShare = 0f
        private var spinnerShare = 0f
        private var veilAnimation: ValueAnimator? = null
        private var spinnerAnimation: ValueAnimator? = null
        private var turning: ValueAnimator? = null
        var isVeiled = false
            private set

        fun veil(on: Boolean, animated: Boolean, atOnce: Boolean = false, hidden: () -> Unit = {}) {
            isVeiled = on
            veilAnimation?.cancel()
            spinnerAnimation?.cancel()
            if (on) startTurning()
            if (!animated) {
                veilShare = if (on) 1f else 0f
                spinnerShare = if (on) 1f else 0f
                if (!on) stopTurning()
                invalidate()
                hidden()
                return
            }
            if (!on) hidden()
            val length = if (on) (if (atOnce) 0 else VEIL_IN_MS) else VEIL_OUT_MS
            veilAnimation = animate(veilShare, if (on) 1f else 0f, length, 0) {
                veilShare = it
            }.apply {
                whenDone {
                    when {
                        on -> hidden()
                        cover == null -> remove(this@CoverView)
                        else -> stopTurning()
                    }
                }
                start()
            }
            // A spinner that flashes for a quick change would be noise.
            spinnerAnimation = animate(spinnerShare, if (on) 1f else 0f, SPINNER_FADE_MS, if (on) SPINNER_DELAY_MS else 0) {
                spinnerShare = it
            }.apply { start() }
        }

        fun stop() {
            veilAnimation?.cancel()
            spinnerAnimation?.cancel()
            stopTurning()
        }

        private fun animate(from: Float, to: Float, length: Long, delay: Long, step: (Float) -> Unit) =
            ValueAnimator.ofFloat(from, to).apply {
                duration = length
                startDelay = delay
                interpolator = EASE
                addUpdateListener {
                    step(it.animatedValue as Float)
                    invalidate()
                }
            }

        private fun ValueAnimator.whenDone(action: () -> Unit) = addListener(object : AnimatorListenerAdapter() {
            private var isCancelled = false

            override fun onAnimationCancel(animation: Animator) {
                isCancelled = true
            }

            override fun onAnimationEnd(animation: Animator) {
                if (!isCancelled) action()
            }
        })

        private fun startTurning() {
            if (turning != null) return
            turning = ValueAnimator.ofFloat(0f, 1f).apply {
                duration = TURN_MS
                repeatCount = ValueAnimator.INFINITE
                interpolator = LinearInterpolator()
                addUpdateListener { if (spinnerShare > 0f) invalidate() }
                start()
            }
        }

        private fun stopTurning() {
            turning?.cancel()
            turning = null
        }

        override fun onSizeChanged(width: Int, height: Int, oldWidth: Int, oldHeight: Int) {
            picture?.recycle()
            picture = null
            corners.reset()
            if (width == 0 || height == 0 || cover == null) return
            val name = cover.optString(PICTURE)
            if (name.isNotEmpty()) {
                // Scaled once by the decoder, which samples better than a scaled drawing.
                val source = ImageDecoder.createSource(context.assets, name)
                picture = ImageDecoder.decodeBitmap(source) { decoder, _, _ -> decoder.setTargetSize(width, height) }
                return
            }
            val radius = cover.getInt(RADIUS).toFloat()
            paint.color = cover.getInt(COLOR)
            corners.addRect(0f, 0f, width.toFloat(), height.toFloat(), Path.Direction.CW)
            corners.op(
                Path().apply { addRoundRect(RectF(0f, 0f, width.toFloat(), height.toFloat()), radius, radius, Path.Direction.CW) },
                Path.Op.DIFFERENCE,
            )
        }

        override fun onDraw(canvas: Canvas) {
            if (veilShare > 0f) {
                canvas.drawColor(Color.argb(veilShare, 0f, 0f, 0f))
                drawSpinner(canvas)
            }
            val shown = picture
            if (shown != null) {
                canvas.drawBitmap(shown, null, Rect(0, 0, width, height), paint)
            } else if (cover != null) {
                canvas.drawPath(corners, paint)
            }
        }

        /**
         * As the progress indicators of Android: an arc that turns while it grows, then while its start
         * catches up with its end. Each cycle ends where the next one starts.
         */
        private fun drawSpinner(canvas: Canvas) {
            val share = spinnerShare * veilShare
            val time = turning?.animatedFraction ?: return
            if (share <= 0f) return
            val radius = SPINNER_RADIUS_DP * resources.displayMetrics.density
            spinnerBounds.set(width / 2f - radius, height / 2f - radius, width / 2f + radius, height / 2f + radius)
            spinnerPaint.color = Color.argb(share * SPINNER_ALPHA, 1f, 1f, 1f)
            val isGrowing = time < 0.5f
            val growth = EASE.getInterpolation(if (isGrowing) time * 2 else 2 - time * 2)
            val sweep = MIN_SWEEP + (MAX_SWEEP - MIN_SWEEP) * growth
            val start = time * TURN_PER_CYCLE + if (isGrowing) 0f else MAX_SWEEP - sweep
            canvas.drawArc(spinnerBounds, start - QUARTER_TURN, sweep, false, spinnerPaint)
        }
    }

    private fun parameters() = WindowManager.LayoutParams(
        WindowManager.LayoutParams.MATCH_PARENT,
        WindowManager.LayoutParams.MATCH_PARENT,
        TYPE_NAVIGATION_BAR_PANEL,
        WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or
            WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE or
            WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN or
            WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS,
        PixelFormat.TRANSLUCENT,
    ).apply {
        title = "VertolisCover"
        layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS
        fitInsetsTypes = 0
        PRIVATE_FLAGS.setInt(this, PRIVATE_FLAGS.getInt(this) or ROUNDED_CORNERS_OVERLAY or TRUSTED_OVERLAY)
    }

    private companion object {
        const val PICTURE = "picture"
        const val RADIUS = "radius"
        const val COLOR = "color"

        const val VEIL_IN_MS = 160L
        const val VEIL_OUT_MS = 260L
        const val VEIL_TIMEOUT_MS = 1000L
        const val SPINNER_DELAY_MS = 350L
        const val SPINNER_FADE_MS = 220L
        const val SPINNER_RADIUS_DP = 16f
        const val SPINNER_STROKE_DP = 3f
        const val SPINNER_ALPHA = 0.9f
        const val TURN_MS = 1400L
        const val MIN_SWEEP = 20f
        const val MAX_SWEEP = 270f
        const val QUARTER_TURN = 90f

        /** Two turns, less what the arc gains in a cycle: the next one then starts where this one ends. */
        const val TURN_PER_CYCLE = 720f - (MAX_SWEEP - MIN_SWEEP)

        /** The standard curve of Material motion. */
        val EASE = PathInterpolator(0.2f, 0f, 0f, 1f)

        // These are not in the public SDK. The system UI draws the rounded corners of real phones so.
        const val TYPE_NAVIGATION_BAR_PANEL = 2024
        const val ROUNDED_CORNERS_OVERLAY = 0x00100000
        const val TRUSTED_OVERLAY = 0x20000000
        val PRIVATE_FLAGS = WindowManager.LayoutParams::class.java.getField("privateFlags")
    }
}
