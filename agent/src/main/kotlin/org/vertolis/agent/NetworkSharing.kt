package org.vertolis.agent

import java.io.File
import java.io.IOException
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import org.json.JSONArray
import org.json.JSONObject

/** Tells the desktop on which ports the apps wait for connections, so that other devices can reach them. */
class NetworkSharing {

    private val executor = Executors.newSingleThreadScheduledExecutor()
    private var isEnabled = false
    private var told = emptySet<Int>()
    private var listener: ((JSONObject) -> Unit)? = null

    init {
        executor.scheduleWithFixedDelay(::look, PERIOD_MS, PERIOD_MS, TimeUnit.MILLISECONDS)
    }

    fun enable(wanted: Boolean) = executor.execute { isEnabled = wanted }

    fun listen(listener: (JSONObject) -> Unit) = executor.execute {
        this.listener = listener
        told = emptySet()
    }

    private fun look() {
        val ports = if (isEnabled) TABLES.flatMap(::openPorts).toSortedSet() else emptySet()
        if (ports == told) return
        told = ports
        listener?.invoke(JSONObject().put("type", "ports").put("ports", JSONArray(ports)))
    }

    /** `sl local_address rem_address st ... uid`, with addresses and ports in hexadecimal. */
    private fun openPorts(table: String): List<Int> = try {
        File(table).readLines().drop(1).mapNotNull { line ->
            val fields = line.trim().split(SPACES)
            val (address, port) = fields[1].split(':')
            val isForOthers = address.all { it == '0' }
            port.toInt(16).takeIf { fields[3] == LISTENING && isForOthers && fields[7].toInt() >= FIRST_APP_UID }
        }
    } catch (_: IOException) {
        emptyList()
    }

    private companion object {
        const val PERIOD_MS = 2000L
        const val LISTENING = "0A"
        const val FIRST_APP_UID = 10000
        val TABLES = listOf("/proc/net/tcp", "/proc/net/tcp6")
        val SPACES = Regex("\\s+")
    }
}
