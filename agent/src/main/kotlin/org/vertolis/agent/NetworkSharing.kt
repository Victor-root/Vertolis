package org.vertolis.agent

import android.os.Process
import java.io.File
import java.io.IOException
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.InetAddress
import java.net.InetSocketAddress
import java.nio.ByteBuffer
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import org.json.JSONArray
import org.json.JSONObject

/**
 * Tells on which ports the apps wait for other devices, so that those can reach them: the TCP ones to the
 * desktop, which listens on the same ports, and the UDP ones to the engine, which brings what comes to them.
 */
class NetworkSharing {

    private val executor = Executors.newSingleThreadScheduledExecutor()
    private var isEnabled = false
    private var told = emptySet<Int>()
    private var toldEngine = emptyList<Int>()
    private var listener: ((JSONObject) -> Unit)? = null

    /** Where the apps wait, by TCP port. */
    @Volatile
    private var addresses = emptyMap<Int, InetAddress>()

    init {
        executor.scheduleWithFixedDelay(::look, PERIOD_MS, PERIOD_MS, TimeUnit.MILLISECONDS)
    }

    fun enable(wanted: Boolean) = executor.execute { isEnabled = wanted }

    fun listen(listener: (JSONObject) -> Unit) = executor.execute {
        this.listener = listener
        told = emptySet()
    }

    /** Where to reach what listens on TCP [port]: an app may wait on the address of the network only. */
    fun address(port: Int): InetAddress = addresses[port]?.takeUnless { it.isAnyLocalAddress } ?: LOOPBACK

    private fun look() {
        val tcp = if (isEnabled) TCP_TABLES.flatMap { sharedPorts(it, TCP_LISTENING) }.toMap() else emptyMap()
        addresses = tcp
        if (tcp.keys != told) {
            told = tcp.keys
            listener?.invoke(JSONObject().put("type", "ports").put("ports", JSONArray(tcp.keys.sorted())))
        }
        val udp = if (isEnabled) UDP_TABLES.flatMap { sharedPorts(it, UDP_UNCONNECTED) }.map { it.first } else emptyList()
        val wanted = udp.distinct().sorted().take(MOST_UDP_PORTS)
        if (wanted != toldEngine && tellEngine(wanted)) toldEngine = wanted
    }

    /** The engine takes the message on its way out of Android. */
    private fun tellEngine(ports: List<Int>): Boolean = try {
        val message = ByteBuffer.allocate(SHARED_UDP_PORTS.size + Short.SIZE_BYTES * ports.size).put(SHARED_UDP_PORTS)
        ports.forEach { message.putShort(it.toShort()) }
        DatagramSocket().use { it.send(DatagramPacket(message.array(), message.capacity(), ENGINE)) }
        true
    } catch (_: IOException) {
        false
    }

    /**
     * The ports of apps that other devices can reach, with their address. A line is
     * `sl local_address rem_address st ... uid`, with addresses and ports in hexadecimal.
     */
    private fun sharedPorts(table: String, state: String): List<Pair<Int, InetAddress>> = try {
        File(table).readLines().drop(1).mapNotNull { line ->
            val fields = line.trim().split(SPACES)
            val (hex, port) = fields[1].split(':')
            val bound = parseAddress(hex)
            (port.toInt(16) to bound).takeIf {
                val uid = fields[7].toInt()
                fields[3] == state && !bound.isLoopbackAddress && uid >= FIRST_APP_UID && uid != Process.myUid()
            }
        }
    } catch (_: IOException) {
        emptyList()
    }

    /** The kernel writes each group of four bytes the other way round. */
    private fun parseAddress(hex: String): InetAddress = InetAddress.getByAddress(
        hex.chunked(8).flatMap { group -> group.chunked(2).reversed() }.map { it.toInt(16).toByte() }.toByteArray(),
    )

    private companion object {
        const val PERIOD_MS = 2000L
        const val TCP_LISTENING = "0A"
        const val UDP_UNCONNECTED = "07"
        const val FIRST_APP_UID = 10000
        const val MOST_UDP_PORTS = 100
        val TCP_TABLES = listOf("/proc/net/tcp", "/proc/net/tcp6")
        val UDP_TABLES = listOf("/proc/net/udp", "/proc/net/udp6")
        val SPACES = Regex("\\s+")

        /** Java would choose the one of IPv6, where adb does not listen. */
        val LOOPBACK: InetAddress = InetAddress.getByName("127.0.0.1")

        /**
         * The discard port of an address reserved for examples, which leads nowhere: the message is only for the
         * engine. Android would not let this app reach an address of the local network.
         */
        val ENGINE = InetSocketAddress(InetAddress.getByAddress(byteArrayOf(192.toByte(), 0, 2, 1)), 9)
        val SHARED_UDP_PORTS = "vertolis-shared-udp-ports".toByteArray()
    }
}
