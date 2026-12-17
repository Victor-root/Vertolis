package org.vertolis.agent

import android.app.ActivityOptions
import android.app.Notification
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.ComponentName
import android.content.Context
import android.content.pm.ApplicationInfo
import android.service.notification.NotificationListenerService
import android.service.notification.StatusBarNotification
import org.json.JSONObject

/** Passes the notifications of the apps on to the desktop, and what the user does with them back. */
class NotificationRelay : NotificationListenerService() {

    override fun onListenerConnected() {
        instance = this
    }

    override fun onListenerDisconnected() {
        instance = null
    }

    override fun onNotificationPosted(posted: StatusBarNotification, ranking: RankingMap) {
        val notification = posted.notification
        val details = Ranking().takeIf { ranking.getRanking(posted.key, it) } ?: return
        val isWorthTelling = !posted.isOngoing &&
            notification.flags and Notification.FLAG_GROUP_SUMMARY == 0 &&
            details.importance >= NotificationManager.IMPORTANCE_DEFAULT &&
            isOfUser(posted.packageName)
        if (!isWorthTelling) return
        val texts = notification.extras
        val text = texts.getCharSequence(Notification.EXTRA_BIG_TEXT) ?: texts.getCharSequence(Notification.EXTRA_TEXT)
        listener?.invoke(
            event("notification", posted.key)
                .put("package", posted.packageName)
                .put("title", texts.getCharSequence(Notification.EXTRA_TITLE)?.toString().orEmpty().take(LONGEST))
                .put("text", text?.toString().orEmpty().take(LONGEST))
                .put("silent", notification.flags and Notification.FLAG_ONLY_ALERT_ONCE != 0),
        )
    }

    override fun onNotificationRemoved(removed: StatusBarNotification) {
        listener?.invoke(event("notification_gone", removed.key))
    }

    private fun isOfUser(packageName: String) =
        packageManager.getApplicationInfo(packageName, 0).flags and ApplicationInfo.FLAG_SYSTEM == 0

    private fun event(type: String, key: String) = JSONObject().put("type", type).put("key", key)

    companion object {
        private const val LONGEST = 1000

        @Volatile
        var listener: ((JSONObject) -> Unit)? = null

        @Volatile
        private var instance: NotificationRelay? = null

        private val ALLOW = NotificationManager::class.java.getMethod(
            "setNotificationListenerAccessGranted", ComponentName::class.java, Boolean::class.java,
        )

        fun enable(context: Context, wanted: Boolean) {
            val name = ComponentName(context, NotificationRelay::class.java)
            ALLOW.invoke(context.getSystemService(NotificationManager::class.java), name, wanted)
        }

        /** As when the user touches it in the notification shade. */
        fun open(key: String) {
            val relay = instance ?: return
            val posted = relay.getActiveNotifications(arrayOf(key)).firstOrNull() ?: return
            val options = ActivityOptions.makeBasic()
                .setPendingIntentBackgroundActivityStartMode(ActivityOptions.MODE_BACKGROUND_ACTIVITY_START_ALLOW_ALWAYS)
            try {
                posted.notification.contentIntent?.send(options.toBundle())
            } catch (_: PendingIntent.CanceledException) {
                // The app took it back meanwhile, the notification only goes away.
            }
            if (posted.notification.flags and Notification.FLAG_AUTO_CANCEL != 0) relay.cancelNotification(key)
        }

        fun dismiss(key: String) {
            instance?.cancelNotification(key)
        }
    }
}
