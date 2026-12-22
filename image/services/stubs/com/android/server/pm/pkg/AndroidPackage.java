package com.android.server.pm.pkg;

/** What the classes of src use of the one in Android, to compile them. */
public interface AndroidPackage {
    android.os.Bundle getMetaData();

    String getPackageName();

    String getPath();

    android.content.pm.SigningDetails getSigningDetails();

    boolean isDebuggable();

    boolean isExtractNativeLibrariesRequested();

    boolean isMultiArch();
}
