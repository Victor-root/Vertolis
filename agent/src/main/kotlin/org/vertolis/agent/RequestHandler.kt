package org.vertolis.agent

import android.app.ActivityOptions
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.PowerManager
import android.widget.Toast
import org.json.JSONArray
import org.json.JSONObject

class RequestHandler(
    private val context: Context,
    private val windows: DesktopWindows,
    private val store: AppStore,
    private val counter: FrameCounter,
    private val sharing: NetworkSharing,
) {

    private val pointer = Pointer(context, BackGuard(context, windows::showsPhone), windows::showsPhone, windows::showsGame)
    private val preferences = Preferences(context)
    private val manager = AppManager(context)
    private val adb = Adb(context)
    private val battery = Battery(context)
    private val capture = Capture(context)
    private val cover = ScreenCover(context)
    val clipboard = Clipboard(context)

    init {
        preferences.useFullVolume()
        preferences.stayAwake()
    }

    fun takesTime(request: JSONObject) = request.getString("type") in SLOW_REQUESTS

    fun handle(request: JSONObject): Any =
        when (val type = request.getString("type")) {
            "apps" -> apps()
            "describe" -> describe(request.getString("package"))
            "launch" -> launch(request.getString("package"), request.getInt("display"))
            "configure" -> done { configure(request) }
            "keyboard" -> done {
                Keymap.current = Keymap(request)
                preferences.useKeyboard(request.getString("language"))
            }
            "type" -> done { KeyboardService.instance?.typeLater(request.getString("text")) }
            "resize" -> done {
                windows.resize(
                    request.getInt("display"),
                    request.getInt("width"),
                    request.getInt("height"),
                    request.getInt("density"),
                )
            }
            "show_phone" -> done {
                cover.show(request.optJSONObject("cover"))
                windows.showPhone(
                    request.getInt("display"),
                    request.getInt("width"),
                    request.getInt("height"),
                    request.getInt("density"),
                    request.getBoolean("buttons"),
                )
            }
            "veil" -> done {
                cover.veil(request.getInt("display"), request.getBoolean("on"), request.optBoolean("at_once"))
            }
            "press" -> done { Input.press(request.getInt("display"), request.getString("button")) }
            "screenshot" -> done { capture.screenshot(request.getInt("port")) }
            "start_recording" -> done { capture.startRecording() }
            "stop_recording" -> done { capture.stopRecording(request.getInt("port")) }
            "hide_phone" -> done {
                cover.show(null)
                windows.hidePhone()
            }
            "go_home" -> done { windows.goHome() }
            "ping" -> JSONObject()
            "counters" -> Counters.read()
            "settings" -> done {
                Journal.isDetailed = request.getBoolean("detailed_journal")
                pointer.buttonsArePhoneButtons = request.getBoolean("mouse_as_phone_buttons")
                pointer.dragScrolls = request.getBoolean("drag_scrolls")
                counter.show(request.getBoolean("frame_counter"))
                adb.enable(request.getBoolean("adb"))
                sharing.enable(request.getBoolean("shared_network"))
                clipboard.isEnabled = request.getBoolean("shared_clipboard")
                NotificationRelay.enable(context, request.getBoolean("notifications"))
            }
            "battery" -> done { battery.show(request.getJSONObject("battery")) }
            "clipboard" -> done { clipboard.receive(request.getString("text"), request.getBoolean("secret")) }
            "open_notification" -> done { NotificationRelay.open(request.getString("key")) }
            "dismiss_notification" -> done { NotificationRelay.dismiss(request.getString("key")) }
            "say" -> done {
                context.mainExecutor.execute {
                    Toast.makeText(context, request.getString("text"), Toast.LENGTH_SHORT).show()
                }
            }
            "save_file" -> store.save(request.getInt("port"), request.getLong("size"), request.getString("name"))
            "allow_adb" -> done { adb.allow(request.getString("key")) }
            "relay" -> done {
                val target = request.getInt("target")
                Relay.start(request.getInt("port"), target, sharing.address(target))
            }
            "details" -> manager.describe(request.getString("package"))
            "allow" -> done {
                manager.allow(request.getString("package"), request.getString("permission"), request.getBoolean("granted"))
            }
            "use_high_resolution" -> done {
                manager.useHighResolution(request.getString("package"), request.getBoolean("wanted"))
            }
            "force_stop" -> done { manager.stop(request.getString("package")) }
            "trust" -> done { manager.trust(request.getString("package")) }
            "clear_cache" -> done { manager.clearCache(request.getString("package")) }
            "clear_data" -> done { manager.clearData(request.getString("package")) }
            "close" -> done { windows.close(request.getInt("task")) }
            "pointer" -> done {
                val (display, x, y) = position(request)
                if (request.getBoolean("inside")) {
                    pointer.move(display, x.toFloat(), y.toFloat(), request.getInt("keys"))
                } else {
                    pointer.leave(display, x.toFloat(), y.toFloat())
                }
            }
            "scroll" -> done {
                val (display, x, y) = position(request)
                pointer.scroll(
                    display,
                    x.toFloat(),
                    y.toFloat(),
                    request.getInt("keys"),
                    request.getDouble("horizontal").toFloat(),
                    request.getDouble("vertical").toFloat(),
                )
            }
            "receive" -> store.receive(request.getInt("port"), request.getLong("size"))
            "install" -> done { store.install(request.getString("file")) }
            "discard" -> done { store.discard(request.getString("file")) }
            "uninstall" -> done { store.uninstall(request.getString("package")) }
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

    private fun configure(request: JSONObject) {
        preferences.useOwnInputMethod()
        preferences.useTheme(request.getBoolean("dark"))
        windows.useBackground(request.getBoolean("dark"))
        preferences.useLanguages(request.getJSONArray("languages").let { List(it.length(), it::getString) })
        preferences.useTimeZone(request.getString("time_zone"), request.getString("region"))
    }

    private fun position(request: JSONObject) =
        Triple(request.getInt("display"), request.getInt("x"), request.getInt("y"))

    /** `PowerManager.shutdown` is not in the public SDK. */
    private fun shutdown() = done {
        PowerManager::class.java
            .getMethod("shutdown", Boolean::class.java, String::class.java, Boolean::class.java)
            .invoke(context.getSystemService(PowerManager::class.java), false, "vertolis", false)
    }

    private companion object {
        val SLOW_REQUESTS = setOf(
            "receive", "install", "discard", "uninstall", "resize", "details", "allow", "trust", "clear_cache", "clear_data",
            "use_high_resolution", "hide_phone", "save_file", "screenshot", "stop_recording", "veil",
        )
    }
}
