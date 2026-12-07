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
    private android.media.MediaRecorder recorder;
    private android.app.AlertDialog recordingDialog;
    private String recordToken;
    private File recordFile;
    static volatile boolean visible;
    @Override protected void onStart() { super.onStart(); visible = true; }
    @Override protected void onStop() { visible = false; super.onStop(); }
    @Override protected void onDestroy() {
        if (recorder != null || recordToken != null) finishVoice(false);
        stopService(new Intent(this, EasyService.class)); super.onDestroy();
    }
    // Real inline EditText on top of NativeActivity's rendering surface.
    private android.widget.EditText composer;
    private android.widget.FrameLayout composerLayer;
    private String composerKey="";
    private volatile String composerSnapshot="";
    private volatile String composerSnapshotKey="";
    private volatile boolean composerSend=false;
    private volatile int visibleBottom=0;
    private int[] composerRect={0,0,0,0};
    private boolean composerDark=true;
    private boolean composerVisible=false;
    private android.view.View surfaceRoot;
    private void updateComposerGeometry() {
        if(composerLayer==null||surfaceRoot==null)return;
        int[] root=new int[2],overlay=new int[2];
        surfaceRoot.getLocationOnScreen(root);composerLayer.getLocationOnScreen(overlay);
        android.graphics.Rect visible=new android.graphics.Rect();
        surfaceRoot.getWindowVisibleDisplayFrame(visible);
        visibleBottom=Math.max(0,visible.bottom-root[1]);
        if(composer==null||!composerVisible)return;
        int x=root[0]-overlay[0]+composerRect[0],y=root[1]-overlay[1]+composerRect[1];
        int h=Math.max(1,composerRect[3]),w=Math.max(1,composerRect[2]);
        y=Math.min(y,visible.bottom-overlay[1]-h-6);
        android.widget.FrameLayout.LayoutParams lp=new android.widget.FrameLayout.LayoutParams(w,h);
        lp.leftMargin=x;lp.topMargin=Math.max(0,y);
        android.view.ViewGroup.LayoutParams current=composer.getLayoutParams();
        if(current instanceof android.widget.FrameLayout.LayoutParams){
            android.widget.FrameLayout.LayoutParams old=(android.widget.FrameLayout.LayoutParams)current;
            if(old.width==w&&old.height==h&&old.leftMargin==lp.leftMargin&&old.topMargin==lp.topMargin)return;
        }
        composer.setLayoutParams(lp);
    }
    private void ensureComposer() {
        if(composer!=null)return;
        android.widget.FrameLayout content=findViewById(android.R.id.content);
        surfaceRoot=content.getChildCount()>0?content.getChildAt(0):content;
        composerLayer=new android.widget.FrameLayout(this);
        composerLayer.setClickable(false);composerLayer.setFocusable(false);
        addContentView(composerLayer,new android.view.ViewGroup.LayoutParams(-1,-1));
        composer=new android.widget.EditText(this);
        composer.setSingleLine(true);composer.setTextSize(15);
        composer.setInputType(android.text.InputType.TYPE_CLASS_TEXT|android.text.InputType.TYPE_TEXT_FLAG_CAP_SENTENCES);
        composer.setImeOptions(android.view.inputmethod.EditorInfo.IME_ACTION_SEND|android.view.inputmethod.EditorInfo.IME_FLAG_NO_EXTRACT_UI);
        composer.setFilters(new android.text.InputFilter[]{new android.text.InputFilter.LengthFilter(16000)});
        composer.setHint("Сообщение");
        int pad=(int)(12*getResources().getDisplayMetrics().density);
        composer.setPadding(pad,0,pad,0);
        composer.setOnEditorActionListener((v,a,event)->{if(a==android.view.inputmethod.EditorInfo.IME_ACTION_SEND){composerSend=true;return true;}return false;});
        composer.addTextChangedListener(new android.text.TextWatcher(){
            public void beforeTextChanged(CharSequence s,int start,int count,int after){}
            public void onTextChanged(CharSequence s,int start,int before,int count){composerSnapshot=s.toString();}
            public void afterTextChanged(android.text.Editable e){}
        });
        composerLayer.addView(composer,new android.widget.FrameLayout.LayoutParams(1,1));
        composer.setVisibility(android.view.View.GONE);
        composerLayer.getViewTreeObserver().addOnGlobalLayoutListener(()->updateComposerGeometry());
        getWindow().setSoftInputMode(android.view.WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE|android.view.WindowManager.LayoutParams.SOFT_INPUT_STATE_ALWAYS_HIDDEN);
    }
    public void easyComposer(String key,String initial,String geometry,String dark) {
        runOnUiThread(()->{
            ensureComposer();
            if(key.isEmpty()){
                composerVisible=false;
                if(composer.hasFocus()){
                    ((android.view.inputmethod.InputMethodManager)getSystemService(INPUT_METHOD_SERVICE)).hideSoftInputFromWindow(composer.getWindowToken(),0);
                    composer.clearFocus();
                }
                composer.setVisibility(android.view.View.GONE);return;
            }
            if(!key.equals(composerKey)){
                composerKey=key;composerSnapshotKey=key;composerSend=false;
                composer.setText(initial);composer.setSelection(composer.length());
            }
            String[] parts=geometry.split(",");
            if(parts.length==4)for(int i=0;i<4;i++)composerRect[i]=Integer.parseInt(parts[i]);
            boolean d="1".equals(dark);
            if(!composerVisible||d!=composerDark){
                composerDark=d;
                android.graphics.drawable.GradientDrawable bg=new android.graphics.drawable.GradientDrawable();
                bg.setColor(d?0xff22262e:0xffe9edf1);bg.setCornerRadius(22*getResources().getDisplayMetrics().density);
                bg.setStroke(1,d?0xff383f49:0xffcbd2db);composer.setBackground(bg);
                composer.setTextColor(d?0xffedf0f4:0xff222831);composer.setHintTextColor(d?0xffaeb5bf:0xff697583);
            }
            composerVisible=true;composer.setVisibility(android.view.View.VISIBLE);updateComposerGeometry();
        });
    }
    public synchronized String easyComposerRead() {
        try {
            JSONObject obj=new JSONObject();obj.put("key",composerSnapshotKey);obj.put("text",composerSnapshot);
            obj.put("send",composerSend);obj.put("bottom",visibleBottom);composerSend=false;return obj.toString();
        }catch(Exception e){return "{}";}
    }
    public void easyComposerClear(String key,String expected){
        runOnUiThread(()->{if(composer!=null&&key.equals(composerKey)&&composer.getText().toString().equals(expected))composer.setText("");});
    }
    public void easyEditText(String request,String title,String initial) {
        runOnUiThread(() -> {
            if (!request.matches("[0-9a-f-]{36}")) return;
            android.widget.EditText edit = new android.widget.EditText(this);
            edit.setInputType(android.text.InputType.TYPE_CLASS_TEXT | android.text.InputType.TYPE_TEXT_FLAG_CAP_SENTENCES | android.text.InputType.TYPE_TEXT_FLAG_MULTI_LINE);
            edit.setMaxLines(5);
            edit.setFilters(new android.text.InputFilter[]{new android.text.InputFilter.LengthFilter(16000)});
            edit.setText(initial);edit.setSelection(edit.length());
            android.app.AlertDialog dialog=new android.app.AlertDialog.Builder(this).setTitle(title).setView(edit)
                .setPositiveButton("Готово",(d,w)->writeText(request,edit.getText().toString()))
                .setNegativeButton("Отмена",(d,w)->writeText(request,null))
                .setOnCancelListener(d->writeText(request,null)).create();
            edit.requestFocus();
            if(dialog.getWindow()!=null) dialog.getWindow().setSoftInputMode(android.view.WindowManager.LayoutParams.SOFT_INPUT_STATE_ALWAYS_VISIBLE);
            dialog.show();
            edit.postDelayed(()->((android.view.inputmethod.InputMethodManager)getSystemService(INPUT_METHOD_SERVICE)).showSoftInput(edit,android.view.inputmethod.InputMethodManager.SHOW_IMPLICIT),150);
        });
    }
    private void writeText(String request,String value) {
        try {
            File dir=new File(getFilesDir(),"text-results");
            if(!dir.exists()&&!dir.mkdirs()) throw new IOException("Text result folder");
            JSONObject obj=new JSONObject();obj.put("text",value==null?JSONObject.NULL:value);
            File tmp=new File(dir,request+".tmp"),dest=new File(dir,request+".json");
            try(FileOutputStream s=new FileOutputStream(tmp)){s.write(obj.toString().getBytes(java.nio.charset.StandardCharsets.UTF_8));}
            if(!tmp.renameTo(dest)) throw new IOException("Text result rename");
        } catch(Exception e){android.util.Log.e("Easy","Text result",e);}
    }
    public void easyVideoThumb(String path,String output) {
        new Thread(()->{
            File out=new File(output);
            File tmp=new File(output+".tmp");
            try {
                File dir=new File(getFilesDir(),"thumb-work");
                if(!out.getCanonicalFile().getParentFile().equals(dir.getCanonicalFile()))return;
                if(!dir.exists()&&!dir.mkdirs())throw new IOException("Thumbnail folder");
                android.media.MediaMetadataRetriever r=new android.media.MediaMetadataRetriever();
                android.graphics.Bitmap frame;
                try {
                    r.setDataSource(path);
                    if(android.os.Build.VERSION.SDK_INT>=27)frame=r.getScaledFrameAtTime(0,android.media.MediaMetadataRetriever.OPTION_CLOSEST_SYNC,480,270);
                    else frame=r.getFrameAtTime(0,android.media.MediaMetadataRetriever.OPTION_CLOSEST_SYNC);
                } finally {r.release();}
                if(frame==null)throw new IOException("No video frame");
                int w=frame.getWidth(),h=frame.getHeight();
                float scale=Math.min(1f,360f/Math.max(w,h));
                android.graphics.Bitmap small=android.graphics.Bitmap.createScaledBitmap(frame,Math.max(1,(int)(w*scale)),Math.max(1,(int)(h*scale)),true);
                try(FileOutputStream s=new FileOutputStream(tmp)){if(!small.compress(android.graphics.Bitmap.CompressFormat.JPEG,82,s))throw new IOException("Thumbnail encoding");}
                if(small!=frame)small.recycle();frame.recycle();
                if(!tmp.renameTo(out))throw new IOException("Thumbnail rename");
            } catch(Exception e){
                tmp.delete();
                try{new File(out.getParentFile(),out.getName().replaceFirst("[.]jpg$",".fail")).createNewFile();}catch(Exception ignored){}
            }
        },"Easy-thumbnail").start();
    }
    public void easyVoice(String request) {
        runOnUiThread(() -> {
            if (busy || recordToken != null) { finishResult(request, null, "Another file operation is active"); return; }
            recordToken = request;
            if (checkSelfPermission(android.Manifest.permission.RECORD_AUDIO) != android.content.pm.PackageManager.PERMISSION_GRANTED) {
                requestPermissions(new String[]{android.Manifest.permission.RECORD_AUDIO}, 6004);
            } else beginVoice();
        });
    }
    @Override public void onRequestPermissionsResult(int requestCode, String[] permissions, int[] grants) {
        super.onRequestPermissionsResult(requestCode, permissions, grants);
        if (requestCode == 6004 && recordToken != null) {
            if (grants.length > 0 && grants[0] == android.content.pm.PackageManager.PERMISSION_GRANTED) beginVoice();
            else { finishResult(recordToken, null, "Нет разрешения на микрофон"); recordToken = null; }
        }
    }
    private void beginVoice() {
        try {
            File dir = new File(getFilesDir(), "voice");
            if (!dir.exists() && !dir.mkdirs()) throw new IOException("Cannot create voice folder");
            recordFile = new File(dir, "voice-" + UUID.randomUUID() + ".m4a");
            recorder = new android.media.MediaRecorder();
            recorder.setAudioSource(android.media.MediaRecorder.AudioSource.MIC);
            recorder.setOutputFormat(android.media.MediaRecorder.OutputFormat.MPEG_4);
            recorder.setAudioEncoder(android.media.MediaRecorder.AudioEncoder.AAC);
            recorder.setAudioSamplingRate(24000);
            recorder.setAudioEncodingBitRate(48000);
            recorder.setAudioChannels(1);
            recorder.setOutputFile(recordFile.getAbsolutePath());
            recorder.setMaxDuration(300000);
            recorder.setOnInfoListener((r, what, extra) -> {
                if (what == android.media.MediaRecorder.MEDIA_RECORDER_INFO_MAX_DURATION_REACHED) finishVoice(true);
            });
            recorder.prepare(); recorder.start();
            recordingDialog = new android.app.AlertDialog.Builder(this).setTitle("Голосовое сообщение")
                .setMessage("Идёт запись · максимум 5 минут")
                .setPositiveButton("Отправить", (d,w) -> finishVoice(true))
                .setNegativeButton("Отмена", (d,w) -> finishVoice(false))
                .setOnCancelListener(d -> finishVoice(false)).create();
            recordingDialog.show();
        } catch (Exception e) {
            String request = recordToken;
            finishVoice(false);
            if (request != null) finishResult(request, null, e.toString());
        }
    }
    private void finishVoice(boolean send) {
        String request = recordToken;
        recordToken = null;
        File file = recordFile; recordFile = null;
        boolean valid = false;
        if (recorder != null) {
            try { recorder.stop(); valid = true; } catch (Exception ignored) {}
            recorder.release(); recorder = null;
        }
        if (recordingDialog != null) { recordingDialog.dismiss(); recordingDialog = null; }
        if (request == null) return;
        JSONArray result = new JSONArray();
        if (send && valid && file != null && file.length() > 0) result.put(file.getAbsolutePath());
        else if (file != null) file.delete();
        finishResult(request, result, send && result.length() == 0 ? "Не удалось записать звук" : null);
    }
    public void easyPlay(String path, String name, String kind) {
        runOnUiThread(() -> {
            if (!new File(path).isFile()) {
                android.widget.Toast.makeText(this, "Файл не найден", android.widget.Toast.LENGTH_SHORT).show(); return;
            }
            if ("video".equals(kind)) {
                android.widget.VideoView video = new android.widget.VideoView(this);
                android.widget.MediaController controls = new android.widget.MediaController(this);
                controls.setAnchorView(video); video.setMediaController(controls);
                android.app.AlertDialog dialog = new android.app.AlertDialog.Builder(this).setTitle(name)
                    .setView(video).setNegativeButton("Закрыть", null).create();
                dialog.setOnDismissListener(d -> { controls.hide(); video.stopPlayback(); });
                video.setOnErrorListener((mp, what, extra) -> {
                    android.widget.Toast.makeText(this, "Формат видео не поддерживается", android.widget.Toast.LENGTH_LONG).show();
                    return true;
                });
                dialog.show();
                video.setMinimumHeight((int)(220 * getResources().getDisplayMetrics().density));
                video.setVideoPath(path); video.start();
            } else {
                android.media.MediaPlayer player = new android.media.MediaPlayer();
                android.widget.LinearLayout box = new android.widget.LinearLayout(this);
                box.setOrientation(android.widget.LinearLayout.VERTICAL);
                android.widget.SeekBar seek = new android.widget.SeekBar(this);
                android.widget.Button toggle = new android.widget.Button(this);
                toggle.setText("Пауза"); box.addView(seek); box.addView(toggle);
                android.app.AlertDialog dialog = new android.app.AlertDialog.Builder(this).setTitle(name)
                    .setView(box).setNegativeButton("Закрыть", null).create();
                android.os.Handler handler = new android.os.Handler(android.os.Looper.getMainLooper());
                final boolean[] ready = {false};
                Runnable tick = new Runnable() { public void run() {
                    if (!ready[0] || !dialog.isShowing()) return;
                    try { seek.setProgress(player.getCurrentPosition()); handler.postDelayed(this, 250); }
                    catch (Exception ignored) {}
                }};
                dialog.setOnDismissListener(d -> { ready[0] = false; handler.removeCallbacksAndMessages(null); player.release(); });
                player.setOnPreparedListener(mp -> {
                    if (!dialog.isShowing()) return;
                    ready[0] = true; seek.setMax(mp.getDuration()); mp.start(); handler.post(tick);
                });
                player.setOnCompletionListener(mp -> toggle.setText("Воспроизвести"));
                player.setOnErrorListener((mp, what, extra) -> {
                    android.widget.Toast.makeText(this, "Формат аудио не поддерживается", android.widget.Toast.LENGTH_LONG).show();
                    dialog.dismiss(); return true;
                });
                toggle.setOnClickListener(v -> {
                    if (!ready[0]) return;
                    if (player.isPlaying()) { player.pause(); toggle.setText("Воспроизвести"); }
                    else { player.start(); toggle.setText("Пауза"); }
                });
                seek.setOnSeekBarChangeListener(new android.widget.SeekBar.OnSeekBarChangeListener() {
                    public void onProgressChanged(android.widget.SeekBar b, int p, boolean user) { if (user && ready[0]) player.seekTo(p); }
                    public void onStartTrackingTouch(android.widget.SeekBar b) {}
                    public void onStopTrackingTouch(android.widget.SeekBar b) {}
                });
                try { dialog.show(); player.setDataSource(path); player.prepareAsync(); }
                catch (Exception e) { dialog.dismiss(); android.widget.Toast.makeText(this, e.toString(), android.widget.Toast.LENGTH_LONG).show(); }
            }
        });
    }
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
