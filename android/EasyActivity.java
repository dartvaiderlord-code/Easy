package org.easy.lan;

import android.app.NativeActivity;
import android.content.Intent;
import android.content.ClipData;
import android.database.Cursor;
import android.net.Uri;
import android.provider.OpenableColumns;
import org.json.JSONArray;
import org.json.JSONObject;
import java.io.*;
import java.util.ArrayList;
import java.util.UUID;

// Minimal platform adapter. All chat, networking and UI live in Rust.
public final class EasyActivity extends NativeActivity {
    private static final int PICK = 6001, EXPORT = 6002;
    private static final long MAX = 64L * 1024 * 1024 * 1024;
    private String token, source;
    private boolean busy;
    static volatile boolean visible;
    @Override protected void onStart() { super.onStart(); visible = true; }
    @Override protected void onStop() { visible = false; super.onStop(); }
    @Override protected void onDestroy() { stopService(new Intent(this, EasyService.class)); super.onDestroy(); }
    public void easyBackground(String enabled) {
        runOnUiThread(() -> {
            Intent service = new Intent(this, EasyService.class);
            if (!"1".equals(enabled)) { stopService(service); return; }
            try {
                if (android.os.Build.VERSION.SDK_INT >= 33 && checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS) != android.content.pm.PackageManager.PERMISSION_GRANTED) {
                    requestPermissions(new String[]{android.Manifest.permission.POST_NOTIFICATIONS}, 6003);
                }
                if (android.os.Build.VERSION.SDK_INT >= 26) startForegroundService(service); else startService(service);
            } catch (Exception e) { android.util.Log.e("Easy", "Background start failed", e); }
        });
    }

    public void easyPick(String request) {
        runOnUiThread(() -> {
            if (busy) { finishResult(request, null, "Another file operation is active"); return; }
            token = request; busy = true;
            try {
                Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
                intent.addCategory(Intent.CATEGORY_OPENABLE);
                intent.setType("*/*");
                intent.putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true);
                intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
                startActivityForResult(intent, PICK);
            } catch (Exception e) { end(request, null, e.toString()); }
        });
    }
    public void easyExport(String request, String path, String name) {
        runOnUiThread(() -> {
            if (busy) { finishResult(request, null, "Another file operation is active"); return; }
            token = request; source = path; busy = true;
            try {
                Intent intent = new Intent(Intent.ACTION_CREATE_DOCUMENT);
                intent.addCategory(Intent.CATEGORY_OPENABLE);
                intent.setType("application/octet-stream");
                intent.putExtra(Intent.EXTRA_TITLE, name);
                intent.addFlags(Intent.FLAG_GRANT_WRITE_URI_PERMISSION);
                startActivityForResult(intent, EXPORT);
            } catch (Exception e) { end(request, null, e.toString()); }
        });
    }

    @Override protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        if ((requestCode != PICK && requestCode != EXPORT) || token == null) return;
        final String request = token, path = source;
        if (resultCode != RESULT_OK || data == null) { end(request, new JSONArray(), null); return; }
        final ArrayList<Uri> uris = new ArrayList<>();
        ClipData clips = data.getClipData();
        if (clips != null) {
            for (int i = 0; i < clips.getItemCount() && i < 32; ++i) {
                Uri u = clips.getItemAt(i).getUri(); if (u != null) uris.add(u);
            }
        } else if (data.getData() != null) { uris.add(data.getData()); }
        new Thread(() -> {
            JSONArray files = new JSONArray();
            ArrayList<File> created = new ArrayList<>();
            try {
                if (requestCode == PICK) {
                    for (Uri uri : uris) {
                        String name = fileName(uri);
                        File folder = new File(new File(getFilesDir(), "imports"), UUID.randomUUID().toString());
                        if (!folder.mkdirs()) throw new IOException("Cannot create import folder");
                        File dest = new File(folder, name);
                        created.add(dest);
                        try (InputStream in = getContentResolver().openInputStream(uri);
                             OutputStream out = new FileOutputStream(dest)) { copy(in, out); }
                        files.put(dest.getAbsolutePath());
                    }
                } else {
                    if (uris.isEmpty()) throw new IOException("No destination selected");
                    File file = new File(path);
                    if (!file.isFile()) throw new IOException("Source file is missing");
                    try (InputStream in = new FileInputStream(file);
                         OutputStream out = getContentResolver().openOutputStream(uris.get(0), "w")) { copy(in, out); }
                    files.put("exported");
                }
                end(request, files, null);
            } catch (Exception e) {
                for (File f : created) { f.delete(); f.getParentFile().delete(); }
                end(request, null, e.toString());
            }
        }, "Easy-storage").start();
    }
    private String fileName(Uri uri) {
        String name = null;
        try (Cursor c = getContentResolver().query(uri, new String[]{OpenableColumns.DISPLAY_NAME}, null, null, null)) {
            if (c != null && c.moveToFirst()) name = c.getString(0);
        } catch (Exception ignored) {}
        if (name == null || name.trim().isEmpty()) name = "file";
        StringBuilder safe = new StringBuilder();
        for (int i = 0; i < name.length();) {
            int cp = name.codePointAt(i); i += Character.charCount(cp);
            if (Character.isISOControl(cp) || "/\\:*?\"<>|".indexOf(cp) >= 0) cp = '_';
            safe.appendCodePoint(cp);
            if (safe.toString().getBytes(java.nio.charset.StandardCharsets.UTF_8).length > 160) { safe.setLength(safe.length() - Character.charCount(cp)); break; }
        }
        String result = safe.toString().trim();
        while (result.endsWith(".")) result = result.substring(0, result.length() - 1).trim();
        return result.isEmpty() ? "file" : result;
    }
    private static void copy(InputStream in, OutputStream out) throws IOException {
        if (in == null || out == null) throw new IOException("Unable to open document");
        byte[] buffer = new byte[256 * 1024];
        long total = 0;
        for (int n; (n = in.read(buffer)) != -1;) {
            total += n;
            if (total > MAX) throw new IOException("File exceeds 64 GiB");
            out.write(buffer, 0, n);
        }
        out.flush();
    }
    private void end(String request, JSONArray files, String error) {
        finishResult(request, files, error);
        runOnUiThread(() -> { if (request.equals(token)) { token = null; source = null; busy = false; } });
    }
    private void finishResult(String request, JSONArray files, String error) {
        try {
            // Request IDs are generated by Rust; validate before forming a path.
            if (!request.matches("[0-9a-f-]{36}")) return;
            JSONObject result = new JSONObject();
            result.put("paths", files == null ? new JSONArray() : files);
            if (error != null) result.put("error", error);
            File dir = new File(getFilesDir(), "saf-results");
            if (!dir.exists() && !dir.mkdirs()) throw new IOException("Cannot create result directory");
            File tmp = new File(dir, request + ".tmp"), dest = new File(dir, request + ".json");
            try (FileOutputStream stream = new FileOutputStream(tmp)) {
                stream.write(result.toString().getBytes(java.nio.charset.StandardCharsets.UTF_8));
            }
            if (!tmp.renameTo(dest)) throw new IOException("Cannot publish result");
        } catch (Exception e) { android.util.Log.e("Easy", "Storage callback failed", e); }
    }
}
