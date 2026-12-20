package com.android.server.pm.pkg;

/** What the class above uses of the one in Android, to compile it. */
public interface AndroidPackage {
    android.os.Bundle getMetaData();

    android.content.pm.SigningDetails getSigningDetails();
}
