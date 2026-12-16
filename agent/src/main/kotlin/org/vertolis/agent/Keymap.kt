package org.vertolis.agent

import org.json.JSONObject

/**
 * What each key types on the keyboard of the desktop, as Windows itself defines it.
 *
 * Keys have their Linux code and one entry for each combination of Shift, AltGr and Caps Lock.
 */
class Keymap(description: JSONObject) {

    /** What a key types, or the accent that it adds to the next one. */
    class Entry(val text: String, val isDead: Boolean)

    private val keys: Map<Int, List<Entry?>> = description.getJSONObject("keys").let { keys ->
        keys.keys().asSequence().associate { code ->
            val entries = keys.getJSONArray(code)
            code.toInt() to List(entries.length()) { entry(entries.getString(it)) }
        }
    }

    private val accents: Map<String, Map<String, String>> = description.getJSONObject("accents").let { accents ->
        accents.keys().asSequence().associateWith { accent ->
            val letters = accents.getJSONObject(accent)
            letters.keys().asSequence().associateWith(letters::getString)
        }
    }

    fun entry(key: Int, shift: Boolean, altGr: Boolean, capsLock: Boolean): Entry? {
        val combination = (if (shift) SHIFT else 0) or (if (altGr) ALT_GR else 0) or (if (capsLock) CAPS_LOCK else 0)
        return keys[key]?.getOrNull(combination)
    }

    /** Both characters are typed when they do not combine, as on Windows. */
    fun combine(accent: String, text: String): String = accents[accent]?.get(text) ?: (accent + text)

    private fun entry(value: String): Entry? = when {
        value.isEmpty() -> null
        value[0] == DEAD_MARK -> Entry(value.substring(1), isDead = true)
        else -> Entry(value, isDead = false)
    }

    companion object {
        private const val SHIFT = 1
        private const val ALT_GR = 2
        private const val CAPS_LOCK = 4
        private const val DEAD_MARK = '\u0000'

        /** Unknown until the desktop describes its keyboard. */
        @Volatile
        var current: Keymap? = null
    }
}
