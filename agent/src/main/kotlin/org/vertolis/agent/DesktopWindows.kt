package org.vertolis.agent

import android.app.ActivityManager
import android.app.ActivityManager.RunningTaskInfo
import android.app.ActivityTaskManager
import android.app.StatusBarManager
import android.app.TaskInfo
import android.app.TaskStackListener
import android.content.Context
import android.content.pm.ActivityInfo
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Rect
import android.graphics.drawable.Drawable
import android.hardware.display.DisplayManager
import android.os.Handler
import android.os.HandlerThread
import android.util.Base64
import android.util.DisplayMetrics
import android.view.SurfaceControl
import android.view.WindowManagerGlobal
import android.window.DisplayAreaInfo
import android.window.DisplayAreaOrganizer
import android.window.WindowContainerToken
import android.window.WindowContainerTransaction
import java.io.ByteArrayOutputStream
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.math.min
import org.json.JSONArray
import org.json.JSONObject

/**
 * Ties each Android display to a window on the desktop.
 *
 * A display is as large as the monitor. Android draws in its top left corner, in an area that has
 * the size of the desktop window, so apps, keyboard and dialogs all follow the window.
 */
class DesktopWindows(private val context: Context) {

    private class Size(val width: Int, val height: Int, val density: Int)

    private val displays = context.getSystemService(DisplayManager::class.java)
    private val handler = Handler(HandlerThread("desktop-windows").apply { start() }.looper)
    private val areas = mutableMapOf<Int, WindowContainerToken>()
    private val sizes = mutableMapOf<Int, Size>()
    private val shownTasks = mutableMapOf<Int, Int>()
    private var listener: ((JSONObject) -> Unit)? = null

    private var organizer = Organizer()

    private inner class Organizer : DisplayAreaOrganizer(handler::post) {
        override fun onDisplayAreaAppeared(area: DisplayAreaInfo, leash: SurfaceControl) {
            if (organizer === this) add(area)
        }

        /** The system UI wants the same areas for a zoom effect, and the last one to ask gets them. */
        override fun onDisplayAreaVanished(area: DisplayAreaInfo) {
            if (organizer !== this) return
            areas.remove(area.displayId)
            if (displays.getDisplay(area.displayId) != null) takeAreas()
        }
    }

    private val taskListener = object : TaskStackListener() {
        override fun onTaskStackChanged() = scheduleReport()
        override fun onTaskMovedToFront(task: RunningTaskInfo) = scheduleReport()
        override fun onTaskRemoved(taskId: Int) = scheduleReport()
    }

    fun start() {
        emptyStatusBar()
        handler.post {
            takeAreas()
            ActivityTaskManager.getService().registerTaskStackListener(taskListener)
        }
    }

    /** The status bar cannot be removed. It is one pixel high, and nothing must show in that pixel. */
    private fun emptyStatusBar() {
        StatusBarManager::class.java.getMethod("disable", Int::class.java).invoke(
            context.getSystemService(StatusBarManager::class.java),
            DISABLE_EXPAND or DISABLE_NOTIFICATION_ICONS or DISABLE_SYSTEM_INFO or DISABLE_CLOCK,
        )
    }

    /** Sends the current state of every display, then each change. */
    fun listen(listener: (JSONObject) -> Unit) {
        handler.post {
            this.listener = listener
            shownTasks.clear()
            report()
        }
    }

    /** Returns once the next app opens at this size. The density is the one of Android, 160 at 100 %. */
    fun resize(display: Int, width: Int, height: Int, density: Int) {
        val size = Size(width, height, density)
        val done = CountDownLatch(1)
        handler.post {
            if (sizes.put(display, size)?.density != density) {
                WindowManagerGlobal.getWindowManagerService()
                    .setForcedDisplayDensityForUser(display, density, MAIN_USER)
            }
            applySize(display)
            done.countDown()
        }
        check(done.await(RESIZE_TIMEOUT_S, TimeUnit.SECONDS)) { "Android is too busy to resize" }
    }

    fun close(task: Int) {
        ActivityTaskManager.getService().removeTask(task)
    }

    /** A new organizer each time, so that what the previous one still has to say is ignored. */
    private fun takeAreas() {
        organizer = Organizer()
        organizer.registerOrganizer(WHOLE_DISPLAY_AREA).forEach { add(it.displayAreaInfo) }
    }

    private fun add(area: DisplayAreaInfo) {
        areas[area.displayId] = area.token
        applySize(area.displayId)
    }

