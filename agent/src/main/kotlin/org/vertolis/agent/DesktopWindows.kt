package org.vertolis.agent

import android.app.ActivityManager
import android.app.ActivityManager.RunningTaskInfo
import android.app.ActivityTaskManager
import android.app.StatusBarManager
import android.app.TaskInfo
import android.app.TaskStackListener
import android.content.Context
import android.content.Intent
import android.content.om.OverlayManager
import android.content.pm.ActivityInfo
import android.content.pm.ApplicationInfo
import android.content.pm.PackageManager
import android.graphics.Color
import android.graphics.Rect
import android.hardware.display.DisplayManager
import android.os.Bundle
import android.os.Handler
import android.os.HandlerThread
import android.os.Process
import android.os.SystemClock
import android.os.UserHandle
import android.util.DisplayMetrics
import android.view.Display
import android.view.SurfaceControl
import android.view.WindowManagerGlobal
import android.window.DisplayAreaInfo
import android.window.DisplayAreaOrganizer
import android.window.WindowContainerToken
import android.window.WindowContainerTransaction
import java.util.concurrent.CompletableFuture
import java.util.concurrent.ExecutionException
import java.util.concurrent.TimeUnit
import kotlin.math.min
import org.json.JSONObject

/**
 * Ties each Android display to a window on the desktop.
 *
 * A display is as large as the monitor. While it shows a single app, Android draws in its top left
 * corner, in an area that has the size of the desktop window, so apps, keyboard and dialogs all follow
 * the window. While it shows the whole phone, the display itself takes the size of the window, as the
 * home screen and the system bars only look at the display.
 */
class DesktopWindows(private val context: Context) {

    private class Size(val width: Int, val height: Int, val density: Int)

    private data class PhoneLook(val display: Int, val width: Int, val height: Int, val density: Int, val buttons: Boolean)

    private val displays = context.getSystemService(DisplayManager::class.java)
    private val overlays = context.getSystemService(OverlayManager::class.java)
    private val handler = Handler(HandlerThread("desktop-windows").apply { start() }.looper)
    private val areas = mutableMapOf<Int, WindowContainerToken>()
    private val sizes = mutableMapOf<Int, Size>()
    private val shownTasks = mutableMapOf<Int, Int>()
    private val backgrounds = mutableMapOf<Int, SurfaceControl>()
    private var listener: ((JSONObject) -> Unit)? = null
    private var backgroundColor = LIGHT_BACKGROUND

    private var organizer = Organizer()

    /** The display that shows the whole phone, if any. */
    @Volatile
    private var phone: Int? = null

    /** Whether the whole phone shows the navigation buttons of Android. */
    private var hasButtons = false

    /** How the whole phone shows, once Android has laid it out. */
    private var phoneLook: PhoneLook? = null

    /** The app that the user sees, if any. */
    @Volatile
    var packageInFront: String? = null
        private set

    /** The displays that show a game in front, which expects fingers rather than a mouse. */
    @Volatile
    private var gameDisplays = emptySet<Int>()

    /** Called with the task that the user sees, the home screen included. */
    var taskListener: ((Int?) -> Unit)? = null

    private inner class Organizer : DisplayAreaOrganizer(handler::post) {
        override fun onDisplayAreaAppeared(area: DisplayAreaInfo, leash: SurfaceControl) {
            if (organizer === this) add(area, leash)
        }

        /** The system UI wants the same areas for a zoom effect, and the last one to ask gets them. */
        override fun onDisplayAreaVanished(area: DisplayAreaInfo) {
            if (organizer !== this) return
            Journal.say(Journal.Tag.WINDOW, "the area of display ${area.displayId} was taken")
            areas.remove(area.displayId)
            if (displays.getDisplay(area.displayId) != null) takeAreas()
        }
    }

    private val stackListener = object : TaskStackListener() {
        override fun onTaskStackChanged() = scheduleReport()
        override fun onTaskMovedToFront(task: RunningTaskInfo) = scheduleReport()
        override fun onTaskRemoved(taskId: Int) = scheduleReport()
    }

    fun start() {
        handler.post {
            useSystemBars(false)
            // Android remembers the size of the phone that it showed before it stopped.
            WindowManagerGlobal.getWindowManagerService().clearForcedDisplaySize(Display.DEFAULT_DISPLAY)
            takeAreas()
            ActivityTaskManager.getService().registerTaskStackListener(stackListener)
        }
    }

