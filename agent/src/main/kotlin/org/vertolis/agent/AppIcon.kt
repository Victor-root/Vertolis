package org.vertolis.agent

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.drawable.Drawable
import android.util.Base64
import java.io.ByteArrayOutputStream
import org.json.JSONArray

object AppIcon {

    /** What Windows shows in title bars, the taskbar and the Start menu at its usual scales. */
    private val SIZES = listOf(16, 20, 24, 32, 40, 48, 64, 256)

    /** One PNG picture in base64 for each size. */
    fun encode(icon: Drawable) = JSONArray(SIZES.map { Base64.encodeToString(png(icon, it), Base64.NO_WRAP) })

    /** Drawn again for each size, which is sharper than scaling one picture. */
    private fun png(icon: Drawable, size: Int): ByteArray {
        val bitmap = Bitmap.createBitmap(size, size, Bitmap.Config.ARGB_8888)
        icon.setBounds(0, 0, size, size)
        icon.draw(Canvas(bitmap))
        return ByteArrayOutputStream().also { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()
    }
}
