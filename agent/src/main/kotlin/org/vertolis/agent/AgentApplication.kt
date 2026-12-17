package org.vertolis.agent

import android.app.Application
import android.os.UserManager
import kotlin.concurrent.thread

/** Kept alive by the system (`android:persistent`), so the connection lives as long as Android. */
class AgentApplication : Application() {
    override fun onCreate() {
        super.onCreate()
        val windows = DesktopWindows(this)
        val counter = FrameCounter(this)
        windows.taskListener = counter::follow
        windows.start()
        Probe(this, windows).start()
        thread(name = "host-connection") {
            val users = getSystemService(UserManager::class.java)
            while (!users.isUserUnlocked) Thread.sleep(UNLOCK_POLL_MS)
            val store = AppStore(this)
            val sharing = NetworkSharing()
            HostConnection(RequestHandler(this, windows, store, counter, sharing), windows, store, sharing).run()
        }
    }

    private companion object {
        const val UNLOCK_POLL_MS = 200L
    }
}
