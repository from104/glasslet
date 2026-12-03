package spike;
import android.database.MatrixCursor;
final class Rows {
    static MatrixCursor due() {
        MatrixCursor c = new MatrixCursor(new String[] {"id", "title", "due"});
        c.addRow(new Object[] {"t1", "Spike task", "2026-12-04"});
        return c;
    }
}