    /**
     * A single app has no system bars. They cannot be removed: the overlay leaves one pixel of the status
     * bar, and nothing must show in that pixel. The whole phone has its navigation buttons only if the
     * desktop has none under it. Without them, Android takes the navigation by gestures, whose handle
     * the overlay hides: tablets then have no bar of apps, which would be cut by the overlay.
     */
    private fun useSystemBars(wanted: Boolean, buttons: Boolean = false) {
        useOverlay(BARE_OVERLAY, !wanted)
        useOverlay(BUTTONLESS_OVERLAY, !buttons)
        OverlayManager::class.java
            .getMethod("setEnabledExclusiveInCategory", String::class.java, UserHandle::class.java)
            .invoke(overlays, if (buttons) THREE_BUTTONS else GESTURES, Process.myUserHandle())
        hasButtons = buttons
        StatusBarManager::class.java.getMethod("disable", Int::class.java)
            .invoke(context.getSystemService(StatusBarManager::class.java), if (wanted) 0 else EVERYTHING)
    }

    private fun useOverlay(name: String, wanted: Boolean) {
        OverlayManager::class.java
            .getMethod("setEnabled", String::class.java, Boolean::class.java, UserHandle::class.java)
            .invoke(overlays, name, wanted, Process.myUserHandle())
    }

    /** Sends the current state of every display, then each change. */
    fun listen(listener: (JSONObject) -> Unit) {
        handler.post {
            this.listener = listener
            shownTasks.clear()
            report()
        }
    }

    /**
     * Returns once the app has drawn itself at this size, so that the desktop never asks for more than it
     * can do. The density is the one of Android, 160 at 100 %.
     */
    fun resize(display: Int, width: Int, height: Int, density: Int) = await { done ->
        val size = Size(width, height, density)
        val known = sizes.put(display, size)
        if (phone == display) {
            done()
            return@await
        }
        if (known?.density != density) useDensity(display, density)
        applySize(display, done)
    }

    /** Shows the whole phone in the top left corner of a display, with its navigation buttons or not. */
    fun showPhone(display: Int, width: Int, height: Int, density: Int, buttons: Boolean) = await { done ->
        val look = PhoneLook(display, width, height, density, buttons)
        // Nothing would draw anew.
        if (look == phoneLook) return@await done()
        val screen = requireNotNull(displays.getDisplay(display)) { "display $display is gone" }.mode
        phoneLook = look
        if (phone != display || hasButtons != buttons) useSystemBars(true, buttons)
        if (phone != display) {
            phone = display
            areas[display]?.let { area ->
                organizer.applyTransaction(
                    WindowContainerTransaction().setBounds(area, Rect()).setSmallestScreenWidthDp(area, 0),
                )
            }
        }
        // The size first: the home screen chooses its grid again when the density changes, and would keep the
        // grid of the previous size if the density came first.
        WindowManagerGlobal.getWindowManagerService().setForcedDisplaySize(display, width, height)
        useDensity(display, density)
        // Android would put the picture in the middle.
        placeDisplay(display, false, (width - screen.physicalWidth) / 2, (height - screen.physicalHeight) / 2)
        // The desktop shows the phone again once the apps that start again for it, such as the home screen,
        // and the system bars have drawn themselves anew and stopped rearranging themselves. Not with a sync
        // of the area: the bar of the home screen may never get a buffer for it, and Android then keeps the
        // old picture until it gives up, five seconds later.
        val area = areas[display] ?: return@await done()
        val painters = visibleTasks().mapNotNull { it.topActivity?.packageName } + SYSTEM_UI
        val before = images(painters)
        organizer.applyTransaction(WindowContainerTransaction().setBounds(area, Rect()))
        Thread {
            waitForStillPicture(painters, before)
            done()
        }.start()
    }

    /** Until the apps have drawn something new since [before], then nothing for a moment. */
    private fun waitForStillPicture(apps: List<String>, before: Int) {
        val limit = SystemClock.uptimeMillis() + STILL_TIMEOUT_MS
        var previous = before
        while (SystemClock.uptimeMillis() < limit) {
            Thread.sleep(STILL_POLL_MS)
            val images = images(apps)
            if (images == previous && images != before) return
            previous = images
        }
    }

    /** How many images the apps have drawn, as Android counts them. */
    private fun images(apps: List<String>) =
        apps.distinct().sumOf { DrawingTimes.read(SystemReport.lines("gfxinfo", it))?.images ?: 0 }

    fun showsPhone(display: Int) = phone == display

    fun showsGame(display: Int) = display in gameDisplays

    /** Back to a single app on each display. The home screen comes first, so that no app opens a window. */
    fun hidePhone() {
        goHome()
        val limit = SystemClock.uptimeMillis() + HOME_TIMEOUT_MS
        while (visibleApps().isNotEmpty() && SystemClock.uptimeMillis() < limit) Thread.sleep(HOME_POLL_MS)
        await { done ->
            phone?.let { display ->
                phone = null
                phoneLook = null
                useSystemBars(false)
                placeDisplay(display, true, 0, 0)
                WindowManagerGlobal.getWindowManagerService().clearForcedDisplaySize(display)
                sizes[display]?.let { useDensity(display, it.density) }
                applySize(display)
                shownTasks.clear()
                scheduleReport()
            }
            done()
        }
    }

