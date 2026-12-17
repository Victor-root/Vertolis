package android.window;

public class WindowOrganizer {
    public void applyTransaction(WindowContainerTransaction transaction) {
    }

    public int applySyncTransaction(
            WindowContainerTransaction transaction, WindowContainerTransactionCallback callback) {
        throw new UnsupportedOperationException();
    }
}
