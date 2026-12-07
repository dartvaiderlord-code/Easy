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
    @Override protected void onStart() { super.onStart(); visible = true; getWindow().setSoftInputMode(android.view.WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE); applySystemTheme(); }
    @Override protected void onStop() { visible = false; closeComposer(); super.onStop(); }
    @Override protected void onDestroy() {
        closeComposer();
        if (recorder != null || recordToken != null) finishVoice(false);
        stopService(new Intent(this, EasyService.class)); super.onDestroy();
    }
    // NativeActivity owns the native input queue. A PopupWindow has its own Java input channel.
    private android.widget.PopupWindow composerPopup;
    private android.widget.EditText composer;
    private String composerKey="", composerSnapshot="";
    private boolean composerSend=false,composerDark=true,composerPick=false,composerVoice=false;
    private volatile boolean composerOpen=false;
    private final ArrayList<String> stagedImages=new ArrayList<>();
    private final ArrayList<String> submittedImages=new ArrayList<>();
    private int importing=0;
    private android.widget.TextView attachmentCount;
    private android.widget.LinearLayout attachmentStrip;
    private android.widget.HorizontalScrollView attachmentScroll;
    private final java.util.HashMap<String,android.graphics.Bitmap> stagedThumbs=new java.util.HashMap<>();
    private final java.util.HashSet<String> loadingThumbs=new java.util.HashSet<>();
    private long editorGeneration=0;
    private volatile int safeTop=0,safeBottom=0,surfaceHeight=0,composerHeight=0,surfaceWidth=0,composerY=-1,displayWidth=0,displayHeight=0,surfaceY=0;
    private volatile boolean imeVisible=false;
    private int lastLoggedIme=-1;

    private void applySystemTheme(){
        android.view.Window w=getWindow();
        int bg=composerDark?0xff2e2e31:0xfff7f7f5;
        w.setStatusBarColor(bg);w.setNavigationBarColor(bg);
        android.view.View decor=w.getDecorView();
        int mask=android.view.View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR;
        if(android.os.Build.VERSION.SDK_INT>=26)mask|=android.view.View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR;
        int flags=decor.getSystemUiVisibility();
        decor.setSystemUiVisibility(composerDark?flags&~mask:flags|mask);
        if(android.os.Build.VERSION.SDK_INT>=30){
            int appearance=android.view.WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS|android.view.WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;
            android.view.WindowInsetsController ctl=w.getInsetsController();
            if(ctl!=null)ctl.setSystemBarsAppearance(composerDark?0:appearance,appearance);
            if(composerPopup!=null){
                android.view.WindowInsetsController popupCtl=composerPopup.getContentView().getWindowInsetsController();
                if(popupCtl!=null)popupCtl.setSystemBarsAppearance(composerDark?0:appearance,appearance);
            }
        }
    }
    private synchronized void snapshot(String key,String text){composerKey=key;composerSnapshot=text;}
    private void closeComposer(){if(composerPopup!=null)composerPopup.dismiss();}
    private android.view.View nativeSurface(){
        android.view.ViewGroup content=findViewById(android.R.id.content);
        return content.getChildCount()>0?content.getChildAt(0):content;
    }
    private void updateSafeArea(){
        android.view.View surface=nativeSurface();
        int[] loc=new int[2];surface.getLocationOnScreen(loc);
        android.graphics.Rect visible=new android.graphics.Rect();surface.getWindowVisibleDisplayFrame(visible);
        surfaceHeight=surface.getHeight();surfaceWidth=surface.getWidth();surfaceY=loc[1];
        int top=Math.max(0,visible.top-loc[1]);
        int bottom=Math.max(0,loc[1]+surfaceHeight-visible.bottom);
        android.view.View decor=getWindow().getDecorView();
        android.view.WindowInsets insets=decor.getRootWindowInsets();
        if(insets!=null){
            int[] d=new int[2];decor.getLocationOnScreen(d);
            int t=insets.getStableInsetTop(),bt=insets.getStableInsetBottom();
            if(android.os.Build.VERSION.SDK_INT>=30){
                android.graphics.Insets bars=insets.getInsetsIgnoringVisibility(android.view.WindowInsets.Type.systemBars()|android.view.WindowInsets.Type.displayCutout());
                t=Math.max(t,bars.top);bt=Math.max(bt,bars.bottom);
            }
            top=Math.max(top,Math.max(0,d[1]+t-loc[1]));
            bottom=Math.max(bottom,Math.max(0,loc[1]+surfaceHeight-(d[1]+decor.getHeight()-bt)));
        }
        // NativeActivity can report a fullscreen visible rectangle on OEM builds.
        // Fall back to the physical system bar dimensions when the surface reaches
        // the display edges, not when it has already been inset by Android.
        android.util.DisplayMetrics dm=new android.util.DisplayMetrics();
        getWindowManager().getDefaultDisplay().getRealMetrics(dm);displayWidth=dm.widthPixels;displayHeight=dm.heightPixels;
        if(loc[1]<=2)top=Math.max(top,barSize("status_bar_height",24));
        if(loc[1]+surfaceHeight>=dm.heightPixels-2)bottom=Math.max(bottom,barSize("navigation_bar_height",24));
        // The native surface can stay fullscreen while the separate popup moves above the IME.
        composerHeight=(int)(52*getResources().getDisplayMetrics().density);
        int rowTop=-1;
        boolean keyboard=false;
        if(android.os.Build.VERSION.SDK_INT>=30&&insets!=null)keyboard=insets.isVisible(android.view.WindowInsets.Type.ime());
        if(composerPopup!=null&&composerPopup.isShowing()){
            android.view.View row=composerPopup.getContentView();
            if(row.isShown()&&row.getHeight()>0){
                int[] p=new int[2];row.getLocationOnScreen(p);
                android.graphics.Rect popupVisible=new android.graphics.Rect();
                row.getWindowVisibleDisplayFrame(popupVisible);
                composerHeight=row.getHeight();
                rowTop=p[1];
                if(android.os.Build.VERSION.SDK_INT>=30){android.view.WindowInsets pi=row.getRootWindowInsets();if(pi!=null)keyboard|=pi.isVisible(android.view.WindowInsets.Type.ime());}
                keyboard|=(dm.heightPixels-p[1]-composerHeight)>barSize("navigation_bar_height",24)+80*getResources().getDisplayMetrics().density;
                int edge=p[1]+composerHeight;
                if(popupVisible.bottom>0)edge=Math.min(edge,popupVisible.bottom);
                bottom=Math.max(bottom,Math.max(0,loc[1]+surfaceHeight-edge));
            }
        }
        safeTop=Math.max(top,barSize("status_bar_height",24));
        safeBottom=Math.max(bottom,barSize("navigation_bar_height",24));
        composerY=rowTop;imeVisible=keyboard;
        int k=keyboard?1:0;
        if(lastLoggedIme!=k){lastLoggedIme=k;android.util.Log.i("EasyComposer","IME="+k+" composerY="+rowTop+" surface="+surfaceHeight+" bottom="+safeBottom+" display="+displayWidth+","+displayHeight);}
    }
    private int barSize(String name,int fallbackDp){
        int id=getResources().getIdentifier(name,"dimen","android");
        return id!=0?getResources().getDimensionPixelSize(id):(int)(fallbackDp*getResources().getDisplayMetrics().density);
    }
    @Override public void onWindowFocusChanged(boolean focus){super.onWindowFocusChanged(focus);applySystemTheme();updateSafeArea();}
    public void easyComposer(String key,String initial,String geometry,String dark){
        runOnUiThread(()->{
            updateSafeArea();
            boolean nextDark="1".equals(dark);
            if(nextDark!=composerDark&&composerPopup!=null)closeComposer();
            composerDark=nextDark;
            applySystemTheme();
            if(!key.isEmpty()&&!geometry.isEmpty())android.util.Log.i("EasyComposer","layout="+geometry+" safe="+safeTop+","+safeBottom+" height="+surfaceHeight);
            if(key.isEmpty()||!visible){closeComposer();return;}
            synchronized(this){if(!key.equals(composerKey)){closeComposer();discardStaged();editorGeneration++;composerKey=key;composerSnapshot=initial;composerSend=false;composerPick=false;composerVoice=false;}}
            if(composerPopup==null)showComposer(key,composerSnapshot,false);
        });
    }
    public void easyCopyText(String text){
        runOnUiThread(()->{
            android.content.ClipboardManager cm=(android.content.ClipboardManager)getSystemService(CLIPBOARD_SERVICE);
            if(cm!=null)cm.setPrimaryClip(android.content.ClipData.newPlainText("Easy",text));
        });
    }
    public void easyComposerFocus(String key,String initial){runOnUiThread(()->{
        if(composerPopup==null)showComposer(key,initial,true);else focusComposer();
    });}
    private void focusComposer(){
        if(composerPopup==null||composer==null)return;
        final android.widget.PopupWindow popup=composerPopup;
        final android.widget.EditText edit=composer;
        if(popup.isFocusable()&&edit.hasFocus())return;
        popup.setFocusable(true);
        popup.setInputMethodMode(android.widget.PopupWindow.INPUT_METHOD_NEEDED);
        popup.setSoftInputMode(android.view.WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE|android.view.WindowManager.LayoutParams.SOFT_INPUT_STATE_ALWAYS_VISIBLE);
        popup.update();
        edit.setFocusableInTouchMode(true);edit.requestFocus();
        edit.postDelayed(()->{if(!popup.isShowing())return;edit.requestFocus();android.view.inputmethod.InputMethodManager imm=(android.view.inputmethod.InputMethodManager)getSystemService(INPUT_METHOD_SERVICE);imm.showSoftInput(edit,android.view.inputmethod.InputMethodManager.SHOW_IMPLICIT);android.util.Log.i("EasyComposer","Native editor focused="+edit.hasFocus());},150);
    }
    private void showComposer(String key,String initial,boolean focus){
            if(composerPopup!=null&&composerPopup.isShowing())return;
            android.view.View anchor=nativeSurface();
            if(anchor.getWindowToken()==null)return;
            synchronized(this){if(!key.equals(composerKey)){discardStaged();editorGeneration++;}snapshot(key,initial);}
            final float density=getResources().getDisplayMetrics().density;
            int pad=(int)(6*density),height=(int)(52*density);
            android.widget.LinearLayout root=new android.widget.LinearLayout(this);
            root.setOrientation(android.widget.LinearLayout.VERTICAL);
            root.setBackgroundColor(composerDark?0xff2e2e31:0xfff7f7f5);
            attachmentScroll=new android.widget.HorizontalScrollView(this);
            attachmentScroll.setHorizontalScrollBarEnabled(false);
            attachmentStrip=new android.widget.LinearLayout(this);
            attachmentStrip.setOrientation(android.widget.LinearLayout.HORIZONTAL);
            attachmentStrip.setPadding(pad,pad,0,0);
            attachmentScroll.addView(attachmentStrip,new android.widget.FrameLayout.LayoutParams(-2,-1));
            root.addView(attachmentScroll,new android.widget.LinearLayout.LayoutParams(-1,(int)(94*density)));
            android.widget.LinearLayout row=new android.widget.LinearLayout(this);
            root.addView(row,new android.widget.LinearLayout.LayoutParams(-1,height));
            row.setOrientation(android.widget.LinearLayout.HORIZONTAL);
            row.setGravity(android.view.Gravity.CENTER_VERTICAL);
            row.setPadding(pad,pad/2,pad,pad/2);
            row.setBackgroundColor(composerDark?0xff2e2e31:0xfff7f7f5);
            composer=new ImageEditText();
            android.widget.TextView plus=new android.widget.TextView(this);
            plus.setText("+");plus.setTextSize(28);plus.setGravity(android.view.Gravity.CENTER);
            plus.setTextColor(composerDark?0xffedf0f4:0xff222831);plus.setContentDescription("Прикрепить файл");
            row.addView(plus,new android.widget.LinearLayout.LayoutParams(height-pad,height-pad));
            plus.setOnClickListener(v->{synchronized(this){composerPick=true;}closeComposer();});
            composer.setSingleLine(true);composer.setTextSize(16);
            composer.setInputType(android.text.InputType.TYPE_CLASS_TEXT|android.text.InputType.TYPE_TEXT_FLAG_CAP_SENTENCES);
            composer.setImeOptions(android.view.inputmethod.EditorInfo.IME_ACTION_SEND|android.view.inputmethod.EditorInfo.IME_FLAG_NO_EXTRACT_UI);
            composer.setFilters(new android.text.InputFilter[]{new android.text.InputFilter.LengthFilter(16000)});
            composer.setHint("Сообщение");composer.setText(initial);composer.setSelection(composer.length());
            composer.setFocusable(false);composer.setFocusableInTouchMode(false);
            composer.setOnTouchListener((v,event)->{
                if(event.getActionMasked()==android.view.MotionEvent.ACTION_DOWN&&!composer.hasFocus()){
                    focusComposer();
                    composer.setSelection(Math.max(0,Math.min(composer.length(),composer.getOffsetForPosition(event.getX(),event.getY()))));
                }
                return false;
            });
            composer.setOnClickListener(v->focusComposer());
            composer.setLongClickable(true);
            composer.setOnLongClickListener(v->{
                if(composer==null||composer.hasFocus())return false;
                focusComposer();
                android.widget.EditText edit=(android.widget.EditText)v;
                edit.postDelayed(()->{if(edit.hasFocus())edit.performLongClick();},250);
                return true;
            });
            composer.setPadding((int)(14*density),0,(int)(14*density),0);
            composer.setTextColor(composerDark?0xffedf0f4:0xff222831);
            composer.setHintTextColor(composerDark?0xffe0e5df:0xff796e60);
            composer.setHighlightColor(composerDark?0xff477d4d:0xffb9dc8b);
            android.graphics.drawable.GradientDrawable bg=new android.graphics.drawable.GradientDrawable();
            bg.setColor(composerDark?0xff535952:0xffeee8dc);bg.setCornerRadius(24*density);composer.setBackground(bg);
            android.widget.LinearLayout inputBox=new android.widget.LinearLayout(this);
            inputBox.setOrientation(android.widget.LinearLayout.VERTICAL);
            attachmentCount=new android.widget.TextView(this);
            attachmentCount.setTextSize(11);attachmentCount.setTextColor(composerDark?0xffa2d389:0xff376926);
            attachmentCount.setGravity(android.view.Gravity.CENTER_HORIZONTAL);
            inputBox.addView(attachmentCount,new android.widget.LinearLayout.LayoutParams(-1,-2));
            inputBox.addView(composer,new android.widget.LinearLayout.LayoutParams(-1,0,1));
            row.addView(inputBox,new android.widget.LinearLayout.LayoutParams(0,height-pad,1));
            android.view.View mic=new android.view.View(this){
                final android.graphics.Paint p=new android.graphics.Paint(3);
                @Override protected void onDraw(android.graphics.Canvas canvas){
                    float x=getWidth()/2f,y=getHeight()/2f;
                    p.setColor(composerDark?0xffeeeeee:0xff333333);p.setStyle(android.graphics.Paint.Style.STROKE);p.setStrokeWidth(1.7f*density);p.setStrokeCap(android.graphics.Paint.Cap.ROUND);
                    canvas.drawRoundRect(x-4*density,y-11*density,x+4*density,y+3*density,4*density,4*density,p);
                    canvas.drawArc(x-8*density,y-8*density,x+8*density,y+9*density,0,180,false,p);
                    canvas.drawLine(x,y+9*density,x,y+13*density,p);canvas.drawLine(x-4*density,y+13*density,x+4*density,y+13*density,p);
                }
            };
            mic.setContentDescription("Голосовое сообщение");row.addView(mic,new android.widget.LinearLayout.LayoutParams(height-pad,height-pad));
            mic.setOnClickListener(v->{synchronized(this){composerVoice=true;}closeComposer();});
            android.view.View send=new android.view.View(this){
                android.graphics.Paint paint=new android.graphics.Paint(3);
                @Override protected void onDraw(android.graphics.Canvas canvas){
                    float x=getWidth()/2f,y=getHeight()/2f;
                    paint.setColor(composerDark?0xff3b7041:0xffc2e581);canvas.drawCircle(x,y,Math.min(x,y)-2*density,paint);
                    paint.setColor(composerDark?0xffeff9ee:0xff243618);
                    android.graphics.Path p=new android.graphics.Path();
                    p.moveTo(x-9*density,y-8*density);p.lineTo(x+12*density,y);p.lineTo(x-9*density,y+8*density);p.lineTo(x-5*density,y);p.close();canvas.drawPath(p,paint);
                }
            };
            send.setContentDescription("Отправить");row.addView(send,new android.widget.LinearLayout.LayoutParams(height-pad,height-pad));
            final android.widget.EditText edit=composer;
            Runnable submit=()->{
                synchronized(this){
                    if(importing>0){android.widget.Toast.makeText(this,"Изображение загружается",android.widget.Toast.LENGTH_SHORT).show();return;}
                    composerSnapshot=edit.getText().toString();
                    if(composerSnapshot.trim().isEmpty()&&stagedImages.isEmpty())return;
                    submittedImages.addAll(stagedImages);stagedImages.clear();stagedThumbs.clear();composerSend=true;
                }
                updateAttachmentCount();
            };
            send.setOnClickListener(v->submit.run());
            edit.setOnEditorActionListener((v,action,event)->{if(action==android.view.inputmethod.EditorInfo.IME_ACTION_SEND){submit.run();return true;}return false;});
            edit.addTextChangedListener(new android.text.TextWatcher(){
                public void beforeTextChanged(CharSequence s,int start,int count,int after){}
                public void onTextChanged(CharSequence s,int start,int before,int count){snapshot(key,s.toString());}
                public void afterTextChanged(android.text.Editable e){}
            });
            android.widget.PopupWindow popup=new android.widget.PopupWindow(root,-1,height,false);composerPopup=popup;
            popup.setBackgroundDrawable(new android.graphics.drawable.ColorDrawable(android.graphics.Color.TRANSPARENT));
            popup.setOutsideTouchable(false);popup.setInputMethodMode(android.widget.PopupWindow.INPUT_METHOD_NOT_NEEDED);
            popup.setSoftInputMode(android.view.WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE|android.view.WindowManager.LayoutParams.SOFT_INPUT_STATE_ALWAYS_HIDDEN);
            if(android.os.Build.VERSION.SDK_INT>=29)popup.setTouchModal(false);
            root.getViewTreeObserver().addOnGlobalLayoutListener(()->updateSafeArea());
            popup.setOnDismissListener(()->{snapshot(key,edit.getText().toString());composerOpen=false;composerPopup=null;composer=null;attachmentCount=null;attachmentStrip=null;attachmentScroll=null;updateSafeArea();});
            try{
                popup.showAtLocation(anchor,android.view.Gravity.BOTTOM|android.view.Gravity.CENTER_HORIZONTAL,0,0);
                composerOpen=true;
                updateAttachmentCount();
                row.post(()->{applySystemTheme();updateSafeArea();int[] bounds=new int[2];row.getLocationOnScreen(bounds);android.util.Log.i("EasyComposer","Composer bounds="+bounds[0]+","+bounds[1]+","+row.getWidth()+","+row.getHeight());});
                android.util.Log.i("EasyComposer","Native editor opened");
                if(focus)focusComposer();
            }catch(Exception e){android.util.Log.e("EasyComposer","Open input failed",e);closeComposer();composerPopup=null;composerOpen=false;}
    }
    public synchronized String easyComposerRead(){
        runOnUiThread(()->updateSafeArea());
        try{JSONObject obj=new JSONObject();obj.put("key",composerKey);obj.put("text",composerSnapshot);obj.put("send",composerSend);obj.put("open",composerOpen);obj.put("pick",composerPick);obj.put("voice",composerVoice);composerVoice=false;obj.put("attachments",new JSONArray(submittedImages));obj.put("staged",stagedImages.size()+importing);submittedImages.clear();composerPick=false;obj.put("top",safeTop);obj.put("bottom",safeBottom);obj.put("height",surfaceHeight);obj.put("composerHeight",composerHeight);obj.put("surfaceWidth",surfaceWidth);obj.put("displayWidth",displayWidth);obj.put("displayHeight",displayHeight);obj.put("surfaceY",surfaceY);obj.put("composerY",composerY);obj.put("ime",imeVisible);composerSend=false;return obj.toString();}catch(Exception e){return "{}";}
    }
    public void easyComposerSubmit(String key){
        runOnUiThread(()->{
            synchronized(this){
                if(!key.equals(composerKey)||importing>0)return;
                if(composer!=null)composerSnapshot=composer.getText().toString();
                if(composerSnapshot.trim().isEmpty()&&stagedImages.isEmpty())return;
                submittedImages.addAll(stagedImages);stagedImages.clear();stagedThumbs.clear();composerSend=true;
            }
            closeComposer();
        });
    }
    public void easyOpenPhoto(String name,String path){
        runOnUiThread(()->{
            closeComposer();
            try{
                Uri uri=EasyFileProvider.share(this,new File(path),name);
                String mime=getContentResolver().getType(uri);
                Intent intent=new Intent(Intent.ACTION_VIEW).setDataAndType(uri,mime);
                intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
                intent.setClipData(ClipData.newRawUri(name,uri));
                startActivity(intent);
            }catch(Exception e){
                android.widget.Toast.makeText(this,"Не удалось открыть фото. Сохраните его через раздел «Файлы».",android.widget.Toast.LENGTH_LONG).show();
                android.util.Log.w("Easy","Open photo",e);
            }
        });
    }
    public void easyComposerClear(String key,String expected){
        runOnUiThread(()->{synchronized(this){if(key.equals(composerKey)&&expected.equals(composerSnapshot)){composerSnapshot="";if(composer!=null)composer.setText("");}}});
    }
    private void discardStaged(){
        for(String path:stagedImages){File f=new File(path);f.delete();File p=f.getParentFile();if(p!=null)p.delete();}
        stagedImages.clear();stagedThumbs.clear();
    }
    public void easyStageFiles(String key,String json){
        runOnUiThread(()->{
            try{
                JSONArray list=new JSONArray(json);
                for(int i=0;i<list.length();i++){
                    String path=list.getString(i);
                    if(!key.equals(composerKey)||stagedImages.size()>=32){
                        File file=new File(path);file.delete();file.getParentFile().delete();
                    }else if(!stagedImages.contains(path)){stagedImages.add(path);}
                }
                updateAttachmentCount();
            }catch(Exception e){android.util.Log.w("Easy","Stage files",e);}
        });
    }
    private int dp(float v){return Math.round(v*getResources().getDisplayMetrics().density);}
    private void loadDraftThumb(String path){
        if(stagedThumbs.containsKey(path)||!loadingThumbs.add(path))return;
        new Thread(()->{
            android.graphics.Bitmap thumb=null;
            try{
                android.graphics.BitmapFactory.Options o=new android.graphics.BitmapFactory.Options();
                o.inJustDecodeBounds=true;android.graphics.BitmapFactory.decodeFile(path,o);
                if(o.outWidth>0&&o.outHeight>0){
                    o.inSampleSize=1;while(Math.max(o.outWidth,o.outHeight)/o.inSampleSize>220)o.inSampleSize*=2;
                    o.inJustDecodeBounds=false;thumb=android.graphics.BitmapFactory.decodeFile(path,o);
                }
            }catch(Exception ignored){}
            final android.graphics.Bitmap result=thumb;
            runOnUiThread(()->{
                loadingThumbs.remove(path);
                if(stagedImages.contains(path)){stagedThumbs.put(path,result);updateAttachmentCount();}
            });
        },"Easy-draft-thumb").start();
    }
    private void updateAttachmentCount(){
        if(attachmentCount==null||attachmentStrip==null||attachmentScroll==null)return;
        int n=stagedImages.size();
        attachmentCount.setText(importing>0?"Загрузка…":"");
        attachmentCount.setVisibility(importing>0?android.view.View.VISIBLE:android.view.View.GONE);
        attachmentStrip.removeAllViews();
        for(String path:new ArrayList<>(stagedImages)){
            android.widget.FrameLayout tile=new android.widget.FrameLayout(this);
            android.graphics.drawable.GradientDrawable bg=new android.graphics.drawable.GradientDrawable();
            bg.setColor(composerDark?0xff535952:0xffeee8dc);bg.setCornerRadius(dp(12));tile.setBackground(bg);tile.setClipToOutline(true);
            android.widget.LinearLayout.LayoutParams tp=new android.widget.LinearLayout.LayoutParams(dp(82),dp(82));tp.rightMargin=dp(8);
            attachmentStrip.addView(tile,tp);
            String name=new File(path).getName();
            android.graphics.Bitmap thumb=stagedThumbs.get(path);
            if(thumb!=null){
                android.widget.ImageView image=new android.widget.ImageView(this);
                image.setImageBitmap(thumb);image.setScaleType(android.widget.ImageView.ScaleType.CENTER_CROP);
                tile.addView(image,new android.widget.FrameLayout.LayoutParams(-1,-1));
            }else{
                android.widget.TextView label=new android.widget.TextView(this);label.setText(name);label.setTextSize(11);
                label.setTextColor(composerDark?0xffeff9ee:0xff283127);
                label.setGravity(android.view.Gravity.CENTER);label.setMaxLines(3);label.setPadding(dp(5),dp(5),dp(5),dp(5));
                tile.addView(label,new android.widget.FrameLayout.LayoutParams(-1,-1));
                loadDraftThumb(path);
            }
            if(name.toLowerCase(java.util.Locale.ROOT).endsWith(".gif")){
                android.widget.TextView gif=new android.widget.TextView(this);gif.setText("GIF");gif.setTextColor(0xffffffff);gif.setTextSize(10);gif.setBackgroundColor(0xaa222222);gif.setPadding(dp(4),dp(2),dp(4),dp(2));
                tile.addView(gif,new android.widget.FrameLayout.LayoutParams(-2,-2,android.view.Gravity.BOTTOM|android.view.Gravity.LEFT));
            }
            android.widget.TextView remove=new android.widget.TextView(this);remove.setText("×");remove.setTextSize(22);remove.setTextColor(0xffffffff);remove.setGravity(android.view.Gravity.CENTER);
            android.graphics.drawable.GradientDrawable cross=new android.graphics.drawable.GradientDrawable();cross.setColor(0xdd222222);cross.setCornerRadius(dp(15));remove.setBackground(cross);
            remove.setContentDescription("Убрать "+name);
            android.widget.FrameLayout.LayoutParams rp=new android.widget.FrameLayout.LayoutParams(dp(30),dp(30),android.view.Gravity.TOP|android.view.Gravity.RIGHT);rp.topMargin=dp(2);rp.rightMargin=dp(2);tile.addView(remove,rp);
            remove.setOnClickListener(v->{
                if(stagedImages.remove(path)){stagedThumbs.remove(path);File file=new File(path);file.delete();file.getParentFile().delete();updateAttachmentCount();}
            });
        }
        attachmentScroll.setVisibility(n>0?android.view.View.VISIBLE:android.view.View.GONE);
        int h=dp(52+(n>0?94:0));
        if(composerPopup!=null&&composerPopup.isShowing()&&composerPopup.getHeight()!=h){composerPopup.setHeight(h);composerPopup.update();composerPopup.getContentView().post(()->updateSafeArea());}
    }
    private boolean stageImage(Uri uri,Runnable release){
        if(uri==null||!"content".equals(uri.getScheme())||stagedImages.size()+importing>=8)return false;
        final String key=composerKey;final long generation=editorGeneration;
        importing++;updateAttachmentCount();
        new Thread(()->{
            File folder=null,dest=null;String error=null;
            try{
                String mime=getContentResolver().getType(uri);
                if(mime!=null&&!mime.startsWith("image/"))throw new IOException("Не изображение");
                String name=fileName(uri);
                if(!name.toLowerCase(java.util.Locale.ROOT).matches(".*[.](png|jpg|jpeg|webp|gif|bmp|heic|heif|avif)$")){
                    String ext=mime==null?null:android.webkit.MimeTypeMap.getSingleton().getExtensionFromMimeType(mime);
                    name="Screenshot-"+UUID.randomUUID()+(ext==null?".png":"."+ext);
                }
                folder=new File(new File(getFilesDir(),"imports"),UUID.randomUUID().toString());
                if(!folder.mkdirs())throw new IOException("Cannot create image folder");
                dest=new File(folder,name);
                try(InputStream in=getContentResolver().openInputStream(uri);OutputStream out=new FileOutputStream(dest)){
                    if(in==null)throw new IOException("Cannot open image");
                    byte[] buf=new byte[128*1024];long total=0;
                    for(int n;(n=in.read(buf))!=-1;){total+=n;if(total>64L*1024*1024)throw new IOException("Изображение больше 64 МБ");out.write(buf,0,n);}
                }
            }catch(Exception e){error=e.getMessage();}
            finally{if(release!=null)try{release.run();}catch(Exception ignored){}}
            final File file=dest,dir=folder;final String failure=error;
            runOnUiThread(()->{
                synchronized(this){
                    importing=Math.max(0,importing-1);
                    if(failure==null&&file!=null&&generation==editorGeneration&&key.equals(composerKey)){stagedImages.add(file.getAbsolutePath());}
                    else{if(file!=null)file.delete();if(dir!=null)dir.delete();}
                    updateAttachmentCount();
                }
                if(failure!=null)android.widget.Toast.makeText(this,"Вставка: "+failure,android.widget.Toast.LENGTH_LONG).show();
            });
        },"Easy-clipboard").start();
        return true;
    }
    private final class ImageEditText extends android.widget.EditText {
        ImageEditText(){super(EasyActivity.this);}
        @Override public boolean onTextContextMenuItem(int id){
            if(id==android.R.id.paste||id==android.R.id.pasteAsPlainText){
                android.content.ClipboardManager cb=(android.content.ClipboardManager)getSystemService(CLIPBOARD_SERVICE);
                ClipData clip=cb.getPrimaryClip();
                if(clip!=null&&clip.getDescription().hasMimeType("image/*")){
                    boolean accepted=false;
                    for(int i=0;i<clip.getItemCount()&&i<8;i++)accepted=stageImage(clip.getItemAt(i).getUri(),null)||accepted;
                    if(accepted)return true;
                }
            }
            return super.onTextContextMenuItem(id);
        }
        @Override public android.view.inputmethod.InputConnection onCreateInputConnection(android.view.inputmethod.EditorInfo info){
            android.view.inputmethod.InputConnection base=super.onCreateInputConnection(info);
            if(base==null||android.os.Build.VERSION.SDK_INT<25)return base;
            info.contentMimeTypes=new String[]{"image/*"};
            return new android.view.inputmethod.InputConnectionWrapper(base,false){
                @Override public boolean commitContent(android.view.inputmethod.InputContentInfo content,int flags,android.os.Bundle options){
                    if(!content.getDescription().hasMimeType("image/*"))return super.commitContent(content,flags,options);
                    boolean grant=(flags&android.view.inputmethod.InputConnection.INPUT_CONTENT_GRANT_READ_URI_PERMISSION)!=0;
                    try{
                        if(grant)content.requestPermission();
                        boolean ok=stageImage(content.getContentUri(),grant?()->content.releasePermission():null);
                        if(!ok&&grant)content.releasePermission();
                        return ok;
                    }catch(Exception e){if(grant)try{content.releasePermission();}catch(Exception ignored){}return false;}
                }
            };
        }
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
            closeComposer();
            if (busy) { finishResult(request, null, "Another file operation is active"); return; }
            token = request; busy = true;
            try {
                Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
                intent.addCategory(Intent.CATEGORY_OPENABLE);
                intent.setType("*/*");
                intent.putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true);
                intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
                startActivityForResult(intent, PICK);
                android.util.Log.i("EasyComposer","Document picker requested");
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
