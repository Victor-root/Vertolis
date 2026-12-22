package com.android.server.pm;

/** What the classes of src use of the one in Android, to compile them. */
interface PackageAbiHelper {
    final class Abis {
        public final String primary;

        Abis() {
            throw new UnsupportedOperationException();
        }
    }

    final class NativeLibraryPaths {
        public final String nativeLibraryRootDir;
        public final boolean nativeLibraryRootRequiresIsa;

        NativeLibraryPaths() {
            throw new UnsupportedOperationException();
        }
    }
}
