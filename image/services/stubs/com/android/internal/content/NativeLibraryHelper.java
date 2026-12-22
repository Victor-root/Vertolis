package com.android.internal.content;

/** What the classes of src use of the one in Android, to compile them. */
public class NativeLibraryHelper {
    public static int copyNativeBinariesForSupportedAbi(
            Handle handle, java.io.File root, String[] abis, boolean useIsaSubdir, boolean isIncremental)
            throws java.io.IOException {
        throw new UnsupportedOperationException();
    }

    public static class Handle implements java.io.Closeable {
        public static Handle create(
                java.util.List<String> paths,
                boolean multiArch,
                boolean extractNativeLibs,
                boolean debuggable,
                boolean pageSizeCompatDisabled)
                throws java.io.IOException {
            throw new UnsupportedOperationException();
        }

        @Override
        public void close() {
            throw new UnsupportedOperationException();
        }
    }
}
