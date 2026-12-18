package android.window;

public final class BackNavigationInfo {
    public static final int TYPE_RETURN_TO_HOME = 1;

    public int getType() {
        throw new UnsupportedOperationException();
    }

    public void onBackNavigationFinished(boolean triggerBack) {
        throw new UnsupportedOperationException();
    }
}
