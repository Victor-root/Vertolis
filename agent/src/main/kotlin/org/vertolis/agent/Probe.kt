package org.vertolis.agent

import android.content.Context
import android.os.Bundle
import android.os.SystemClock
import android.util.Log
import java.io.File
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit

/** Measures what the user feels: how smoothly the app in front moves, and how soon it reacts. */
class Probe(private val context: Context, private val windows: DesktopWindows) {

    private val executor = Executors.newSingleThreadScheduledExecutor()
    private val drawing = mutableMapOf<String, DrawingTimes>()
    private var lastImage = 0L
    private var rounds = 0

    fun start() {
        instance = this
        executor.scheduleWithFixedDelay({ safely(::measure) }, PERIOD_MS, PERIOD_MS, TimeUnit.MILLISECONDS)
    }

    /** Says later how long the first image after this moment took. */
    private fun follow(action: String) {
        val start = System.nanoTime()
        executor.schedule({ safely { report(action, start) } }, REACTION_MS, TimeUnit.MILLISECONDS)
    }

    private fun report(action: String, start: Long) {
        val images = windows.packageInFront?.let(::images).orEmpty()
        val next = images.firstOrNull { it > start }
        val wasMoving = images.any { it in start - MOVING_NS..start }
        Journal.detail(Journal.Tag.LATENCY) {
            when {
                next == null -> "$action: no new image within $REACTION_MS ms"
                wasMoving -> "$action: next image after ${milliseconds(next - start)} ms, the app was already moving"
                else -> "$action: image after ${milliseconds(next - start)} ms"
            }
        }
    }

    private fun measure() {
        if (!Journal.isDetailed) return
        val app = windows.packageInFront ?: return
        describeImages(app)
        describeDrawing(app)
        if (rounds++ % ROUNDS_PER_SUMMARY == 0) describeSystem()
    }

    private fun describeImages(app: String) {
        val images = images(app).filter { it > lastImage }
        lastImage = images.lastOrNull() ?: return
        if (images.size < 2) return
        val gaps = images.zipWithNext { a, b -> b - a }.sorted()
        Journal.detail(Journal.Tag.FRAMES) {
            // Android remembers only so many.
            "$app, last ${images.size} images shown, gap between two: usual ${milliseconds(gaps[gaps.size / 2])} ms, " +
                "longest ${milliseconds(gaps.last())} ms"
        }
    }

    private fun describeDrawing(app: String) {
        val times = DrawingTimes.read(SystemReport.lines("gfxinfo", app)) ?: return
        val period = drawing.put(app, times)?.let(times::since) ?: return
        if (period.images > 0) Journal.detail(Journal.Tag.FRAMES) { "$app drew $period" }
    }

    private fun describeSystem() {
        val memory = File("/proc/meminfo").readLines().associate { line ->
            line.substringBefore(':') to line.substringAfter(':').trim().substringBefore(' ').toLong() / KILO
        }
        Journal.detail(Journal.Tag.PERFORMANCE) {
            "Android has ${memory["MemAvailable"]} MB free of ${memory["MemTotal"]}, " +
                "${memory["SwapFree"]} MB of swap free of ${memory["SwapTotal"]}"
        }
        val processor = context.contentResolver.call(SYSTEM_PROVIDER, "processor", null, Bundle.EMPTY)
        val busy = processor?.getString("state").orEmpty().lines().map(String::trim)
            .filter { it.contains("% ") && !it.startsWith("0%") }.take(BUSIEST)
        if (busy.isNotEmpty()) Journal.detail(Journal.Tag.PERFORMANCE) { "in Android: " + busy.joinToString("; ") }
    }

    /** When the last images of an app reached the screen, from the surface that has the most recent ones. */
    private fun images(app: String): List<Long> = SystemReport.lines("SurfaceFlinger", "--list")
        .map { it.removePrefix("RequestedLayerState{").substringBefore(" parentId") }
        .filter { app in it && '#' in it && OTHER_LAYERS.none(it::contains) }
        .map { layer ->
            SystemReport.lines("SurfaceFlinger", "--latency", layer).mapNotNull { line ->
                line.split('\t', ' ').getOrNull(1)?.toLongOrNull()?.takeIf { it in 1..<Long.MAX_VALUE }
            }
        }
        .maxByOrNull { it.lastOrNull() ?: 0 }
        .orEmpty()

    /** A measure that fails must never stop the next ones. */
    private fun safely(measure: () -> Unit) {
        try {
            measure()
        } catch (e: Exception) {
            Log.w(TAG, "measure failed", e)
        }
    }

    private fun milliseconds(nanoseconds: Long) = "%.1f".format(null, nanoseconds / NANOS_PER_MS)

    companion object {
        private const val TAG = "VertolisAgent"
        private const val PERIOD_MS = 2000L
        private const val ROUNDS_PER_SUMMARY = 5
        private const val REACTION_MS = 1000L
        private const val PAUSE_MS = 500L
        private const val MOVING_NS = 100_000_000L
        private const val NANOS_PER_MS = 1e6
        private const val KILO = 1024
        private const val BUSIEST = 8
        private val OTHER_LAYERS = listOf("ActivityRecord", "Task=", "Splash Screen")

        private var instance: Probe? = null
        private var lastAction = 0L

        /** Called for each action of the user. Those that follow at once are part of the same gesture. */
        fun acted(action: String) {
            val now = SystemClock.uptimeMillis()
            if (!Journal.isDetailed || now - lastAction < PAUSE_MS) return
            lastAction = now
            instance?.follow(action)
        }
    }
}
