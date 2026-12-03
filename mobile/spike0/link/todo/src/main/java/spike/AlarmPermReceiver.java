package spike;
import android.app.AlarmManager; import android.content.*; import android.util.Log;
public class AlarmPermReceiver extends BroadcastReceiver {
    public void onReceive(Context c, Intent i) {
        Log.i("spike", "todo: exact-alarm permission changed, can=" + c.getSystemService(AlarmManager.class).canScheduleExactAlarms());
    }
}
