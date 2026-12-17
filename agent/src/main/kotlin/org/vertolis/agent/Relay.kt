package org.vertolis.agent

import android.util.Log
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream
import java.net.InetAddress
import java.net.Socket
import java.util.concurrent.Executors

/** Joins a connection of the desktop and one to a port of Android. */
object Relay {

    private const val TAG = "VertolisAgent"
    private const val BUFFER = 1 shl 16

    /** Java would choose the one of IPv6, where adb does not listen. */
    private val LOCAL_ADDRESS = InetAddress.getByName("127.0.0.1")

    private val threads = Executors.newCachedThreadPool()

    /** [port] is the one where the desktop waits, [target] the one that something in Android listens on. */
    fun start(port: Int, target: Int) = threads.execute {
        try {
            HostSocket(port).use { host ->
                Socket(LOCAL_ADDRESS, target).use { local ->
                    local.tcpNoDelay = true
                    val answers = threads.submit {
                        copy(local.getInputStream(), host.output)
                        host.end()
                    }
                    copy(host.input, local.getOutputStream())
                    // The other side may still answer once it has read everything.
                    if (!local.isClosed) local.shutdownOutput()
                    answers.get()
                }
            }
        } catch (e: Exception) {
            Log.w(TAG, "connection to port $target lost", e)
        }
    }

    private fun copy(from: InputStream, to: OutputStream) {
        val buffer = ByteArray(BUFFER)
        try {
            while (true) {
                val count = from.read(buffer)
                if (count <= 0) return
                to.write(buffer, 0, count)
            }
        } catch (_: IOException) {
            // One side is gone, which ends the relay like a normal end.
        }
    }
}
