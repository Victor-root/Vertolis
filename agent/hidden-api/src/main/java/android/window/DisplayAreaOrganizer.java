package android.window;

import android.view.SurfaceControl;

import java.util.List;
import java.util.concurrent.Executor;

public class DisplayAreaOrganizer extends WindowOrganizer {
    public DisplayAreaOrganizer(Executor executor) {
    }

    public List<DisplayAreaAppearedInfo> registerOrganizer(int displayAreaFeature) {
        throw new UnsupportedOperationException();
    }

    public void onDisplayAreaAppeared(DisplayAreaInfo area, SurfaceControl leash) {
    }

    public void onDisplayAreaVanished(DisplayAreaInfo area) {
    }
}
