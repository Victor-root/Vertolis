package org.vertolis.agent

import android.app.ActivityOptions
import android.app.UiModeManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.PowerManager
import org.json.JSONArray
import org.json.JSONObject

class RequestHandler(private val context: Context, private val windows: DesktopWindows) {

    private val pointer = Pointer(context)

    fun handle(request: JSONObject): Any =
        when (val type = request.getString("type")) {
            "apps" -> apps()
            "describe" -> describe(request.getString("package"))
            "launch" -> launch(request.getString("package"), request.getInt("display"))
            "theme" -> useTheme(request.getBoolean("dark"))
            "resize" -> done {
                windows.resize(
                    request.getInt("display"),
                    request.getInt("width"),
                    request.getInt("height"),
                    request.getInt("density"),
                )
            }
            "close" -> done { windows.close(request.getInt("task")) }
            "scroll" -> done {
                pointer.scroll(
                    request.getInt("display"),
                    request.getInt("x").toFloat(),
                    request.getInt("y").toFloat(),
                    request.getDouble("horizontal").toFloat(),
                    request.getDouble("vertical").toFloat(),
                )
            }
            "shutdown" -> shutdown()
            else -> throw IllegalArgumentException("unknown request $type")
        }

    private fun done(action: () -> Unit): JSONObject {
        action()
        return JSONObject()
    }

    private fun apps(): JSONArray {
        val packages = context.packageManager
        val launcher = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER)
        val apps = packages.queryIntentActivities(launcher, PackageManager.ResolveInfoFlags.of(0))
            .map { it.activityInfo.applicationInfo }
            .distinctBy { it.packageName }
            .map { JSONObject().put("package", it.packageName).put("label", packages.getApplicationLabel(it)) }
        return JSONArray(apps)
    }

    private fun describe(packageName: String): JSONObject {
        launchIntent(packageName)
        return windows.describe(packageName)
    }

    private fun launch(packageName: String, display: Int) = done {
        context.startActivity(
            launchIntent(packageName).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
            // The window has just opened on the desktop, the app must not slide into it.
            ActivityOptions.makeCustomAnimation(context, 0, 0).setLaunchDisplayId(display).toBundle(),
        )
    }

    private fun launchIntent(packageName: String): Intent =
        context.packageManager.getLaunchIntentForPackage(packageName)
            ?: throw IllegalArgumentException("$packageName is not installed or cannot be opened")

    private fun useTheme(dark: Boolean) = done {
        context.getSystemService(UiModeManager::class.java).nightMode =
            if (dark) UiModeManager.MODE_NIGHT_YES else UiModeManager.MODE_NIGHT_NO
    }

    /** `PowerManager.shutdown` is not in the public SDK. */
    private fun shutdown() = done {
        PowerManager::class.java
            .getMethod("shutdown", Boolean::class.java, String::class.java, Boolean::class.java)
            .invoke(context.getSystemService(PowerManager::class.java), false, "vertolis", false)
    }
}
