package android.app;

public abstract class TaskStackListener implements ITaskStackListener {
    public void onTaskStackChanged() {
    }

    public void onTaskMovedToFront(ActivityManager.RunningTaskInfo task) {
    }

    public void onTaskRemoved(int taskId) {
    }
}
