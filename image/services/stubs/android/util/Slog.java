package android.util;

/** What the classes of src use of the one in Android, to compile them. */
public final class Slog {
    public static int w(String tag, String message) {
        throw new UnsupportedOperationException();
    }

    public static int w(String tag, String message, Throwable error) {
        throw new UnsupportedOperationException();
    }
}
