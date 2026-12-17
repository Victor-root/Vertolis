package org.vertolis.agent

import android.content.Context
import android.content.pm.PackageInfo
import android.content.pm.PackageManager
import android.content.pm.PermissionInfo
import android.os.Build
import java.io.File
import java.util.zip.ZipFile
import org.json.JSONArray
import org.json.JSONObject

/** The processor whose apps Android can open with the translator. */
const val TRANSLATED_PROCESSOR = "arm64-v8a"

/** An app received from the desktop, as a single APK or as a bundle of them. */
class PackageFile(private val context: Context, private val directory: File, received: File) {

    private val packages = context.packageManager

    /** What must be installed together. */
    val apks: List<File> = extract(received)

    private val info: PackageInfo = apks.firstNotNullOfOrNull { apk ->
        packages.getPackageArchiveInfo(apk.path, PackageManager.PackageInfoFlags.of(DETAILS.toLong()))?.also {
            it.applicationInfo?.run {
                sourceDir = apk.path
                publicSourceDir = apk.path
            }
        }
    } ?: throw IllegalArgumentException("unreadable")

    val packageName: String = info.packageName

    fun describe(): JSONObject {
        val app = info.applicationInfo ?: throw IllegalArgumentException("unreadable")
        val installed = installedVersion()
        return JSONObject()
            .put("package", packageName)
            .put("label", packages.getApplicationLabel(app))
            .put("icons", AppIcon.encode(packages.getApplicationIcon(app)))
            .put("version", info.versionName ?: info.longVersionCode.toString())
            .put("installed_version", installed?.versionName ?: JSONObject.NULL)
            .put("permissions", JSONArray(sensitivePermissions()))
            .put("problem", problem(app.minSdkVersion, installed) ?: JSONObject.NULL)
    }

    /** Why Android would refuse the app, in a word that the desktop explains to the user. */
    private fun problem(minimumSdk: Int, installed: PackageInfo?): String? {
        val processors = apks.flatMap(::processors).toSet()
        Journal.say(
            Journal.Tag.INSTALL,
            "$packageName ${info.versionName} (${info.longVersionCode}): ${apks.size} files, " +
                "processors ${processors.ifEmpty { "any" }} for ${Build.SUPPORTED_ABIS.toList()}, " +
                "Android $minimumSdk or later for ${Build.VERSION.SDK_INT}, installed ${installed?.longVersionCode}",
        )
        return when {
            processors.isNotEmpty() && Build.SUPPORTED_ABIS.none { it in processors } ->
                if (TRANSLATED_PROCESSOR in processors) "processor" else "old_processor"
            minimumSdk > Build.VERSION.SDK_INT -> "android_version"
            installed == null -> null
            !hasSameSigner() -> "signature"
            installed.longVersionCode > info.longVersionCode -> "older"
            else -> null
        }
    }

    private fun installedVersion(): PackageInfo? = try {
        packages.getPackageInfo(packageName, PackageManager.PackageInfoFlags.of(0))
    } catch (_: PackageManager.NameNotFoundException) {
        null
    }

    private fun hasSameSigner(): Boolean {
        val signing = info.signingInfo ?: return true
        val signers = if (signing.hasMultipleSigners()) signing.apkContentsSigners else signing.signingCertificateHistory
        return signers.any {
            packages.hasSigningCertificate(packageName, it.toByteArray(), PackageManager.CERT_INPUT_RAW_X509)
        }
    }

    /** In the words of Android, for those that it asks the user about. */
    private fun sensitivePermissions(): List<String> =
        info.requestedPermissions.orEmpty().mapNotNull { name ->
            try {
                packages.getPermissionInfo(name, 0)
                    .takeIf { it.protection == PermissionInfo.PROTECTION_DANGEROUS }
                    ?.loadLabel(packages)?.toString()
            } catch (_: PackageManager.NameNotFoundException) {
                null
            }
        }.distinct()

    /** Takes the APKs out of a bundle, only with those made for the processor that suits it best. */
    private fun extract(received: File): List<File> = ZipFile(received).use { zip ->
        if (zip.getEntry("AndroidManifest.xml") != null) return listOf(received)
        val entries = zip.entries().asSequence()
            .filter { !it.isDirectory && it.name.endsWith(".apk") && !it.name.startsWith(COMPLETE_VARIANTS) }
            .toList()
        val apks = entries.mapIndexed { index, entry ->
            // The name inside the bundle is not trusted.
            File(directory, "$index.apk").also { target ->
                zip.getInputStream(entry).use { source -> target.outputStream().use(source::copyTo) }
            }
        }
        val known = apks.associateWith(::processors)
        // Without any usable library, the reason is better explained with all of them.
        val best = Build.SUPPORTED_ABIS.firstOrNull { abi -> known.values.any { abi in it } } ?: return@use apks
        known.filterValues { it.isEmpty() || best in it }.keys.toList()
    }

    private fun processors(apk: File): Set<String> = ZipFile(apk).use { zip ->
        zip.entries().asSequence().mapNotNull { NATIVE_LIBRARY.matchEntire(it.name)?.groupValues?.get(1) }.toSet()
    }

    private companion object {
        const val DETAILS = PackageManager.GET_PERMISSIONS or PackageManager.GET_SIGNING_CERTIFICATES
        val NATIVE_LIBRARY = Regex("lib/([^/]+)/[^/]+\\.so")

        /** Google's bundles also hold whole apps, for old versions of Android. */
        const val COMPLETE_VARIANTS = "standalones/"
    }
}