    fun goHome() = context.startActivity(
        Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_HOME).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
    )

    private fun placeDisplay(display: Int, scaled: Boolean, x: Int, y: Int) {
        val place = Bundle().apply {
            putInt("display", display)
            putBoolean("scaled", scaled)
            putInt("x", x)
            putInt("y", y)
        }
        context.contentResolver.call(SYSTEM_PROVIDER, "place_display", null, place)
    }

    /** What shows for a moment beside an app that has not followed its window yet. */
    fun useBackground(dark: Boolean) {
        handler.post {
            backgroundColor = if (dark) DARK_BACKGROUND else LIGHT_BACKGROUND
            val transaction = SurfaceControl.Transaction()
            backgrounds.values.forEach { paint(transaction, it) }
            transaction.apply()
        }
    }

    fun close(task: Int) {
        ActivityTaskManager.getService().removeTask(task)
    }

    /** Runs the action on the thread that owns everything here, and waits until it says that it is done. */
    private fun await(action: (done: () -> Unit) -> Unit) {
        val result = CompletableFuture<Unit>()
        handler.post {
            try {
                action { result.complete(Unit) }
            } catch (e: Exception) {
                result.completeExceptionally(e)
            }
        }
        try {
            result.get(TIMEOUT_S, TimeUnit.SECONDS)
        } catch (e: ExecutionException) {
            throw e.cause ?: e
        }
    }

    private fun useDensity(display: Int, density: Int) =
        WindowManagerGlobal.getWindowManagerService().setForcedDisplayDensityForUser(display, density, MAIN_USER)

    /** A new organizer each time, so that what the previous one still has to say is ignored. */
    private fun takeAreas() {
        organizer = Organizer()
        organizer.registerOrganizer(WHOLE_DISPLAY_AREA).forEach { add(it.displayAreaInfo, it.leash) }
    }

    private fun add(area: DisplayAreaInfo, leash: SurfaceControl) {
        areas[area.displayId] = area.token
        addBackground(area.displayId, leash)
        if (phone != area.displayId) applySize(area.displayId)
    }

    private fun addBackground(display: Int, leash: SurfaceControl) {
        val builder = SurfaceControl.Builder().setName("VertolisBackground").setParent(leash)
        val layer = (SET_COLOR_LAYER.invoke(builder) as SurfaceControl.Builder).build()
        val transaction = SurfaceControl.Transaction()
        backgrounds.put(display, layer)?.let { transaction.reparent(it, null) }
        paint(transaction, layer)
        transaction.setLayer(layer, BEHIND_EVERYTHING).setVisibility(layer, true).apply()
    }

    private fun paint(transaction: SurfaceControl.Transaction, layer: SurfaceControl) {
        val color = Color.valueOf(backgroundColor)
        SET_COLOR.invoke(transaction, layer, floatArrayOf(color.red(), color.green(), color.blue()))
    }

    /** Returns once the apps of the area have drawn themselves at the new size. */
    private fun applySize(display: Int, done: () -> Unit = {}) {
        val area = areas[display]
        val size = sizes[display]
        if (area == null || size == null) return done()
        // Android would keep the smallest width of the monitor, and phones would get tablet layouts.
        val smallestWidth = min(size.width, size.height) * DisplayMetrics.DENSITY_DEFAULT / size.density
        Journal.detail(Journal.Tag.WINDOW) {
            "display $display becomes ${size.width}x${size.height}, density ${size.density}, smallest width $smallestWidth"
        }
        val change = WindowContainerTransaction()
            .setBounds(area, Rect(0, 0, size.width, size.height))
            .setSmallestScreenWidthDp(area, smallestWidth)
        // The home screen behind would take its time to draw what nobody sees.
        val apps = visibleApps().mapNotNull { it.topActivity?.packageName }
        if (apps.isEmpty()) {
            organizer.applyTransaction(change)
            return done()
        }
        // Not with a sync of the area: the bar of the home screen may never get a buffer for it, and
        // Android then keeps the old picture until it gives up, five seconds later. A transition lets the
        // shell, which organizes the tasks, resize them with the area.
        val painters = apps + SYSTEM_UI
        val before = images(painters)
        organizer.startNewTransition(TRANSIT_CHANGE, change)
        Thread {
            waitForStillPicture(painters, before)
            done()
        }.start()
    }

    private fun scheduleReport() {
        handler.removeCallbacks(reportTasks)
        handler.post(reportTasks)
    }

    private val reportTasks = Runnable(::report)

    private fun report() {
        val listener = listener ?: return
        taskListener?.invoke(visibleTasks().firstOrNull()?.taskId)
        val visible = visibleApps().groupBy(DISPLAY::getInt)
        packageInFront = visible.values.firstOrNull()?.first()?.baseActivity?.packageName
        gameDisplays = visible.filterValues { tasks -> isGame(tasks.first().baseActivity?.packageName) }.keys
        Journal.detail(Journal.Tag.WINDOW) {
            visible.values.flatten().joinToString(prefix = "visible: ") { "${it.taskId} ${it.topActivity?.flattenToShortString()}" }
        }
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

    private fun visibleTasks() = @Suppress("DEPRECATION")
    context.getSystemService(ActivityManager::class.java).getRunningTasks(MAX_TASKS).filter(VISIBLE::getBoolean)

    private fun visibleApps() = visibleTasks().filter { ACTIVITY_TYPE.getInt(it) != ACTIVITY_TYPE_HOME }

    private fun window(display: Int) = JSONObject().put("type", "window").put("display", display)

    fun describe(packageName: String): JSONObject {
        val packages = context.packageManager
        val app = packages.getApplicationInfo(packageName, PackageManager.ApplicationInfoFlags.of(0))
        return JSONObject()
            .put("package", packageName)
            .put("label", packages.getApplicationLabel(app))
            .put("portrait", isPortraitOnly(packageName))
            .put("icons", AppIcon.encode(packages.getApplicationIcon(app)))
    }

    private fun isGame(packageName: String?) = try {
        packageName != null && context.packageManager
            .getApplicationInfo(packageName, PackageManager.ApplicationInfoFlags.of(0)).category == ApplicationInfo.CATEGORY_GAME
    } catch (_: PackageManager.NameNotFoundException) {
        false
    }

    private fun isPortraitOnly(packageName: String): Boolean {
        val packages = context.packageManager
        val main = packages.getLaunchIntentForPackage(packageName)?.component ?: return false
        return packages.getActivityInfo(main, PackageManager.ComponentInfoFlags.of(0)).screenOrientation in PORTRAIT
    }

    private companion object {
        /** `FEATURE_WINDOWED_MAGNIFICATION`: the part of a display that holds everything but its decorations. */
        const val WHOLE_DISPLAY_AREA = 4
        const val ACTIVITY_TYPE_HOME = 2
        const val MAIN_USER = 0
        const val TIMEOUT_S = 10L

        /** The backgrounds of Windows. */
        val LIGHT_BACKGROUND = Color.rgb(0xF3, 0xF3, 0xF3)
        val DARK_BACKGROUND = Color.rgb(0x20, 0x20, 0x20)
        const val BEHIND_EVERYTHING = -1
        const val BARE_OVERLAY = "org.vertolis.overlay.bare"
        const val BUTTONLESS_OVERLAY = "org.vertolis.overlay.buttonless"
        const val THREE_BUTTONS = "com.android.internal.systemui.navbar.threebutton"
        const val GESTURES = "com.android.internal.systemui.navbar.gestural"
        const val HOME_TIMEOUT_MS = 2000L
        const val HOME_POLL_MS = 30L
        /** Without a new image for this long, the picture is still. */
        const val STILL_POLL_MS = 80L
        const val STILL_TIMEOUT_MS = 1500L
        const val SYSTEM_UI = "com.android.systemui"
        /** WindowManager.TRANSIT_CHANGE, which the SDK hides. */
        const val TRANSIT_CHANGE = 6
        const val MAX_TASKS = 100

        val PORTRAIT = setOf(
            ActivityInfo.SCREEN_ORIENTATION_PORTRAIT,
            ActivityInfo.SCREEN_ORIENTATION_REVERSE_PORTRAIT,
            ActivityInfo.SCREEN_ORIENTATION_SENSOR_PORTRAIT,
            ActivityInfo.SCREEN_ORIENTATION_USER_PORTRAIT,
        )

        /** The flags of `StatusBarManager.disable` for the shade, icons, alerts, clock and navigation buttons. */
        const val EVERYTHING =
            0x00010000 or 0x00020000 or 0x00100000 or 0x00800000 or 0x00040000 or 0x00200000 or 0x00400000 or 0x01000000

        // These fields are not in the public SDK.
        val DISPLAY = TaskInfo::class.java.getField("displayId")
        val VISIBLE = TaskInfo::class.java.getField("isVisibleRequested")
        val ACTIVITY_TYPE = TaskInfo::class.java.getField("topActivityType")

        // Neither are these methods.
        val SET_COLOR_LAYER = SurfaceControl.Builder::class.java.getMethod("setColorLayer")
        val SET_COLOR = SurfaceControl.Transaction::class.java
            .getMethod("setColor", SurfaceControl::class.java, FloatArray::class.java)
    }
}
