package android.window;

public final class DisplayAreaInfo {
    public final WindowContainerToken token;
    public final int displayId;

    private DisplayAreaInfo() {
        token = null;
        displayId = 0;
    }
}
