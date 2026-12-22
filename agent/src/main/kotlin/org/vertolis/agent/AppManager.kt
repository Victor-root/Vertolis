package org.vertolis.agent

import android.Manifest
import android.app.ActivityManager
import android.app.AppOpsManager
import android.app.compat.CompatChanges
import android.app.compat.PackageOverride
import android.app.usage.StorageStatsManager
import android.content.Context
import android.content.pm.ApplicationInfo
import android.content.pm.IPackageDataObserver
import android.content.pm.PackageInfo
import android.content.pm.PackageManager
import android.content.pm.PermissionInfo
import android.os.Process
import android.os.UserHandle
import android.os.storage.StorageManager
import java.lang.reflect.Field
import java.lang.reflect.Method
import java.util.concurrent.CompletableFuture
import java.util.concurrent.Executor
import java.util.concurrent.TimeUnit
import java.util.function.Consumer
import org.json.JSONArray
import org.json.JSONObject

/** What the desktop shows and changes of an installed app. */
class AppManager(private val context: Context) {

    private class Permission(val name: String, val label: String?, val members: List<String>, val granted: Boolean)

    private val packages = context.packageManager
    private val activities = context.getSystemService(ActivityManager::class.java)
    private val operations = context.getSystemService(AppOpsManager::class.java)

    fun describe(packageName: String): JSONObject {
        val info = packageInfo(packageName)
        val stats = context.getSystemService(StorageStatsManager::class.java)
            .queryStatsForPackage(StorageManager.UUID_DEFAULT, packageName, Process.myUserHandle())
        return JSONObject()
            .put("installed", info.firstInstallTime)
            .put("updated", info.lastUpdateTime)
            .put("app_size", stats.appBytes)
            .put("cache_size", stats.cacheBytes)
            // Android counts the cache in the data.
            .put("data_size", stats.dataBytes - stats.cacheBytes)
            // Android deletes such an app when it starts without the translator.
            .put("translated", PRIMARY_PROCESSOR.get(info.applicationInfo) == TRANSLATED_PROCESSOR)
            .put("high_resolution", CompatChanges.isChangeEnabled(DOWNSCALED_INVERSE, packageName, Process.myUserHandle()))
            .put(
                "permissions",
                JSONArray(
                    permissions(info).map {
                        JSONObject().put("name", it.name).putOpt("label", it.label).put("granted", it.granted)
                    },
                ),
            )
    }

    /** The app is stopped by Android when it loses a permission, as on any phone. */
    fun allow(packageName: String, name: String, granted: Boolean) {
        val info = packageInfo(packageName)
        OPERATIONS[name]?.let { operation ->
            val mode = if (granted) AppOpsManager.MODE_ALLOWED else AppOpsManager.MODE_ERRORED
            SET_MODE.invoke(operations, operation, info.applicationInfo!!.uid, packageName, mode)
            return
        }
        val permission = permissions(info).firstOrNull { it.name == name }
            ?: throw IllegalArgumentException("$packageName does not ask for $name")
        for (member in permission.members) {
            (if (granted) GRANT else REVOKE).invoke(packages, packageName, member, Process.myUserHandle())
        }
    }

    /** Gives the app every permission that it asks for, and lets it work in the background without limit. */
    fun trust(packageName: String) {
        for (permission in permissions(packageInfo(packageName))) allow(packageName, permission.name, true)
        val exemptions = context.getSystemService(POWER_EXEMPTION_SERVICE)
        ADD_EXEMPTION.invoke(exemptions, packageName)
    }

    /**
     * The app gets twice as many pixels in each direction, and Android halves its picture. Some apps only
     * have a layout for screens as fine as those of phones. A running app would keep its previous size.
     */
    fun useHighResolution(packageName: String, wanted: Boolean) {
        if (wanted) {
            val enabled = PackageOverride.Builder().setEnabled(true).build()
            CompatChanges.putPackageOverrides(packageName, HALVED_PICTURE.associateWith { enabled })
        } else {
            CompatChanges.removePackageOverrides(packageName, HALVED_PICTURE)
        }
        stop(packageName)
    }

    fun stop(packageName: String) {
        FORCE_STOP.invoke(activities, packageName)
    }

    fun clearCache(packageName: String) = awaitRemoval { observer ->
        DELETE_CACHE.invoke(packages, packageName, observer)
    }

    fun clearData(packageName: String) = awaitRemoval { observer ->
        CLEAR_DATA.invoke(activities, packageName, observer)
    }

    private fun packageInfo(packageName: String) =
        packages.getPackageInfo(packageName, PackageManager.PackageInfoFlags.of(PackageManager.GET_PERMISSIONS.toLong()))

