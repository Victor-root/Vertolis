package org.vertolis.agent

import android.system.Os
import android.system.OsConstants
import java.io.Closeable
import java.io.FileDescriptor
import java.io.FileInputStream
import java.io.FileOutputStream
import java.net.SocketAddress

/** A vsock connection to the desktop program. The engine only forwards those that Android opens. */
class HostSocket(port: Int) : Closeable {

    private val descriptor: FileDescriptor = Os.socket(OsConstants.AF_VSOCK, OsConstants.SOCK_STREAM, 0)
    val input = FileInputStream(descriptor)
    val output = FileOutputStream(descriptor)

    init {
        try {
            Os.connect(descriptor, hostAddress(port))
        } catch (e: Exception) {
            close()
            throw e
        }
    }

    /** Nothing more comes from Android, and the desktop stops waiting. */
    fun end() = Os.shutdown(descriptor, OsConstants.SHUT_RDWR)

    override fun close() = Os.close(descriptor)

    /** `android.system.VmSocketAddress` is not in the public SDK. */
    private fun hostAddress(port: Int): SocketAddress =
        Class.forName("android.system.VmSocketAddress")
            .getConstructor(Int::class.java, Int::class.java)
            .newInstance(port, HOST_CID) as SocketAddress

    private companion object {
        const val HOST_CID = 2
    }
}
