package android.debug;

import android.os.IBinder;

public interface IAdbManager {
    void denyDebugging();

    void clearDebuggingKeys();

    abstract class Stub {
        public static IAdbManager asInterface(IBinder binder) {
            throw new UnsupportedOperationException();
        }
    }
}
