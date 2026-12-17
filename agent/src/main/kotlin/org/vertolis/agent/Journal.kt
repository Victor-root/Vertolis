package org.vertolis.agent

import org.json.JSONObject

/** What the agent says in the journal of the desktop, under the [Tag] that it belongs to. */
object Journal {

    enum class Tag { ADB, FRAMES, INSTALL, KEYBOARD, LATENCY, PERFORMANCE, WINDOW }

    /** Details cost time, the user asks for them. */
    @Volatile
    var isDetailed = false

    @Volatile
    private var listener: ((JSONObject) -> Unit)? = null

    fun listen(listener: (JSONObject) -> Unit) {
        this.listener = listener
    }

    fun say(tag: Tag, message: String) = send(tag, "info", message)

    /** [message] is only made if it is wanted. */
    inline fun detail(tag: Tag, message: () -> String) {
        if (isDetailed) sendDetail(tag, message())
    }

    @PublishedApi
    internal fun sendDetail(tag: Tag, message: String) = send(tag, "debug", message)

    private fun send(tag: Tag, level: String, message: String) {
        listener?.invoke(
            JSONObject()
                .put("type", "log")
                .put("tag", tag.name.lowercase())
                .put("level", level)
                .put("message", message),
        )
    }
}
