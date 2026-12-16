package org.vertolis.agent

import android.app.ActivityManager
import android.app.ActivityOptions
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.PowerManager
import org.json.JSONArray
import org.json.JSONObject

class RequestHandler(private val context: Context) {

    fun handle(request: JSONObject): Any =
        when (val type = request.getString("type")) {
            "apps" -> apps()
            "launch" -> launch(request.getString("package"), request.getInt("display"))
            "open_apps" -> openApps()
            "shutdown" -> shutdown()
            else -> throw IllegalArgumentException("unknown request $type")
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

    private fun launch(packageName: String, display: Int): JSONObject {
        val intent = context.packageManager.getLaunchIntentForPackage(packageName)
            ?: throw IllegalArgumentException("$packageName is not installed or cannot be opened")
        intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        context.startActivity(intent, ActivityOptions.makeBasic().setLaunchDisplayId(display).toBundle())
        return JSONObject()
    }

    /** Packages that have a task on screen or in the background, without the home screen. */
    @Suppress("DEPRECATION")
    private fun openApps(): JSONArray {
        val home = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_HOME)
        val homePackages = context.packageManager
            .queryIntentActivities(home, PackageManager.ResolveInfoFlags.of(0))
            .map { it.activityInfo.packageName }
        val tasks = context.getSystemService(ActivityManager::class.java).getRunningTasks(MAX_TASKS)
        return JSONArray(tasks.mapNotNull { it.baseActivity?.packageName }.distinct() - homePackages.toSet())
    }

    /** `PowerManager.shutdown` is not in the public SDK. */
    private fun shutdown(): JSONObject {
        PowerManager::class.java
            .getMethod("shutdown", Boolean::class.java, String::class.java, Boolean::class.java)
            .invoke(context.getSystemService(PowerManager::class.java), false, "vertolis", false)
        return JSONObject()
    }

    private companion object {
        const val MAX_TASKS = 100
    }
}
