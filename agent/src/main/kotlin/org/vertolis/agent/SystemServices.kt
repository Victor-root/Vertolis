package org.vertolis.agent

import android.os.IBinder

/** The authority of what runs inside the system itself, see the server module. */
const val SYSTEM_PROVIDER = "org.vertolis.server"

/** The services of Android that have no class in the public SDK. */
object SystemServices {

    private val GET_SERVICE =
        Class.forName("android.os.ServiceManager").getMethod("getService", String::class.java)

    fun find(name: String) = GET_SERVICE.invoke(null, name) as IBinder?
}
