package com.android.server.pm;

import android.content.pm.PackageInfo;
import android.content.pm.Signature;
import android.content.pm.SigningDetails;
import android.content.pm.SigningInfo;
import android.os.Bundle;
import com.android.server.pm.pkg.AndroidPackage;
import com.android.server.pm.pkg.PackageState;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.util.Arrays;
import java.util.HexFormat;
import java.util.Set;

/**
 * Lets microG pass for the services of Google, which apps only accept with the signature of Google. Only
 * the packages of microG signed with its own key may do it, with the signature that they carry.
 */
public final class MicroGSignature {

    private static final Set<String> PACKAGES = Set.of("com.google.android.gms", "com.android.vending");
    /** SHA-256 of the certificate that microG signs its releases with. */
    private static final byte[] MICROG = HexFormat.of().parseHex(
            "9bd06727e62796c0130eb6dab39b73157451582cbd138e86c468acc395d14165");
    private static final String FAKE_SIGNATURE = "fake-signature";
    private static final int SIGNING_BLOCK_V3 = 3;

    private MicroGSignature() {}

    /** Called by the package manager on each description of a package that it gives out. */
    public static void apply(PackageInfo info, PackageState state) {
        if ((info.signatures == null && info.signingInfo == null) || !PACKAGES.contains(info.packageName)) {
            return;
        }
        AndroidPackage pkg = state.getAndroidPackage();
        if (pkg == null || !isMicroG(pkg.getSigningDetails())) {
            return;
        }
        Bundle metaData = pkg.getMetaData();
        String fake = metaData == null ? null : metaData.getString(FAKE_SIGNATURE);
        if (fake == null) {
            return;
        }
        Signature[] signatures = {new Signature(fake)};
        if (info.signatures != null) {
            info.signatures = signatures;
        }
        if (info.signingInfo != null) {
            info.signingInfo = new SigningInfo(new SigningDetails(signatures, SIGNING_BLOCK_V3));
        }
    }

    private static boolean isMicroG(SigningDetails details) {
        Signature[] signatures = details == null ? null : details.getSignatures();
        if (signatures == null || signatures.length != 1) {
            return false;
        }
        try {
            byte[] digest = MessageDigest.getInstance("SHA-256").digest(signatures[0].toByteArray());
            return Arrays.equals(digest, MICROG);
        } catch (NoSuchAlgorithmException e) {
            return false;
        }
    }
}
