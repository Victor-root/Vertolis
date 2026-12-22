package com.android.server.pm;

import android.os.incremental.IncrementalManager;
import android.util.Pair;
import android.util.Slog;
import com.android.internal.content.NativeLibraryHelper;
import com.android.server.pm.parsing.pkg.AndroidPackageUtils;
import com.android.server.pm.pkg.AndroidPackage;
import java.io.File;
import java.io.IOException;

/**
 * Unpacks the libraries of ARM apps when they are installed. Most apps now leave them in their package,
 * where React Native only looks for those of the first processor of the device: here a PC, for which these
 * apps have none. It also looks in the folder where Android unpacks them.
 */
public final class ArmLibraries {

    private static final String TAG = "ArmLibraries";
    private static final String ARM = "arm64-v8a";

    private ArmLibraries() {}

    /** Called by the package manager once it knows the processor of a package and where its libraries go. */
    public static void unpack(
            AndroidPackage pkg, Pair<PackageAbiHelper.Abis, PackageAbiHelper.NativeLibraryPaths> found) {
        if (!ARM.equals(found.first.primary) || pkg.isExtractNativeLibrariesRequested()) {
            return;
        }
        PackageAbiHelper.NativeLibraryPaths paths = found.second;
        try (NativeLibraryHelper.Handle handle = NativeLibraryHelper.Handle.create(
                AndroidPackageUtils.getAllCodePaths(pkg),
                pkg.isMultiArch(),
                /* extractNativeLibs= */ true,
                pkg.isDebuggable(),
                /* pageSizeCompatDisabled= */ false)) {
            int result = NativeLibraryHelper.copyNativeBinariesForSupportedAbi(
                    handle,
                    new File(paths.nativeLibraryRootDir),
                    new String[] {ARM},
                    paths.nativeLibraryRootRequiresIsa,
                    IncrementalManager.isIncrementalPath(pkg.getPath()));
            if (result < 0) {
                Slog.w(TAG, "the libraries of " + pkg.getPackageName() + " stay in it: " + result);
            }
        } catch (IOException e) {
            Slog.w(TAG, "the libraries of " + pkg.getPackageName() + " stay in it", e);
        }
    }
}