    private fun applySize(display: Int) {
        val area = areas[display] ?: return
        val size = sizes[display] ?: return
        // Android would keep the smallest width of the monitor, and phones would get tablet layouts.
        val smallestWidth = min(size.width, size.height) * DisplayMetrics.DENSITY_DEFAULT / size.density
        organizer.applyTransaction(
            WindowContainerTransaction()
                .setBounds(area, Rect(0, 0, size.width, size.height))
                .setSmallestScreenWidthDp(area, smallestWidth),
        )
    }

    private fun scheduleReport() {
        handler.removeCallbacks(reportTasks)
        handler.post(reportTasks)
    }

    private val reportTasks = Runnable(::report)

    private fun report() {
        val listener = listener ?: return
        @Suppress("DEPRECATION")
        val visible = context.getSystemService(ActivityManager::class.java).getRunningTasks(MAX_TASKS)
            .filter { VISIBLE.getBoolean(it) && ACTIVITY_TYPE.getInt(it) != ACTIVITY_TYPE_HOME }
            .groupBy(DISPLAY::getInt)
        for (display in shownTasks.keys - visible.keys) {
            shownTasks.remove(display)
            listener(window(display))
        }
        for ((display, tasks) in visible) {
            val task = tasks.first()
            if (shownTasks[display] == task.taskId) continue
            val app = try {
                describe(task.baseActivity?.packageName ?: continue)
            } catch (_: PackageManager.NameNotFoundException) {
                continue
            }
            shownTasks[display] = task.taskId
            listener(window(display).put("app", app).put("task", task.taskId))
        }
    }

    private fun window(display: Int) = JSONObject().put("type", "window").put("display", display)

    fun describe(packageName: String): JSONObject {
        val packages = context.packageManager
        val app = packages.getApplicationInfo(packageName, PackageManager.ApplicationInfoFlags.of(0))
        val icon = packages.getApplicationIcon(app)
        return JSONObject()
            .put("package", packageName)
            .put("label", packages.getApplicationLabel(app))
            .put("portrait", isPortraitOnly(packageName))
            .put("icons", JSONArray(ICON_SIZES.map { Base64.encodeToString(png(icon, it), Base64.NO_WRAP) }))
    }

    private fun isPortraitOnly(packageName: String): Boolean {
        val packages = context.packageManager
        val main = packages.getLaunchIntentForPackage(packageName)?.component ?: return false
        return packages.getActivityInfo(main, PackageManager.ComponentInfoFlags.of(0)).screenOrientation in PORTRAIT
    }

    /** Drawn again for each size, which is sharper than scaling one picture. */
    private fun png(icon: Drawable, size: Int): ByteArray {
        val bitmap = Bitmap.createBitmap(size, size, Bitmap.Config.ARGB_8888)
        icon.setBounds(0, 0, size, size)
        icon.draw(Canvas(bitmap))
        return ByteArrayOutputStream().also { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()
    }

    private companion object {
        /** `FEATURE_WINDOWED_MAGNIFICATION`: the part of a display that holds everything but its decorations. */
        const val WHOLE_DISPLAY_AREA = 4
        const val ACTIVITY_TYPE_HOME = 2
        const val MAIN_USER = 0
        const val RESIZE_TIMEOUT_S = 10L
        const val MAX_TASKS = 100

        /** What Windows shows in title bars, the taskbar and the Start menu at its usual scales. */
        val ICON_SIZES = listOf(16, 20, 24, 32, 40, 48, 64, 256)
        val PORTRAIT = setOf(
            ActivityInfo.SCREEN_ORIENTATION_PORTRAIT,
            ActivityInfo.SCREEN_ORIENTATION_REVERSE_PORTRAIT,
            ActivityInfo.SCREEN_ORIENTATION_SENSOR_PORTRAIT,
            ActivityInfo.SCREEN_ORIENTATION_USER_PORTRAIT,
        )

        // `StatusBarManager.disable` and its flags are not in the public SDK.
        const val DISABLE_EXPAND = 0x00010000
        const val DISABLE_NOTIFICATION_ICONS = 0x00020000
        const val DISABLE_SYSTEM_INFO = 0x00100000
        const val DISABLE_CLOCK = 0x00800000

        // These fields are not in the public SDK.
        val DISPLAY = TaskInfo::class.java.getField("displayId")
        val VISIBLE = TaskInfo::class.java.getField("isVisibleRequested")
        val ACTIVITY_TYPE = TaskInfo::class.java.getField("topActivityType")
    }
}
