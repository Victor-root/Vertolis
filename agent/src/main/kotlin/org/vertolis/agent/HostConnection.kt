package org.vertolis.agent

import android.system.Os
import android.system.OsConstants
import android.util.Log
import java.io.DataInputStream
import java.io.EOFException
import java.io.FileDescriptor
import java.io.FileInputStream
import java.io.FileOutputStream
import java.io.IOException
import java.lang.reflect.InvocationTargetException
import java.net.SocketAddress
import java.nio.ByteBuffer
import java.nio.ByteOrder
import org.json.JSONObject

/**
 * Talks to the Windows side over vsock. The engine only forwards connections that Android opens.
 *
 * Each message is a little endian 32 bit length followed by a JSON object in UTF-8.
 */
class HostConnection(private val handler: RequestHandler, private val windows: DesktopWindows) {

    fun run() {
        while (true) {
            try {
                serve()
            } catch (e: Exception) {
                Log.w(TAG, "connection to the host lost", e)
            }
            Thread.sleep(RETRY_MS)
        }
    }

    private fun serve() {
        val socket = Os.socket(OsConstants.AF_VSOCK, OsConstants.SOCK_STREAM, 0)
        try {
            Os.connect(socket, hostAddress())
            val input = DataInputStream(FileInputStream(socket))
            val output = FileOutputStream(socket)
            send(output, JSONObject().put("type", "hello").put("protocol", PROTOCOL))
            windows.listen { event -> sendEvent(output, event) }
            while (true) {
                val request = receive(input)
                val response = JSONObject().put("type", "response").put("id", request.getLong("id"))
                try {
                    response.put("result", handler.handle(request))
                } catch (e: Exception) {
                    Log.w(TAG, "request failed", e)
                    val cause = if (e is InvocationTargetException) e.targetException else e
                    response.put("error", cause.message ?: cause.javaClass.simpleName)
                }
                send(output, response)
            }
        } finally {
            closeQuietly(socket)
        }
    }

    private fun receive(input: DataInputStream): JSONObject {
        val length = Integer.reverseBytes(input.readInt())
        if (length !in 1..MAX_MESSAGE) throw EOFException("invalid message length $length")
        val body = ByteArray(length)
        input.readFully(body)
        return JSONObject(String(body, Charsets.UTF_8))
    }

    private fun send(output: FileOutputStream, message: JSONObject) {
        val body = message.toString().toByteArray(Charsets.UTF_8)
        val frame = ByteBuffer.allocate(Int.SIZE_BYTES + body.size).order(ByteOrder.LITTLE_ENDIAN)
        synchronized(output) { output.write(frame.putInt(body.size).put(body).array()) }
    }

    /** A lost connection is handled by the thread that reads it. */
    private fun sendEvent(output: FileOutputStream, event: JSONObject) {
        try {
            send(output, event)
        } catch (e: IOException) {
            Log.w(TAG, "event not sent", e)
        }
    }

    private fun closeQuietly(socket: FileDescriptor) {
        try {
            Os.close(socket)
        } catch (_: Exception) {
        }
    }

    /** `android.system.VmSocketAddress` is not in the public SDK. */
    private fun hostAddress(): SocketAddress =
        Class.forName("android.system.VmSocketAddress")
            .getConstructor(Int::class.java, Int::class.java)
            .newInstance(PORT, HOST_CID) as SocketAddress

    private companion object {
        const val TAG = "VertolisAgent"
        const val PROTOCOL = 1
        const val HOST_CID = 2
        const val PORT = 7000
        const val RETRY_MS = 500L
        const val MAX_MESSAGE = 1 shl 20
    }
}
