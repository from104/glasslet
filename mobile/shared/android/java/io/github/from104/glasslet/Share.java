package io.github.from104.glasslet;

import android.app.Activity;
import android.content.Intent;
import android.database.Cursor;
import android.net.Uri;
import android.os.Bundle;
import android.provider.OpenableColumns;
import android.widget.Toast;

import org.json.JSONObject;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.nio.ByteBuffer;
import java.nio.charset.CodingErrorAction;
import java.nio.charset.StandardCharsets;
import java.util.concurrent.atomic.AtomicInteger;

/**
 * Text handed to Memo or Todo (docs/MEMO-SHARE-PLAN.md): the share sheet's
 * "Memo" / "Todo" (ACTION_SEND: text, or a text file) and the
 * text-selection menu (ACTION_PROCESS_TEXT). It leaves one command in the
 * app's inbox (glasslet_shell::instance), which the app reads and turns
 * into a memo (glasslet_memo_core::share) or a task
 * (glasslet_todo_core::share); the rules live there. A note, not the
 * intent: the singleTask activity keeps its first intent, so a share must
 * not ride on it (ReminderOpen).
 *
 * The activity's meta-data names the app: "glasslet.share.app" ("memo",
 * the default, or "todo") and "glasslet.share.inbox" (under files/;
 * "memo/inbox" by default).
 */
public class Share extends Activity {
    /** glasslet_memo_core::share::MAX_BYTES. */
    private static final int MAX_BYTES = 1 << 20;
    private static final AtomicInteger SEQ = new AtomicInteger();
    /** "memo" or "todo" (meta-data). */
    private String app = "memo";
    private String inbox = "memo/inbox";

