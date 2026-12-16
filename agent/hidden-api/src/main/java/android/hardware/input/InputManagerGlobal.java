package android.hardware.input;

import android.view.InputEvent;

public final class InputManagerGlobal {
    public static InputManagerGlobal getInstance() {
        throw new UnsupportedOperationException();
    }

    public void setKeyboardLayoutOverrideForInputDevice(InputDeviceIdentifier device, String descriptor) {
    }

    public boolean injectInputEvent(InputEvent event, int mode) {
        throw new UnsupportedOperationException();
    }
}
