package android.app;

public interface IActivityTaskManager {
    void registerTaskStackListener(ITaskStackListener listener);

    boolean removeTask(int taskId);
}