    /** Android asks the user for whole groups, so they are shown as such. */
    private fun permissions(info: PackageInfo): List<Permission> {
        val requested = info.requestedPermissions.orEmpty().toList()
        val granted = requested.filterIndexed { index, _ ->
            info.requestedPermissionsFlags!![index] and PackageInfo.REQUESTED_PERMISSION_GRANTED != 0
        }.toSet()
        val groups = requested.filter(::isAsked).groupBy(::groupOf)
            .map { (group, members) -> Permission(group, groupLabel(group), members, members.any(granted::contains)) }
        val uid = info.applicationInfo!!.uid
        val special = OPERATIONS.filterKeys(requested::contains).map { (name, operation) ->
            val mode = operations.unsafeCheckOpNoThrow(operation, uid, info.packageName)
            Permission(name, null, emptyList(), mode == AppOpsManager.MODE_ALLOWED)
        }
        return groups.sortedBy { it.label } + special
    }

    private fun isAsked(name: String) = try {
        packages.getPermissionInfo(name, 0).protection == PermissionInfo.PROTECTION_DANGEROUS
    } catch (_: PackageManager.NameNotFoundException) {
        false
    }

    private fun groupOf(permission: String): String {
        val group = CompletableFuture<String>()
        GET_GROUP.invoke(packages, permission, Executor(Runnable::run), Consumer(group::complete))
        return group.get(TIMEOUT_S, TimeUnit.SECONDS) ?: permission
    }

    private fun groupLabel(name: String) = try {
        packages.getPermissionGroupInfo(name, 0).loadLabel(packages).toString()
    } catch (_: PackageManager.NameNotFoundException) {
        packages.getPermissionInfo(name, 0).loadLabel(packages).toString()
    }

    private fun awaitRemoval(remove: (IPackageDataObserver) -> Unit) {
        val removed = CompletableFuture<Boolean>()
        remove(object : IPackageDataObserver.Stub() {
            override fun onRemoveCompleted(packageName: String?, succeeded: Boolean) {
                removed.complete(succeeded)
            }
        })
        check(removed.get(TIMEOUT_S, TimeUnit.SECONDS)) { "Android could not delete the files" }
    }

    private companion object {
        const val TIMEOUT_S = 20L

        /** Permissions with a page of their own in the settings of Android. */
        val OPERATIONS = mapOf(
            Manifest.permission.MANAGE_EXTERNAL_STORAGE to "android:manage_external_storage",
            Manifest.permission.REQUEST_INSTALL_PACKAGES to "android:request_install_packages",
            Manifest.permission.SYSTEM_ALERT_WINDOW to AppOpsManager.OPSTR_SYSTEM_ALERT_WINDOW,
        )

        /** From `CompatModePackages`: the app is scaled, by a half, and grows by as much beforehand. */
        const val DOWNSCALED = 168419799L
        const val DOWNSCALE_50 = 176926741L
        const val DOWNSCALED_INVERSE = 273564678L
        val HALVED_PICTURE = setOf(DOWNSCALED, DOWNSCALE_50, DOWNSCALED_INVERSE)

        /** Not in the public SDK. */
        val PRIMARY_PROCESSOR: Field = ApplicationInfo::class.java.getField("primaryCpuAbi")

        // These methods are not in the public SDK.
        val FORCE_STOP = ActivityManager::class.java.getMethod("forceStopPackage", String::class.java)
        val CLEAR_DATA = ActivityManager::class.java
            .getMethod("clearApplicationUserData", String::class.java, IPackageDataObserver::class.java)
        val DELETE_CACHE = PackageManager::class.java
            .getMethod("deleteApplicationCacheFiles", String::class.java, IPackageDataObserver::class.java)
        val GRANT = changePermission("grantRuntimePermission")
        val REVOKE = changePermission("revokeRuntimePermission")
        val GET_GROUP = PackageManager::class.java.getMethod(
            "getGroupOfPlatformPermission", String::class.java, Executor::class.java, Consumer::class.java,
        )
        /** `Context.POWER_EXEMPTION_SERVICE`. */
        const val POWER_EXEMPTION_SERVICE = "power_exemption"
        val ADD_EXEMPTION: Method = Class.forName("android.os.PowerExemptionManager")
            .getMethod("addToPermanentAllowList", String::class.java)
        val SET_MODE = AppOpsManager::class.java.getMethod(
            "setMode", String::class.java, Int::class.java, String::class.java, Int::class.java,
        )

        fun changePermission(method: String) = PackageManager::class.java
            .getMethod(method, String::class.java, String::class.java, UserHandle::class.java)
    }
}
