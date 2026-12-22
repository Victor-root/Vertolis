package android.app.compat;

import android.os.UserHandle;
import java.util.Map;
import java.util.Set;

public final class CompatChanges {
    public static boolean isChangeEnabled(long change, String packageName, UserHandle user) {
        throw new UnsupportedOperationException();
    }

    public static void putPackageOverrides(String packageName, Map<Long, PackageOverride> overrides) {
        throw new UnsupportedOperationException();
    }

    public static void removePackageOverrides(String packageName, Set<Long> changes) {
        throw new UnsupportedOperationException();
    }
}
