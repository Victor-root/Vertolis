package org.vertolis.server

import android.content.ContentProvider
import android.content.ContentValues
import android.database.Cursor
import android.hardware.display.DisplayManagerInternal
import android.net.Uri
import android.os.Bundle
import com.android.server.LocalServices

/** Does for the agent what Android keeps for its own process. */
class SystemProvider : ContentProvider() {

    override fun onCreate() = true

    override fun call(method: String, argument: String?, extras: Bundle?): Bundle {
        requireNotNull(extras)
        when (method) {
            "place_display" -> placeDisplay(
                extras.getInt("display"),
                extras.getBoolean("scaled"),
                extras.getInt("x"),
                extras.getInt("y"),
            )
            else -> throw IllegalArgumentException("unknown method $method")
        }
        return Bundle.EMPTY
    }

    /** Where the picture of a display smaller than its screen goes, and whether it is enlarged to fill it. */
    private fun placeDisplay(display: Int, scaled: Boolean, x: Int, y: Int) {
        val displays = LocalServices.getService(DisplayManagerInternal::class.java)
        displays.setDisplayScalingDisabled(display, !scaled)
        displays.setDisplayOffsets(display, x, y)
    }

    override fun query(uri: Uri, columns: Array<String>?, where: String?, values: Array<String>?, order: String?): Cursor? =
        null

    override fun getType(uri: Uri): String? = null

    override fun insert(uri: Uri, values: ContentValues?): Uri? = null

    override fun delete(uri: Uri, where: String?, values: Array<String>?) = 0

    override fun update(uri: Uri, values: ContentValues?, where: String?, arguments: Array<String>?) = 0
}
