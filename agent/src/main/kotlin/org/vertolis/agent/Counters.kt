package org.vertolis.agent

import android.net.TrafficStats
import java.io.File
import org.json.JSONObject

/** What Android has read and written on its disks and its network since it started, in bytes. */
object Counters {

    private val DISKSTATS = File("/proc/diskstats")
    /** The disks that the engine gives, without their partitions. */
    private val WHOLE_DISK = Regex("vd[a-z]")
    private const val SECTOR = 512L
    private const val NAME = 2
    private const val SECTORS_READ = 5
    private const val SECTORS_WRITTEN = 9

    fun read(): JSONObject {
        var read = 0L
        var written = 0L
        for (line in DISKSTATS.readLines()) {
            val fields = line.trim().split(Regex("\\s+"))
            if (fields.size <= SECTORS_WRITTEN || !WHOLE_DISK.matches(fields[NAME])) continue
            read += fields[SECTORS_READ].toLong() * SECTOR
            written += fields[SECTORS_WRITTEN].toLong() * SECTOR
        }
        return JSONObject()
            .put("disk_read", read)
            .put("disk_written", written)
            .put("network_received", TrafficStats.getTotalRxBytes())
            .put("network_sent", TrafficStats.getTotalTxBytes())
    }
}
