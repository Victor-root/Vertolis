package android.hardware.display;

public abstract class DisplayManagerInternal {
    public abstract void setDisplayOffsets(int displayId, int x, int y);

    public abstract void setDisplayScalingDisabled(int displayId, boolean disabled);
}
