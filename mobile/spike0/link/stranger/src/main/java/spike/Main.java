package spike;
import android.app.Activity; import android.database.Cursor; import android.net.Uri; import android.os.Bundle; import android.util.Log;
public class Main extends Activity {
    protected void onCreate(Bundle b) {
        super.onCreate(b);
        boolean noQueries = getIntent().getBooleanExtra("noq", false);
        try (Cursor c = getContentResolver().query(Uri.parse("content://io.github.from104.glasslet.spike.todo.due/due"), null, null, null, null)) {
            if (c == null) { Log.i("spike", "stranger: provider not found (null cursor)"); }
            else { c.moveToFirst(); Log.i("spike", "stranger: read OK rows=" + c.getCount() + " first=" + c.getString(1)); }
        } catch (SecurityException e) {
            Log.i("spike", "stranger: SecurityException " + e.getMessage());
        } catch (Exception e) {
            Log.i("spike", "stranger: " + e);
        }
        finish();
    }
}
