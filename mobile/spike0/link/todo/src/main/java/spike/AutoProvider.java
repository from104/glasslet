package spike;
import android.content.*; import android.database.Cursor; import android.net.Uri; import android.util.Log;
public class AutoProvider extends ContentProvider {
    // Spike only: the real key is random, in noBackupFilesDir (§9).
    static final String KEY = "spike-key-123";
    public boolean onCreate() { return true; }
    public Cursor query(Uri u, String[] p, String s, String[] a, String o) {
        if (!KEY.equals(u.getQueryParameter("key"))) { Log.w("spike", "auto: refused, no/bad key"); return null; }
        return Rows.due();
    }
    public String getType(Uri u) { return null; }
    public Uri insert(Uri u, ContentValues v) { return null; }
    public int delete(Uri u, String s, String[] a) { return 0; }
    public int update(Uri u, ContentValues v, String s, String[] a) { return 0; }
}
