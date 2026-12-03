package spike;
import android.app.*; import android.os.Bundle; import android.util.Log;
public class Main extends Activity {
    protected void onCreate(Bundle b) {
        super.onCreate(b);
        Log.i("spike", "todo: canScheduleExactAlarms=" + getSystemService(AlarmManager.class).canScheduleExactAlarms());
        finish();
    }
}
