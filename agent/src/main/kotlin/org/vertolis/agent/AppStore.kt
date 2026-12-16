package org.vertolis.agent

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.IntentSender
import android.content.pm.ApplicationInfo
import android.content.pm.PackageInstaller
import android.content.pm.PackageInstaller.SessionParams
import android.content.pm.PackageManager
import java.io.File
import java.io.InputStream
import java.util.UUID
import java.util.concurrent.CompletableFuture
import java.util.concurrent.TimeUnit
import org.json.JSONArray
import org.json.JSONObject

/** Installs and removes the apps of the user. */
class AppStore(private val context: Context) {

    private val packages = context.packageManager
    private val installer = packages.packageInstaller
    private val incoming = File(context.cacheDir, "incoming")
    private val received = mutableMapOf<String, PackageFile>()

    init {
        incoming.deleteRecursively()
    }

    /** Reads a file that the desktop sends on its own connection, and says what is in it. */
    @Synchronized
    fun receive(port: Int, size: Long): JSONObject {
        val id = UUID.randomUUID().toString()
        val directory = File(incoming, id).apply { mkdirs() }
        try {
            val file = File(directory, "received")
            HostSocket(port).use { socket -> save(socket.input, file, size) }
            val content = PackageFile(context, directory, file)
            received[id] = content
            return content.describe().put("id", id)
        } catch (e: Exception) {
            directory.deleteRecursively()
            throw e
        }
    }

    @Synchronized
    fun install(id: String) {
        val content = received[id] ?: throw IllegalArgumentException("the file is gone")
        val parameters = SessionParams(SessionParams.MODE_FULL_INSTALL).apply {
            setAppPackageName(content.packageName)
            setInstallReason(PackageManager.INSTALL_REASON_USER)
            setSize(content.apks.sumOf(File::length))
        }
        val session = installer.openSession(installer.createSession(parameters))
        try {
            content.apks.forEachIndexed { index, apk ->
                session.openWrite("$index.apk", 0, apk.length()).use { target ->
                    apk.inputStream().use { it.copyTo(target, BUFFER) }
                    session.fsync(target)
                }
            }
            awaitResult(session::commit)
        } catch (e: Exception) {
            session.abandon()
            throw e
        }
        discard(id)
    }

    @Synchronized
    fun discard(id: String) {
        received.remove(id)
        File(incoming, UUID.fromString(id).toString()).deleteRecursively()
    }

    fun uninstall(packageName: String) = awaitResult { installer.uninstall(packageName, it) }

    /** The apps that the user installed and can open. */
    fun installed(): JSONArray {
        val launcher = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER)
        val apps = packages.queryIntentActivities(launcher, PackageManager.ResolveInfoFlags.of(0))
            .map { it.activityInfo.applicationInfo }
            .filter { it.flags and ApplicationInfo.FLAG_SYSTEM == 0 }
            .distinctBy { it.packageName }
        return JSONArray(apps.map(::summary))
    }

    /** Calls back after each change to the list above, until the result is closed. */
    fun listen(changed: () -> Unit): AutoCloseable {
        val changes = IntentFilter().apply {
            addAction(Intent.ACTION_PACKAGE_ADDED)
            addAction(Intent.ACTION_PACKAGE_CHANGED)
            addAction(Intent.ACTION_PACKAGE_FULLY_REMOVED)
            addAction(Intent.ACTION_PACKAGE_REPLACED)
            addDataScheme("package")
        }
        val receiver = receiver { changed() }
        context.registerReceiver(receiver, changes, Context.RECEIVER_NOT_EXPORTED)
        // The names of the apps follow the language.
        context.registerReceiver(receiver, IntentFilter(Intent.ACTION_LOCALE_CHANGED), Context.RECEIVER_NOT_EXPORTED)
        return AutoCloseable { context.unregisterReceiver(receiver) }
    }

    private fun summary(app: ApplicationInfo): JSONObject {
        val info = packages.getPackageInfo(app.packageName, PackageManager.PackageInfoFlags.of(0))
        return JSONObject()
            .put("package", app.packageName)
            .put("label", packages.getApplicationLabel(app))
            .put("version", info.versionName ?: info.longVersionCode.toString())
            .put("updated", info.lastUpdateTime)
            .put("size", app.sourceDir.let(::File).parentFile?.walkBottomUp()?.sumOf(File::length) ?: 0)
    }

    private fun save(source: InputStream, target: File, size: Long) {
        target.outputStream().use { output ->
            val buffer = ByteArray(BUFFER)
            var left = size
            while (left > 0) {
                val count = source.read(buffer, 0, minOf(left, buffer.size.toLong()).toInt())
                if (count < 0) throw IllegalStateException("the transfer was interrupted")
                output.write(buffer, 0, count)
                left -= count
            }
        }
    }

    /** Waits for the answer that the package manager sends to an intent. */
    private fun awaitResult(start: (IntentSender) -> Unit) {
        val action = "${context.packageName}.RESULT.${UUID.randomUUID()}"
        val result = CompletableFuture<Intent>()
        val receiver = receiver { result.complete(it) }
        context.registerReceiver(receiver, IntentFilter(action), Context.RECEIVER_NOT_EXPORTED)
        try {
            val intent = Intent(action).setPackage(context.packageName)
            start(PendingIntent.getBroadcast(context, 0, intent, PendingIntent.FLAG_MUTABLE).intentSender)
            val answer = result.get(RESULT_TIMEOUT_MIN, TimeUnit.MINUTES)
            val status = answer.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)
            Journal.say(
                Journal.Tag.INSTALL,
                "Android answered $status ${answer.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE)}",
            )
            if (status != PackageInstaller.STATUS_SUCCESS) {
                throw IllegalStateException(answer.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE) ?: "status $status")
            }
        } finally {
            context.unregisterReceiver(receiver)
        }
    }

    private fun receiver(action: (Intent) -> Unit) = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) = action(intent)
    }

    private companion object {
        const val BUFFER = 1 shl 20
        const val RESULT_TIMEOUT_MIN = 10L
    }
}
