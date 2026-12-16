package org.vertolis.agent

import android.os.IBinder
import android.os.ParcelFileDescriptor

/** What the services of Android tell about themselves to developers, as `dumpsys` does. */
object SystemReport {

    private val GET_SERVICE =
        Class.forName("android.os.ServiceManager").getMethod("getService", String::class.java)

    fun lines(service: String, vararg arguments: String): List<String> {
        val binder = GET_SERVICE.invoke(null, service) as IBinder? ?: return emptyList()
        val (source, target) = ParcelFileDescriptor.createPipe()
        target.use { binder.dumpAsync(it.fileDescriptor, arguments) }
        return ParcelFileDescriptor.AutoCloseInputStream(source).bufferedReader().use { it.readLines() }
    }
}
