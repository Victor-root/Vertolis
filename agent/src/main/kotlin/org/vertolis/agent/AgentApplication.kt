package org.vertolis.agent

import android.app.Application
import android.os.UserManager
import kotlin.concurrent.thread

/** Kept alive by the system (`android:persistent`), so the connection lives as long as Android. */
class AgentApplication : Application() {
    override fun onCreate() {
        super.onCreate()
        val windows = DesktopWindows(this)
        windows.start()
        thread(name = "host-connection") {
            val users = getSystemService(UserManager::class.java)
            while (!users.isUserUnlocked) Thread.sleep(UNLOCK_POLL_MS)
            HostConnection(RequestHandler(this, windows), windows).run()
        }
    }

    private companion object {
        const val UNLOCK_POLL_MS = 200L
    }
}
