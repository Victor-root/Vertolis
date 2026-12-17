package android.view;

public interface IWindowManager {
    void setForcedDisplaySize(int displayId, int width, int height);

    void clearForcedDisplaySize(int displayId);

    void setForcedDisplayDensityForUser(int displayId, int density, int userId);
}
