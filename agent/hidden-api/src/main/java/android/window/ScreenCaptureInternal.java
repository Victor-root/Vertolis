package android.window;

import android.graphics.Bitmap;

import java.util.function.ObjIntConsumer;

public final class ScreenCaptureInternal {
    public static class CaptureArgs {
    }

    public static class ScreenCaptureListener {
        public ScreenCaptureListener(ObjIntConsumer<ScreenshotHardwareBuffer> consumer) {
        }
    }

    public static class ScreenshotHardwareBuffer {
        public Bitmap asBitmap() {
            throw new UnsupportedOperationException();
        }

        public void close() {
        }
    }
}
