package android.window;

import android.view.SurfaceControl;

public abstract class WindowContainerTransactionCallback {
    public abstract void onTransactionReady(int id, SurfaceControl.Transaction transaction);
}
