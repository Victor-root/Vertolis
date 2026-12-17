package org.vertolis.agent

import android.content.Context
import android.graphics.Bitmap
import android.graphics.Point
import android.hardware.display.DisplayManager
import android.hardware.display.VirtualDisplay
import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaFormat
import android.media.MediaMuxer
import android.view.Display
import android.view.Surface
import android.view.WindowManagerGlobal
import android.window.ScreenCaptureInternal
import java.io.File
import java.util.concurrent.CompletableFuture
import java.util.concurrent.ExecutionException
import java.util.concurrent.TimeUnit

/** Pictures and videos of the whole phone, which the desktop keeps. They have the size that it shows. */
class Capture(private val context: Context) {

    private val displays = context.getSystemService(DisplayManager::class.java)
    private val video = File(context.cacheDir, "recording.mp4")
    private var recording: Recording? = null

    private class Recording(
        val encoder: MediaCodec,
        val input: Surface,
        val mirror: VirtualDisplay,
        val written: CompletableFuture<Unit>,
    )

    /** Sends a picture of the phone, in PNG, on a connection of its own. */
    fun screenshot(port: Int) {
        val captured = CompletableFuture<ScreenCaptureInternal.ScreenshotHardwareBuffer>()
        val listener = ScreenCaptureInternal.ScreenCaptureListener { buffer, status ->
            if (status == CAPTURED && buffer != null) captured.complete(buffer) else captured.completeExceptionally(
                IllegalStateException("Android took no picture of the phone: $status"),
            )
        }
        WindowManagerGlobal.getWindowManagerService().captureDisplay(Display.DEFAULT_DISPLAY, null, listener)
        val buffer = captured.get(SCREENSHOT_TIMEOUT_S, TimeUnit.SECONDS)
        // Its pixels stay in graphics memory, where they cannot be compressed.
        val picture = try {
            buffer.asBitmap().copy(Bitmap.Config.ARGB_8888, false)
        } finally {
            buffer.close()
        }
        try {
            HostSocket(port).use { socket ->
                picture.compress(Bitmap.CompressFormat.PNG, BEST_QUALITY, socket.output)
                socket.end()
            }
        } finally {
            picture.recycle()
        }
    }

    /**
     * Records what the phone shows in a video, through a display of its own that mirrors it. The encoder
     * repeats the last image while nothing moves, so that the video keeps the length of the recording.
     */
    @Synchronized
    fun startRecording() {
        check(recording == null) { "the phone is already recorded" }
        val phone = displays.getDisplay(Display.DEFAULT_DISPLAY)
        val size = Point().also(phone::getRealSize)
        // The encoder wants even sizes.
        val (width, height) = size.x / 2 * 2 to size.y / 2 * 2
        val format = MediaFormat.createVideoFormat(MediaFormat.MIMETYPE_VIDEO_AVC, width, height).apply {
            setInteger(MediaFormat.KEY_COLOR_FORMAT, MediaCodecInfo.CodecCapabilities.COLOR_FormatSurface)
            setInteger(MediaFormat.KEY_BIT_RATE, BIT_RATE)
            setInteger(MediaFormat.KEY_FRAME_RATE, FRAME_RATE)
            setInteger(MediaFormat.KEY_I_FRAME_INTERVAL, KEY_FRAME_INTERVAL_S)
            setLong(MediaFormat.KEY_REPEAT_PREVIOUS_FRAME_AFTER, REPEAT_AFTER_US)
        }
        val encoder = MediaCodec.createEncoderByType(MediaFormat.MIMETYPE_VIDEO_AVC)
        try {
            encoder.configure(format, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
            val input = encoder.createInputSurface()
            encoder.start()
            val mirror = displays.createVirtualDisplay(
                MIRROR_NAME, width, height, context.resources.displayMetrics.densityDpi, input,
                DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR,
            )
            val written = CompletableFuture<Unit>()
            Thread({
                try {
                    write(encoder)
                    written.complete(Unit)
                } catch (e: Exception) {
                    written.completeExceptionally(e)
                }
            }, "recording").start()
            recording = Recording(encoder, input, mirror, written)
        } catch (e: Exception) {
            encoder.release()
            throw e
        }
    }

    /** Stops the recording and sends the video, in MP4, on a connection of its own. */
    @Synchronized
    fun stopRecording(port: Int) {
        val current = recording ?: error("the phone is not recorded")
        recording = null
        try {
            current.mirror.release()
            current.encoder.signalEndOfInputStream()
            try {
                current.written.get(STOP_TIMEOUT_MS, TimeUnit.MILLISECONDS)
            } catch (e: ExecutionException) {
                throw e.cause ?: e
            }
            HostSocket(port).use { socket ->
                video.inputStream().use { it.copyTo(socket.output) }
                socket.end()
            }
        } finally {
            current.encoder.release()
            current.input.release()
            video.delete()
        }
    }

    /** Puts what the encoder makes in the video file, until the end of the recording. */
    private fun write(encoder: MediaCodec) {
        val muxer = MediaMuxer(video.path, MediaMuxer.OutputFormat.MUXER_OUTPUT_MPEG_4)
        var track = -1
        val info = MediaCodec.BufferInfo()
        try {
            while (true) {
                val index = encoder.dequeueOutputBuffer(info, WAIT_US)
                if (index == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED) {
                    track = muxer.addTrack(encoder.outputFormat)
                    muxer.start()
                }
                if (index < 0) continue
                val isConfiguration = info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG != 0
                if (!isConfiguration && info.size > 0 && track >= 0) {
                    muxer.writeSampleData(track, requireNotNull(encoder.getOutputBuffer(index)), info)
                }
                encoder.releaseOutputBuffer(index, false)
                if (info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM != 0) break
            }
            check(track >= 0) { "the video is empty" }
            muxer.stop()
        } finally {
            muxer.release()
        }
    }

    private companion object {
        /** The status of a picture that Android took. */
        const val CAPTURED = 0
        const val SCREENSHOT_TIMEOUT_S = 5L
        /** PNG ignores it, as it loses nothing. */
        const val BEST_QUALITY = 100

        const val MIRROR_NAME = "Vertolis recording"
        /** Enough for sharp text at the size of the phone on the desktop. */
        const val BIT_RATE = 8_000_000
        const val FRAME_RATE = 60
        const val KEY_FRAME_INTERVAL_S = 1
        const val REPEAT_AFTER_US = 100_000L
        const val WAIT_US = 100_000L
        const val STOP_TIMEOUT_MS = 10_000L
    }
}
