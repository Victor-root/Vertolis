package android.window;

import android.os.IBinder;

public class WindowOrganizer {
    public void applyTransaction(WindowContainerTransaction transaction) {
    }

    public int applySyncTransaction(
            WindowContainerTransaction transaction, WindowContainerTransactionCallback callback) {
        throw new UnsupportedOperationException();
    }

    public IBinder startNewTransition(int type, WindowContainerTransaction transaction) {
        throw new UnsupportedOperationException();
    }
}