    @Override
    protected void onCreate(Bundle b) {
        super.onCreate(b);
        try {
            Bundle m = getPackageManager().getActivityInfo(getComponentName(), android.content.pm.PackageManager.GET_META_DATA).metaData;
            if (m != null) {
                app = m.getString("glasslet.share.app", app);
                inbox = m.getString("glasslet.share.inbox", inbox);
            }
        } catch (Exception ignored) {
        }
        Intent i = getIntent();
        boolean selection = Intent.ACTION_PROCESS_TEXT.equals(i.getAction());
        boolean many = Intent.ACTION_SEND_MULTIPLE.equals(i.getAction());
        // Off the UI thread: a shared file may come from a slow provider.
        new Thread(() -> {
            String say;
            boolean open = false;
            try {
                JSONObject cmd = selection ? selected(i) : many ? null : sent(i);
                if (many) {
                    // Each file its own memo; a refused one says why in the app.
                    java.util.List<JSONObject> all = sentMany(i);
                    for (JSONObject c : all) leave(c);
                    say = all.isEmpty() ? say("nothing") : null;
                    open = !all.isEmpty();
                } else if (cmd == null) {
                    say = say("nothing");
                } else if (cmd.has("why")) {
                    say = korean() ? korean(cmd.getString("why")) : cmd.getString("why");
                } else {
                    leave(cmd);
                    // The reader stays in their app; the memo is made when Memo runs.
                    say = selection ? say("sent") : null;
                    open = !selection;
                }
            } catch (Throwable e) {
                say = say("failed");
            }
            String text = say;
            boolean start = open;
            runOnUiThread(() -> {
                if (text != null) Toast.makeText(this, text, Toast.LENGTH_SHORT).show();
                if (start) {
                    Intent app = getPackageManager().getLaunchIntentForPackage(getPackageName());
                    if (app != null) {
                        app.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_RESET_TASK_IF_NEEDED);
                        startActivity(app);
                    }
                }
                finish();
            });
        }).start();
    }

    /** What the receiver says itself, for this app. */
    private String say(String what) {
        boolean ko = korean();
        boolean todo = "todo".equals(app);
        switch (what) {
            case "nothing":
                if (todo) return ko ? "할 일에 넣을 내용이 없습니다." : "There was nothing to put in a task.";
                return ko ? "메모에 넣을 내용이 없습니다." : "There was nothing to put in a memo.";
            case "sent":
                if (todo) return ko ? "할 일로 보냈습니다." : "Sent to Todo.";
                return ko ? "메모로 보냈습니다." : "Sent to Memo.";
            default:
                if (todo) return ko ? "할 일로 보내지 못했습니다." : "Could not send this to Todo.";
                return ko ? "메모로 보내지 못했습니다." : "Could not send this to Memo.";
        }
    }

    /** strings.tsv's Korean for a refusal said here. */
    private static String korean(String why) {
        switch (why) {
            case "Only text up to 1 MB can be taken.": return "1MB 이하의 글만 받을 수 있습니다.";
            case "Only text and Markdown files can be taken.": return "글과 마크다운 파일만 받을 수 있습니다.";
            case "That file could not be read.": return "그 파일을 읽을 수 없었습니다.";
            default: return why;
        }
    }

    private boolean korean() {
        return "ko".equals(getResources().getConfiguration().getLocales().get(0).getLanguage());
    }

    /** A memo of this text, or why not (checked again by the app). */
    private static JSONObject newMemo(String title, String text) throws Exception {
        if (text.trim().isEmpty() && (title == null || title.trim().isEmpty())) return null;
        if (text.indexOf('\0') >= 0) return refused("Only text and Markdown files can be taken.");
        if (text.getBytes(StandardCharsets.UTF_8).length > MAX_BYTES) return refused("Only text up to 1 MB can be taken.");
        JSONObject o = new JSONObject();
        o.put("v", 1);
        o.put("cmd", "new");
        if (title != null) o.put("title", title);
        o.put("text", text);
        return o;
    }

    private static JSONObject refused(String why) throws Exception {
        JSONObject o = new JSONObject();
        o.put("v", 1);
        o.put("cmd", "refused");
        // glasslet_memo_core::share::Refused::message.
        o.put("why", why);
        return o;
    }

    private static JSONObject selected(Intent i) throws Exception {
        CharSequence t = i.getCharSequenceExtra(Intent.EXTRA_PROCESS_TEXT);
        return t == null ? null : newMemo(null, t.toString());
    }

    /** glasslet_memo_core::share::MAX_FILES. */
    private static final int MAX_FILES = 10;

    /**
     * ACTION_SEND_MULTIPLE: one command per file (Android copies the
     * EXTRA_STREAM list into the clip and grants it), the first
     * MAX_FILES, then a note that the rest were left.
     */
    private java.util.List<JSONObject> sentMany(Intent i) throws Exception {
        java.util.List<JSONObject> out = new java.util.ArrayList<>();
        // The files, from the clip (Android copies EXTRA_STREAM there),
        // else from the extras themselves.
        java.util.List<Object> items = new java.util.ArrayList<>();
        android.content.ClipData clip = i.getClipData();
        if (clip != null) {
            for (int k = 0; k < clip.getItemCount(); k++) {
                android.content.ClipData.Item item = clip.getItemAt(k);
                if (item.getUri() != null) items.add(item.getUri());
                else if (item.getText() != null) items.add(item.getText().toString());
            }
        }
        if (items.isEmpty()) {
            // Before Android 13 the system always copies the files to the clip.
            if (android.os.Build.VERSION.SDK_INT >= 33) {
                java.util.ArrayList<Uri> uris = i.getParcelableArrayListExtra(Intent.EXTRA_STREAM, Uri.class);
                if (uris != null) items.addAll(uris);
            }
            java.util.ArrayList<CharSequence> texts = i.getCharSequenceArrayListExtra(Intent.EXTRA_TEXT);
            if (texts != null) for (CharSequence t : texts) items.add(t.toString());
        }
        int n = items.size();
        for (int k = 0; k < n && k < MAX_FILES; k++) {
            Object it = items.get(k);
            JSONObject c;
            // One file that cannot be read does not stop the others.
            try {
                c = it instanceof Uri ? fromUri((Uri) it, null) : newMemo(null, (String) it);
            } catch (java.io.IOException | SecurityException e) {
                c = refused("That file could not be read.");
            }
            if (c != null) out.add(c);
        }
        if (n > MAX_FILES) out.add(refused("Only the first 10 files were taken."));
        return out;
    }

    private JSONObject sent(Intent i) throws Exception {
        CharSequence text = i.getCharSequenceExtra(Intent.EXTRA_TEXT);
        String subject = i.getStringExtra(Intent.EXTRA_SUBJECT);
        // A file first (some apps add a line of text to it). Android copies
        // EXTRA_STREAM into the clip (and grants it) on start.
        Uri uri = i.getClipData() != null && i.getClipData().getItemCount() > 0 ? i.getClipData().getItemAt(0).getUri() : null;
        if (uri == null) return newMemo(subject, text == null ? "" : text.toString());
        return fromUri(uri, subject);
    }

    /** A memo of a shared file's text, or why not. */
    private JSONObject fromUri(Uri uri, String subject) throws Exception {
        // Only what another app offers: never a file: path into this app.
        if (!"content".equals(uri.getScheme())) return refused("Only text and Markdown files can be taken.");
        byte[] bytes;
        try (InputStream in = getContentResolver().openInputStream(uri)) {
            if (in == null) return refused("Only text and Markdown files can be taken.");
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            byte[] buf = new byte[16384];
            int n;
            while ((n = in.read(buf)) != -1) {
                out.write(buf, 0, n);
                if (out.size() > MAX_BYTES) return refused("Only text up to 1 MB can be taken.");
            }
            bytes = out.toByteArray();
        }
        String body;
        try {
            body = StandardCharsets.UTF_8.newDecoder()
                    .onMalformedInput(CodingErrorAction.REPORT)
                    .onUnmappableCharacter(CodingErrorAction.REPORT)
                    .decode(ByteBuffer.wrap(bytes)).toString();
        } catch (Exception e) {
            return refused("Only text and Markdown files can be taken.");
        }
        JSONObject o = newMemo(subject, body);
        String name = displayName(uri);
        if (o != null && name != null && !o.has("why")) o.put("name", name);
        return o;
    }

    private String displayName(Uri uri) {
        try (Cursor c = getContentResolver().query(uri, new String[] {OpenableColumns.DISPLAY_NAME}, null, null, null)) {
            if (c != null && c.moveToFirst()) return c.getString(0);
        } catch (Exception ignored) {
        }
        return uri.getLastPathSegment();
    }

    /** One inbox file, written whole then renamed (names sort by time). */
    private void leave(JSONObject cmd) throws Exception {
        File dir = new File(getFilesDir(), inbox);
        if (!dir.mkdirs() && !dir.isDirectory()) throw new Exception("no inbox");
        long ns = System.currentTimeMillis() * 1_000_000L + Math.floorMod(System.nanoTime(), 1_000_000L);
        String name = String.format(java.util.Locale.ROOT, "%020d-share-%d", ns, SEQ.getAndIncrement());
        File tmp = new File(dir, name + ".tmp");
        try (FileOutputStream out = new FileOutputStream(tmp)) {
            out.write(cmd.toString().getBytes(StandardCharsets.UTF_8));
            out.getFD().sync();
        }
        if (!tmp.renameTo(new File(dir, name + ".json"))) throw new Exception("rename");
    }
}
