package android.app;

public interface IActivityTaskManager {
    void registerTaskStackListener(ITaskStackListener listener);

    boolean removeTask(int taskId);

    void focusTopTask(int displayId);

    android.window.BackNavigationInfo startBackNavigation(
            android.os.RemoteCallback navigationObserver, android.window.BackAnimationAdapter adapter);
}
