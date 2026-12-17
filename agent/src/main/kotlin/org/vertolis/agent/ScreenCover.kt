package org.vertolis.agent

import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.ImageDecoder
import android.graphics.Paint
import android.graphics.Path
import android.graphics.PixelFormat
import android.graphics.Rect
import android.graphics.RectF
import android.view.View
import android.view.WindowManager
import java.util.concurrent.Executor
import org.json.JSONObject

/**
 * What lies over the whole phone in the main window of Vertolis: the rounded corners and the camera of
 * the device around it, as Android Studio lays the mask of a device over its screen. In the picture of
 * Android itself, they follow it exactly. Screenshots leave them out, as those of a real phone.
 *
 * The desktop asks for a picture of the assets, or for corners of a color and a radius in pixels.
 */
class ScreenCover(private val context: Context) {

    private val windows = context.getSystemService(WindowManager::class.java)
    private var view: CoverView? = null

    /** The methods of this class may be called from any thread. */
    private val executor = Executor { context.mainExecutor.execute(it) }

    fun show(cover: JSONObject?) = executor.execute {
        val current = view
        if (current?.cover?.toString() == cover?.toString()) return@execute
        current?.let(windows::removeView)
        view = cover?.let { CoverView(it).also { added -> windows.addView(added, parameters()) } }
    }

    private inner class CoverView(val cover: JSONObject) : View(context) {
        private val paint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
        private val corners = Path()
        private var picture: Bitmap? = null

        override fun onSizeChanged(width: Int, height: Int, oldWidth: Int, oldHeight: Int) {
            picture?.recycle()
            picture = null
            corners.reset()
            if (width == 0 || height == 0) return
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
            val shown = picture
            if (shown != null) canvas.drawBitmap(shown, null, Rect(0, 0, width, height), paint) else canvas.drawPath(corners, paint)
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

        // These are not in the public SDK. The system UI draws the rounded corners of real phones so.
        const val TYPE_NAVIGATION_BAR_PANEL = 2024
        const val ROUNDED_CORNERS_OVERLAY = 0x00100000
        const val TRUSTED_OVERLAY = 0x20000000
        val PRIVATE_FLAGS = WindowManager.LayoutParams::class.java.getField("privateFlags")
    }
}
