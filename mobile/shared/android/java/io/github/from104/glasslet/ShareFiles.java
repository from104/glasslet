package io.github.from104.glasslet;

import android.content.ContentProvider;
import android.content.ContentValues;
import android.database.Cursor;
import android.database.MatrixCursor;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import android.provider.OpenableColumns;

import java.io.File;
import java.io.FileNotFoundException;

/**
 * The files a share hands to another app (a memo as a .md file,
 * Helper.shareFile): read-only, only what is in cache/share/, and only to
 * the app the share named (grantUriPermissions, never exported). A small
 * FileProvider without AndroidX.
 */
public class ShareFiles extends ContentProvider {
    @Override
    public boolean onCreate() {
        return true;
    }

    /**
     * The file a uri names, or null when it is not one of ours. A uri is
     * /KEY/NAME: KEY is a random folder per share (Helper.shareFile), so an
     * app given one share's uri cannot read a later share of the same name.
     */
    private File file(Uri uri) {
        java.util.List<String> p = uri.getPathSegments();
        if (p.size() != 2) return null;
        String key = p.get(0), name = p.get(1);
        if (!key.matches("[0-9a-f]{32}")) return null;
        if (name.isEmpty() || name.contains("/") || name.startsWith(".")) return null;
        File dir = new File(new File(getContext().getCacheDir(), "share"), key);
        File f = new File(dir, name);
        return f.isFile() ? f : null;
    }

    @Override
    public ParcelFileDescriptor openFile(Uri uri, String mode) throws FileNotFoundException {
        if (!"r".equals(mode)) throw new FileNotFoundException("read only");
        File f = file(uri);
        if (f == null) throw new FileNotFoundException(String.valueOf(uri));
        return ParcelFileDescriptor.open(f, ParcelFileDescriptor.MODE_READ_ONLY);
    }

    @Override
    public Cursor query(Uri uri, String[] projection, String selection, String[] args, String sort) {
        File f = file(uri);
        if (f == null) return null;
        String[] cols = projection != null ? projection : new String[] {OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE};
        MatrixCursor c = new MatrixCursor(cols, 1);
        Object[] row = new Object[cols.length];
        for (int i = 0; i < cols.length; i++) {
            if (OpenableColumns.DISPLAY_NAME.equals(cols[i])) row[i] = f.getName();
            else if (OpenableColumns.SIZE.equals(cols[i])) row[i] = f.length();
        }
        c.addRow(row);
        return c;
    }

    @Override
    public String getType(Uri uri) {
        return "text/markdown";
    }

    @Override
    public Uri insert(Uri uri, ContentValues values) {
        throw new UnsupportedOperationException();
    }

    @Override
    public int delete(Uri uri, String selection, String[] args) {
        throw new UnsupportedOperationException();
    }

    @Override
    public int update(Uri uri, ContentValues values, String selection, String[] args) {
        throw new UnsupportedOperationException();
    }
}
