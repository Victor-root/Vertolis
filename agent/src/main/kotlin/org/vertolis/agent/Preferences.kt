package org.vertolis.agent

import android.app.AlarmManager
import android.app.UiModeManager
import android.content.ComponentName
import android.content.Context
import android.hardware.input.InputDeviceIdentifier
import android.hardware.input.InputManager
import android.hardware.input.InputManagerGlobal
import android.hardware.input.KeyboardLayout
import android.icu.util.TimeZone
import android.media.AudioManager
import android.os.LocaleList
import android.provider.Settings
import android.view.InputDevice
import com.android.internal.app.LocalePicker
import java.util.Locale

/** Makes Android follow the choices of the user on the desktop. */
class Preferences(private val context: Context) {

    /** Android does not choose by itself an input method that has no languages. */
    fun useOwnInputMethod() {
        val name = ComponentName(context, KeyboardService::class.java).flattenToShortString()
        Settings.Secure.putString(context.contentResolver, Settings.Secure.ENABLED_INPUT_METHODS, name)
        Settings.Secure.putString(context.contentResolver, Settings.Secure.DEFAULT_INPUT_METHOD, name)
    }

    /** Like any program, Android plays at full level and the volume is the one of the desktop. */
    fun useFullVolume() {
        val audio = context.getSystemService(AudioManager::class.java)
        for (stream in STREAMS) audio.setStreamVolume(stream, audio.getStreamMaxVolume(stream), 0)
    }

    /** Like the screen of the desktop, which turns itself off, the phone never sleeps nor locks. */
    fun stayAwake() {
        Settings.System.putInt(context.contentResolver, Settings.System.SCREEN_OFF_TIMEOUT, Int.MAX_VALUE)
        Settings.Secure.putInt(context.contentResolver, SCREENSAVER_ENABLED, 0)
    }

    fun useTheme(dark: Boolean) {
        context.getSystemService(UiModeManager::class.java).nightMode =
            if (dark) UiModeManager.MODE_NIGHT_YES else UiModeManager.MODE_NIGHT_NO
    }

    fun useLanguages(languages: List<String>) {
        val locales = LocaleList(*languages.map(Locale::forLanguageTag).toTypedArray())
        if (!locales.isEmpty && locales != LocaleList.getDefault()) LocalePicker.updateLocales(locales)
    }

    /** Windows has its own names for time zones, which may differ from one region to the next. */
    fun useTimeZone(windowsName: String, region: String) {
        val zone = TimeZone.getIDForWindowsID(windowsName, region) ?: return
        Settings.Global.putInt(context.contentResolver, Settings.Global.AUTO_TIME_ZONE, 0)
        if (zone != TimeZone.getDefault().id) context.getSystemService(AlarmManager::class.java).setTimeZone(zone)
    }

    /** The closest layout of Android, for shortcuts and for the apps that read the keys themselves. */
    fun useKeyboard(language: String) {
        val locale = Locale.forLanguageTag(language)
        val inputs = context.getSystemService(InputManager::class.java)
        val layouts = (LAYOUTS.invoke(inputs) as Array<*>).filterIsInstance<KeyboardLayout>()
            .associateWith { layout -> List(layout.locales.size()) { layout.locales[it] } }
        val closest = layouts.entries.firstOrNull { locale in it.value }
            ?: layouts.entries.firstOrNull { (_, locales) -> locales.any { it.language == locale.language } }
            ?: return
        for (id in InputDevice.getDeviceIds()) {
            val keyboard = InputDevice.getDevice(id) ?: continue
            if (keyboard.isVirtual || keyboard.keyboardType != InputDevice.KEYBOARD_TYPE_ALPHABETIC) continue
            val device = IDENTIFIER.invoke(keyboard) as InputDeviceIdentifier
            InputManagerGlobal.getInstance().setKeyboardLayoutOverrideForInputDevice(device, closest.key.descriptor)
        }
    }

    private companion object {
        /** `Settings.Secure.SCREENSAVER_ENABLED` is not in the public SDK. */
        const val SCREENSAVER_ENABLED = "screensaver_enabled"

        val STREAMS = listOf(
            AudioManager.STREAM_MUSIC,
            AudioManager.STREAM_NOTIFICATION,
            AudioManager.STREAM_ALARM,
            AudioManager.STREAM_SYSTEM,
        )

        // These methods are not in the public SDK.
        val LAYOUTS = InputManager::class.java.getMethod("getKeyboardLayouts")
        val IDENTIFIER = InputDevice::class.java.getMethod("getIdentifier")
    }
}
