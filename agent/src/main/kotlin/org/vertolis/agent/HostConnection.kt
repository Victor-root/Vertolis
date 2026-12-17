package org.vertolis.agent

import android.util.Log
import java.io.DataInputStream
import java.io.EOFException
import java.io.IOException
import java.io.OutputStream
import java.lang.reflect.InvocationTargetException
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.concurrent.Executors
import org.json.JSONObject

/**
 * Talks to the Windows side.
 *
 * Each message is a little endian 32 bit length followed by a JSON object in UTF-8. Requests that have an
 * `id` are answered.
 */
class HostConnection(
    private val handler: RequestHandler,
    private val windows: DesktopWindows,
    private val store: AppStore,
    private val sharing: NetworkSharing,
) {

    /** Runs what takes time, so that the mouse and the keyboard never wait. */
    private val background = Executors.newCachedThreadPool()

    fun run() {
        while (true) {
            try {
                HostSocket(PORT).use(::serve)
            } catch (e: Exception) {
                Log.w(TAG, "connection to the host lost", e)
            }
            Thread.sleep(RETRY_MS)
        }
    }

    private fun serve(socket: HostSocket) {
        val input = DataInputStream(socket.input)
        val output = socket.output
        send(output, JSONObject().put("type", "hello").put("protocol", PROTOCOL))
        Journal.listen { line -> sendEvent(output, line) }
        NotificationRelay.listener = { event -> sendEvent(output, event) }
        handler.clipboard.listen { event -> sendEvent(output, event) }
        sharing.listen { event -> sendEvent(output, event) }
        LinkActivity.listener = { link -> sendEvent(output, JSONObject().put("type", "link").put("link", link)) }
        windows.listen { event -> sendEvent(output, event) }
        sendApps(output)
        val changes = store.listen { background.execute { sendApps(output) } }
        changes.use {
            while (true) {
                val request = receive(input)
                if (handler.takesTime(request)) {
                    background.execute { sendEvent(output, answer(request)) }
                } else {
                    val response = answer(request)
                    if (response.has("id")) send(output, response)
                }
            }
        }
    }

    private fun answer(request: JSONObject): JSONObject {
        val response = JSONObject().put("type", "response").putOpt("id", request.opt("id"))
        try {
            response.put("result", handler.handle(request))
        } catch (e: Exception) {
            Log.w(TAG, "request failed", e)
            val cause = if (e is InvocationTargetException) e.targetException else e
            response.put("error", cause.message ?: cause.javaClass.simpleName)
        }
        return response
    }

    private fun sendApps(output: OutputStream) =
        sendEvent(output, JSONObject().put("type", "apps").put("apps", store.installed()))

    private fun receive(input: DataInputStream): JSONObject {
        val length = Integer.reverseBytes(input.readInt())
        if (length !in 1..MAX_MESSAGE) throw EOFException("invalid message length $length")
        val body = ByteArray(length)
        input.readFully(body)
        return JSONObject(String(body, Charsets.UTF_8))
    }

    private fun send(output: OutputStream, message: JSONObject) {
        val body = message.toString().toByteArray(Charsets.UTF_8)
        if (body.size > MAX_MESSAGE) {
            // The desktop would end the connection.
            Log.w(TAG, "a message of ${body.size} bytes is too long")
            return
        }
        val frame = ByteBuffer.allocate(Int.SIZE_BYTES + body.size).order(ByteOrder.LITTLE_ENDIAN)
        synchronized(output) { output.write(frame.putInt(body.size).put(body).array()) }
    }

    /** A lost connection is handled by the thread that reads it. */
    private fun sendEvent(output: OutputStream, event: JSONObject) {
        try {
            send(output, event)
        } catch (e: IOException) {
            Log.w(TAG, "event not sent", e)
        }
    }

    private companion object {
        const val TAG = "VertolisAgent"
        const val PROTOCOL = 1
        const val PORT = 7000
        const val RETRY_MS = 500L
        const val MAX_MESSAGE = 1 shl 20
    }
}
