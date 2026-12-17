package org.vertolis.agent

import android.os.ParcelFileDescriptor

/** What the services of Android tell about themselves to developers, as `dumpsys` does. */
object SystemReport {

    fun lines(service: String, vararg arguments: String): List<String> {
        val binder = SystemServices.find(service) ?: return emptyList()
        val (source, target) = ParcelFileDescriptor.createPipe()
        target.use { binder.dumpAsync(it.fileDescriptor, arguments) }
        return ParcelFileDescriptor.AutoCloseInputStream(source).bufferedReader().use { it.readLines() }
    }
}
