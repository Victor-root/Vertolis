package android.view;

import android.window.ScreenCaptureInternal;

public interface IWindowManager {
    void setForcedDisplaySize(int displayId, int width, int height);

    void clearForcedDisplaySize(int displayId);

    void setForcedDisplayDensityForUser(int displayId, int density, int userId);

    void captureDisplay(
            int displayId,
            ScreenCaptureInternal.CaptureArgs captureArgs,
            ScreenCaptureInternal.ScreenCaptureListener listener);
}
