package org.vertolis.server

import android.content.ContentProvider
import android.content.ContentValues
import android.content.IntentSender
import android.database.Cursor
import android.hardware.display.DisplayManagerInternal
import android.net.Uri
import android.os.BatteryManager
import android.os.Binder
import android.os.IBinder
import android.os.ParcelFileDescriptor
import android.os.ResultReceiver
import android.os.ServiceManager
import android.os.Bundle
import android.os.SystemClock
import android.system.Os
import com.android.internal.os.ProcessCpuTracker
import com.android.server.LocalServices
import java.io.File
import java.io.FileDescriptor
import java.lang.reflect.Method

/** Does for the agent what Android keeps for its own process. */
class SystemProvider : ContentProvider() {

    /** Counts from one question to the next. */
    private val processor by lazy { ProcessCpuTracker(false).apply { init() } }

    override fun onCreate() = true

    override fun call(method: String, argument: String?, extras: Bundle?): Bundle {
        requireNotNull(extras)
        when (method) {
            "processor" -> return describeProcessor()
            "place_display" -> placeDisplay(
                extras.getInt("display"),
                extras.getBoolean("scaled"),
                extras.getInt("x"),
                extras.getInt("y"),
            )
            "uninstall" -> uninstall(
                requireNotNull(extras.getString("package")),
                requireNotNull(extras.getParcelable("result", IntentSender::class.java)),
            )
            "allow_adb_key" -> allowAdbKey(requireNotNull(extras.getString("key")))
            "battery" -> simulateBattery(extras.getInt("level", REAL_BATTERY), extras.getBoolean("plugged"))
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

    /** Any other caller needs the approval of the user inside Android for an app that it did not install. */
    private fun uninstall(packageName: String, result: IntentSender) {
        val caller = Binder.clearCallingIdentity()
        try {
            requireNotNull(context).packageManager.packageInstaller.uninstall(packageName, result)
        } finally {
            Binder.restoreCallingIdentity(caller)
        }
    }

    /** Replaces the keys that adb accepts. It then asks for a signature, and not only for the public key. */
    private fun allowAdbKey(key: String) {
        require('\n' !in key) { "there can be only one key" }
        ADB_KEYS.writeText(key + "\n")
        Os.chmod(ADB_KEYS.path, ADB_KEYS_MODE)
    }

    /** Replaces what the battery says, for developers who check how their app reacts. */
    private fun simulateBattery(level: Int, plugged: Boolean) {
        val commands = if (level == REAL_BATTERY) {
            listOf(listOf("reset"))
        } else {
            val status = when {
                !plugged -> BatteryManager.BATTERY_STATUS_DISCHARGING
                level == FULL -> BatteryManager.BATTERY_STATUS_FULL
                else -> BatteryManager.BATTERY_STATUS_CHARGING
            }
            listOf(
                listOf("set", "present", "1"),
                listOf("set", "ac", if (plugged) "1" else "0"),
                listOf("set", "usb", "0"),
                listOf("set", "wireless", "0"),
                listOf("set", "status", status.toString()),
                listOf("set", "level", level.toString()),
            )
        }
        val battery = requireNotNull(ServiceManager.getService("battery"))
        val caller = Binder.clearCallingIdentity()
        try {
            ParcelFileDescriptor.open(NOWHERE, ParcelFileDescriptor.MODE_READ_WRITE).use { nowhere ->
                val descriptor = nowhere.fileDescriptor
                for (command in commands) {
                    SHELL_COMMAND.invoke(
                        battery, descriptor, descriptor, descriptor, command.toTypedArray(), null, ResultReceiver(null),
                    )
                }
            }
        } finally {
            Binder.restoreCallingIdentity(caller)
        }
    }

    @Synchronized
    private fun describeProcessor(): Bundle {
        processor.update()
        return Bundle().apply { putString("state", processor.printCurrentState(SystemClock.uptimeMillis())) }
    }

    override fun query(uri: Uri, columns: Array<String>?, where: String?, values: Array<String>?, order: String?): Cursor? =
        null

    override fun getType(uri: Uri): String? = null

    override fun insert(uri: Uri, values: ContentValues?): Uri? = null

    override fun delete(uri: Uri, where: String?, values: Array<String>?) = 0

    override fun update(uri: Uri, values: ContentValues?, where: String?, arguments: Array<String>?) = 0

    private companion object {
        val ADB_KEYS = File("/data/misc/adb/adb_keys")

        /** Read by adb through the group of the folder. */
        const val ADB_KEYS_MODE = 416 // 0640

        /** What the agent sends to give the battery back its own values. */
        const val REAL_BATTERY = -1
        const val FULL = 100
        val NOWHERE = File("/dev/null")

        /** Not in the public SDK. */
        val SHELL_COMMAND: Method = IBinder::class.java.getMethod(
            "shellCommand",
            FileDescriptor::class.java,
            FileDescriptor::class.java,
            FileDescriptor::class.java,
            Array<String>::class.java,
            Class.forName("android.os.ShellCallback"),
            ResultReceiver::class.java,
        )
    }
}
