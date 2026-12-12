package org.easy.lan;

import android.app.Activity;
import android.os.Bundle;
import android.view.*;
import android.widget.*;
import android.graphics.Color;
import android.graphics.drawable.*;
import android.content.res.ColorStateList;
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

// Native Android UI; Rust owns transport, history and file transfer.
public final class EasyActivity extends Activity {
    static { System.loadLibrary("easy"); }
    private native void nativeRun(String path);
    private static final int PICK = 6001, EXPORT = 6002;
    private static final long MAX = 64L * 1024 * 1024 * 1024;
    private String token, source;
    private boolean busy;
    private android.media.MediaRecorder recorder;
    private android.app.AlertDialog recordingDialog;
    private String recordToken;
    private File recordFile;
    static volatile boolean visible;
    private volatile boolean activityVisible=false;
    private volatile boolean destroyed=false;
    private static volatile EasyActivity currentActivity;
    private static final Object ENGINE_LOCK=new Object();
    private final java.util.concurrent.ConcurrentLinkedQueue<JSONObject> commands=new java.util.concurrent.ConcurrentLinkedQueue<>();
    private final java.util.concurrent.ExecutorService thumbnails=new java.util.concurrent.ThreadPoolExecutor(2,2,0L,java.util.concurrent.TimeUnit.MILLISECONDS,new java.util.concurrent.ArrayBlockingQueue<Runnable>(32),new java.util.concurrent.ThreadPoolExecutor.DiscardOldestPolicy());
    private final android.util.LruCache<String,android.graphics.Bitmap> imageCache=new android.util.LruCache<String,android.graphics.Bitmap>(12*1024*1024){
        @Override protected int sizeOf(String k,android.graphics.Bitmap b){return b.getByteCount();}
    };
    private JSONObject state=new JSONObject();
    private LinearLayout root,header,attachmentStrip;
    private HorizontalScrollView attachmentScroll;
    private EditText composer;
    private TextView attachmentCount,title,subtitle;
    private ListView list;
    private Rows rows;
    private String screen="",composerKey="",lastStatus="",lastSpeed="",lastOffer="";
    private boolean composerDark=true,localSettings=false,selectionRefreshPending=false;
    private String galleryFilter="";
    private final java.util.LinkedHashMap<String,JSONObject> picked=new java.util.LinkedHashMap<>();
    private LinearLayout pickHeader;
    private ActionMode textSelectionMode;
    private float touchX,touchY;private long touchStart;private boolean blankDown;
    private long pickRevision=0,downRevision=0;
    private JSONObject touchItem;
    private boolean galleryTiles=true, pickMode=false;
    private String lastTapKey="";private long lastTapAt=0;
    private String filePeer(){String p=state.optString("gallery_peer","");return "null".equals(p)?"":p;}
    private final ArrayList<String> stagedImages=new ArrayList<>();
    private final java.util.HashMap<String,android.graphics.Bitmap> stagedThumbs=new java.util.HashMap<>();
    private final java.util.HashSet<String> loadingThumbs=new java.util.HashSet<>();
    private int importing=0;
    private String notificationPeer="";
    private static final long LARGE_IMPORT=16L*1024*1024;
    private boolean pickerPreparing=false;
    private String preparationName="";private int preparationPercent=-1;
    private ProgressBar preparationBar;
    private long editorGeneration=0;
    private final java.util.HashMap<String,String> drafts=new java.util.HashMap<>();
    private String search="";
    @Override public void onCreate(Bundle b){
        super.onCreate(b);
        currentActivity=this;
        composerDark=getSharedPreferences("native-ui",MODE_PRIVATE).getBoolean("dark",true);
        galleryTiles=getSharedPreferences("native-ui",MODE_PRIVATE).getBoolean("tiles",true);
        getWindow().setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE|WindowManager.LayoutParams.SOFT_INPUT_STATE_ALWAYS_HIDDEN);
        getWindow().getDecorView().setSystemUiVisibility(0);
        buildScreen();
        EasyService.channels(this);notificationIntent(getIntent());
        if(EasyService.enabled(this)&&!getSharedPreferences("native-ui",MODE_PRIVATE).getBoolean("notification_asked",false))requestNotificationPermission();
        new Thread(()->{synchronized(ENGINE_LOCK){if(!destroyed&&currentActivity==this)nativeRun(getFilesDir().getAbsolutePath());}},"Easy-Rust-engine").start();
    }
    private void requestNotificationPermission(){
        if(android.os.Build.VERSION.SDK_INT>=33&&checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS)!=android.content.pm.PackageManager.PERMISSION_GRANTED){getSharedPreferences("native-ui",MODE_PRIVATE).edit().putBoolean("notification_asked",true).apply();requestPermissions(new String[]{android.Manifest.permission.POST_NOTIFICATIONS},6003);}
    }
    private void notificationIntent(Intent intent){if(intent!=null){String peer=intent.getStringExtra("open_peer");if(peer!=null&&!peer.isEmpty()){notificationPeer=peer;intent.removeExtra("open_peer");}}}
    @Override protected void onNewIntent(Intent intent){super.onNewIntent(intent);setIntent(intent);notificationIntent(intent);openNotificationPeer();}
    private void openNotificationPeer(){if(notificationPeer.isEmpty())return;JSONArray devices=state.optJSONArray("devices");if(devices!=null)for(int i=0;i<devices.length();i++){JSONObject d=devices.optJSONObject(i);if(d!=null&&notificationPeer.equals(d.optString("id"))){String peer=notificationPeer;notificationPeer="";localSettings=false;EasyService.clearPeer(this,peer);action("open","peer",peer);return;}}}
    public void easyNotifyIncoming(String key,String peer,String sender,String body){runOnUiThread(()->EasyService.notifyIncoming(this,key,peer,sender,body,visible&&"chat".equals(screen)&&peer.equals(composerKey)));}
    @Override protected void onStart(){super.onStart();activityVisible=true;if(currentActivity==this)visible=true;applySystemTheme();}
    @Override protected void onStop(){activityVisible=false;if(currentActivity==this)visible=false;super.onStop();}
    @Override protected void onDestroy(){
        activityVisible=false;if(currentActivity==this){visible=false;currentActivity=null;stopService(new Intent(this,EasyService.class));}
        destroyed=true;discardStaged();thumbnails.shutdownNow();
        if(recorder!=null||recordToken!=null)finishVoice(false);
        super.onDestroy();
    }
    @Override public void onBackPressed(){
        if(!picked.isEmpty()||textSelectionMode!=null){clearPicks();return;}
        if(localSettings){localSettings=false;buildScreen();}
        else if(state.optBoolean("gallery")){action("gallery","value",false);}
        else if(!composerKey.isEmpty()){rememberDraft();closeComposer();action("back");}
        else super.onBackPressed();
    }
    private void action(String op,Object... args){
        try{JSONObject a=new JSONObject();a.put("op",op);for(int i=0;i+1<args.length;i+=2)a.put((String)args[i],args[i+1]);commands.add(a);}
        catch(Exception e){android.util.Log.w("Easy","Command",e);}
    }
    public String easyNativeCommands(){
        try{
            JSONArray a=new JSONArray();JSONObject item;while((item=commands.poll())!=null)a.put(item);
            return new JSONObject().put("active",activityVisible).put("stop",destroyed||currentActivity!=this).put("actions",a).toString();
        }catch(Exception e){return "{}";}
    }
    public void easyNativeState(String json){
        runOnUiThread(()->{
            if(destroyed||currentActivity!=this)return;
            try{
                JSONObject next=new JSONObject(json);
                String selected=next.optString("selected","");if("null".equals(selected))selected="";
                boolean dark=next.optBoolean("dark",true);
                boolean changed=!composerKey.equals(selected)||dark!=composerDark||!state.optString("gallery_peer").equals(next.optString("gallery_peer"))||state.optInt("icon",-1)!=next.optInt("icon",-1);
                if(!composerKey.equals(selected)||state.optBoolean("gallery")!=next.optBoolean("gallery")||state.optBoolean("open_on_click")!=next.optBoolean("open_on_click")){clearPicks();if(rows!=null)rows.fingerprint="";}
                if(!composerKey.equals(selected)){
                    rememberDraft();composer=null;discardStaged();editorGeneration++;composerKey=selected;search="";pickerPreparing=false;preparationName="";
                }
                if(composerDark!=dark)getSharedPreferences("native-ui",MODE_PRIVATE).edit().putBoolean("dark",dark).apply();
                composerDark=dark;state=next;
                String target=localSettings?"settings":next.optBoolean("gallery")?"gallery":selected.isEmpty()?"home":"chat";
                if(changed||!screen.equals(target))buildScreen();
                else refreshRows();
                if(title!=null&&"chat".equals(screen)){title.setText(next.optString("name"));subtitle.setText(next.optBoolean("online")?"●  В сети":"●  Не в сети");subtitle.setTextColor(next.optBoolean("online")?accent():muted());}
                String status=next.optString("status");
                if(!status.equals(lastStatus)){lastStatus=status;if(!status.isEmpty()&&!status.startsWith("Выбор файлов")&&!status.startsWith("Сохранение файла"))toast(status);}
                String speed=next.optString("speed");if(!speed.equals(lastSpeed)){lastSpeed=speed;if(!speed.isEmpty())toast(speed);}
                JSONObject offer=next.optJSONObject("offer");
                if(offer!=null&&!offer.toString().equals(lastOffer)){
                    lastOffer=offer.toString();dialog().setTitle("Входящий файл").setMessage(offer.optString("peer")+" · "+offer.optString("name"))
                        .setPositiveButton("Принять",(d,w)->action("offer","value",true)).setNegativeButton("Отклонить",(d,w)->action("offer","value",false)).setOnCancelListener(d->action("offer","value",false)).show();
                }else if(offer==null)lastOffer="";
                if("chat".equals(screen)&&!composerKey.isEmpty())EasyService.clearPeer(this,composerKey);
                openNotificationPeer();
            }catch(Exception e){android.util.Log.e("Easy","Native state",e);}
        });
    }
    private View brandLogo(){
        ImageView mark=new ImageView(this);int id=getResources().getIdentifier("druzhok","drawable",getPackageName());if(id!=0)mark.setImageResource(id);mark.setScaleType(ImageView.ScaleType.FIT_CENTER);mark.setContentDescription("Интерком");return mark;
    }
    private int bg(){return composerDark?0xff272a28:0xfff8f7f3;}
    private int surface(){return composerDark?0xff3d453e:0xffeee9dd;}
    private int fg(){return composerDark?0xfff2f5ef:0xff242e23;}
    private int muted(){return composerDark?0xffbdc8bc:0xff716b60;}
    private int accent(){return composerDark?0xffb4df9b:0xff3c7137;}
    private int outgoing(){return composerDark?0xff345a3b:0xffd5ecae;}
    private int outgoingInk(){return composerDark?0xffeff9ee:0xff243618;}
    private GradientDrawable rounded(int color,float radius){GradientDrawable b=new GradientDrawable();b.setColor(color);b.setCornerRadius(dp(radius));return b;}
    private void applySystemTheme(){
        Window w=getWindow();w.setStatusBarColor(bg());w.setNavigationBarColor(bg());
        int flags=composerDark?0:View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR;
        if(!composerDark&&android.os.Build.VERSION.SDK_INT>=26)flags|=View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR;
        w.getDecorView().setSystemUiVisibility(flags);
        if(android.os.Build.VERSION.SDK_INT>=30){
            WindowInsetsController c=w.getInsetsController();int mask=WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS|WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;
            if(c!=null)c.setSystemBarsAppearance(composerDark?0:mask,mask);
        }
    }
    private void toast(String text){Toast.makeText(this,text,Toast.LENGTH_SHORT).show();}
    private android.app.AlertDialog.Builder dialog(){return new android.app.AlertDialog.Builder(this,composerDark?android.R.style.Theme_Material_Dialog_Alert:android.R.style.Theme_Material_Light_Dialog_Alert);}
    private LinearLayout column(){LinearLayout x=new LinearLayout(this);x.setOrientation(LinearLayout.VERTICAL);return x;}
    private LinearLayout horizontal(){LinearLayout x=new LinearLayout(this);x.setOrientation(LinearLayout.HORIZONTAL);x.setGravity(Gravity.CENTER_VERTICAL);return x;}
    private TextView label(String t,float size,int color){TextView v=new TextView(this);v.setText(t);v.setTextSize(size);v.setTextColor(color);v.setIncludeFontPadding(false);return v;}
    private TextView heading(String t){TextView v=label(t,19,fg());v.setTypeface(android.graphics.Typeface.DEFAULT,android.graphics.Typeface.BOLD);return v;}
    private View icon(String kind,String desc,Runnable run){
        View v=new Glyph(kind);v.setContentDescription(desc);v.setFocusable(true);v.setOnClickListener(x->run.run());return v;
    }
    private void addIcon(LinearLayout row,String kind,String desc,Runnable run){row.addView(icon(kind,desc,run),new LinearLayout.LayoutParams(dp(46),dp(46)));}
    private final class Glyph extends View{
        final String kind;final android.graphics.Paint p=new android.graphics.Paint(3);
        Glyph(String k){super(EasyActivity.this);kind=k;setBackground(new android.graphics.drawable.RippleDrawable(ColorStateList.valueOf(composerDark?0x33ffffff:0x22000000),null,rounded(0xffffffff,24)));}
        @Override protected void onDraw(android.graphics.Canvas c){
            super.onDraw(c);c.save();c.translate(getWidth()/2f,getHeight()/2f);float density=getResources().getDisplayMetrics().density;c.scale(density,density);
            p.setColor(fg());p.setStyle(android.graphics.Paint.Style.STROKE);p.setStrokeWidth(1.9f);p.setStrokeCap(android.graphics.Paint.Cap.ROUND);p.setStrokeJoin(android.graphics.Paint.Join.ROUND);
            switch(kind){
                case "phone":c.drawRoundRect(-6,-11,6,11,2,2,p);c.drawLine(-2,8,2,8,p);break;
                case "tablet":c.drawRoundRect(-9,-12,9,12,2,2,p);c.drawLine(-2,9,2,9,p);break;
                case "laptop":c.drawRoundRect(-10,-9,10,6,2,2,p);c.drawLine(-10,6,-13,10,p);c.drawLine(-13,10,13,10,p);c.drawLine(13,10,10,6,p);break;
                case "computer":c.drawRoundRect(-11,-9,11,5,2,2,p);c.drawLine(0,5,0,10,p);c.drawLine(-6,10,6,10,p);break;
                case "back":c.drawLine(4,-9,-5,0,p);c.drawLine(-5,0,4,9,p);break;
                case "search":c.drawCircle(-2,-2,7,p);c.drawLine(3,3,10,10,p);break;
                case "grid":for(int y=-9;y<=3;y+=12)for(int x=-9;x<=3;x+=12)c.drawRoundRect(x,y,x+7,y+7,1,1,p);break;
                case "list":for(int y=-8;y<=8;y+=8){c.drawLine(-10,y,-8,y,p);c.drawLine(-3,y,10,y,p);}break;
                case "chat":c.drawRoundRect(-10,-8,10,7,3,3,p);c.drawLine(-5,7,-8,11,p);break;
                case "folder":{android.graphics.Path a=new android.graphics.Path();a.moveTo(-11,8);a.lineTo(-11,-8);a.lineTo(-3,-8);a.lineTo(0,-5);a.lineTo(11,-5);a.lineTo(11,8);a.close();c.drawPath(a,p);break;}
                case "settings":{android.graphics.Path gear=new android.graphics.Path();float[] fractions={-.5f,-.23f,.23f,.5f},radii={8,11,11,8};for(int i=0;i<8;i++)for(int k=0;k<4;k++){double a=(i+fractions[k])*Math.PI/4;float x=(float)Math.cos(a)*radii[k],y=(float)Math.sin(a)*radii[k];if(i==0&&k==0)gear.moveTo(x,y);else gear.lineTo(x,y);}gear.close();c.drawPath(gear,p);c.drawCircle(0,0,3.8f,p);break;}
                case "close":c.drawLine(-7,-7,7,7,p);c.drawLine(-7,7,7,-7,p);break;
                case "copy":c.drawRoundRect(-5,-5,10,10,2,2,p);c.drawLine(-10,4,-10,-10,p);c.drawLine(-10,-10,4,-10,p);break;
                case "delete":c.drawLine(-10,-7,10,-7,p);c.drawLine(-4,-10,4,-10,p);c.drawRoundRect(-7,-7,7,11,2,2,p);c.drawLine(-2,-3,-2,7,p);c.drawLine(2,-3,2,7,p);break;
                case "open":c.drawRoundRect(-9,-9,9,9,2,2,p);c.drawLine(-2,2,7,-7,p);c.drawLine(1,-7,7,-7,p);c.drawLine(7,-7,7,-1,p);break;
                case "save":c.drawLine(0,-11,0,3,p);c.drawLine(-5,-2,0,3,p);c.drawLine(0,3,5,-2,p);c.drawLine(-10,5,-10,10,p);c.drawLine(-10,10,10,10,p);c.drawLine(10,10,10,5,p);break;
                case "more":p.setStyle(android.graphics.Paint.Style.FILL);for(int y=-7;y<=7;y+=7)c.drawCircle(0,y,1.8f,p);break;
                case "plus":c.drawLine(-8,0,8,0,p);c.drawLine(0,-8,0,8,p);break;
                case "mic":c.drawRoundRect(-4,-11,4,3,4,4,p);c.drawArc(-8,-8,8,9,0,180,false,p);c.drawLine(0,9,0,13,p);c.drawLine(-4,13,4,13,p);break;
                case "send":p.setStyle(android.graphics.Paint.Style.FILL);p.setColor(composerDark?0xff427b48:0xffc2e581);c.drawCircle(0,0,21,p);p.setColor(outgoingInk());android.graphics.Path a=new android.graphics.Path();a.moveTo(-9,-8);a.lineTo(12,0);a.lineTo(-9,8);a.lineTo(-5,0);a.close();c.drawPath(a,p);break;
            }c.restore();
        }
    }
    private View deviceAvatar(String id,String name,int kind){
        String[] glyphs={"phone","computer","tablet","laptop"};View v=new Glyph(glyphs[Math.max(0,Math.min(3,kind))]);v.setBackground(rounded(outgoing(),25));v.setContentDescription("Изменить иконку "+name);v.setOnClickListener(x->chooseDeviceIcon(id,name));return v;
    }
    private void chooseDeviceIcon(String id,String name){
        if(id.isEmpty())return;
        String[] options={"Автоматически","Телефон","Компьютер","Планшет","Ноутбук"};
        dialog().setTitle("Иконка · "+name).setItems(options,(d,w)->action("device_icon","peer",id,"value",w==0?JSONObject.NULL:w-1)).show();
    }
    private void rememberDraft(){if(composer!=null&&!composerKey.isEmpty())drafts.put(composerKey,composer.getText().toString());}
    private void closeComposer(){
        View focus=getCurrentFocus();if(focus!=null){android.view.inputmethod.InputMethodManager imm=(android.view.inputmethod.InputMethodManager)getSystemService(INPUT_METHOD_SERVICE);imm.hideSoftInputFromWindow(focus.getWindowToken(),0);focus.clearFocus();}
    }
    public void easyCopyText(String text){runOnUiThread(()->{android.content.ClipboardManager cm=(android.content.ClipboardManager)getSystemService(CLIPBOARD_SERVICE);if(cm!=null)cm.setPrimaryClip(ClipData.newPlainText("Интерком",text));});}
    private String pickKey(JSONObject row){return row.optString("peer")+":"+row.optInt("index")+":"+row.optString("stamp");}
    private final class PickBox extends LinearLayout{
        final JSONObject item;final int baseColor;final int radius;boolean painted=false,lastPicked=false;
        PickBox(JSONObject row,int base,int r){super(EasyActivity.this);item=row;baseColor=base;radius=r;paintPick();}
        void paintPick(){
            boolean on=picked.containsKey(pickKey(item));
            if(painted&&on==lastPicked)return;painted=true;lastPicked=on;
            int left=getPaddingLeft(),top=getPaddingTop(),right=getPaddingRight(),bottom=getPaddingBottom();
            GradientDrawable drawable=rounded(on?(composerDark?0xff41644a:0xffe0efc9):baseColor,radius);
            if(on)drawable.setStroke(dp(2),accent());
            setBackground(drawable);setPadding(left,top,right,bottom);setSelected(on);
        }
    }
    private boolean containsScreen(View view,int x,int y){int[] p=new int[2];view.getLocationOnScreen(p);return view.isShown()&&x>=p[0]&&x<p[0]+view.getWidth()&&y>=p[1]&&y<p[1]+view.getHeight();}
    private PickBox hitPick(View view,int x,int y){
        if(view instanceof PickBox)return containsScreen(view,x,y)?(PickBox)view:null;
        if(view instanceof android.view.ViewGroup){android.view.ViewGroup group=(android.view.ViewGroup)view;for(int i=0;i<group.getChildCount();i++){PickBox hit=hitPick(group.getChildAt(i),x,y);if(hit!=null)return hit;}}
        return null;
    }
    private void paintPicks(View view){
        if(view instanceof PickBox)((PickBox)view).paintPick();
        else if(view instanceof android.view.ViewGroup){android.view.ViewGroup group=(android.view.ViewGroup)view;for(int i=0;i<group.getChildCount();i++)paintPicks(group.getChildAt(i));}
    }
    @Override public boolean dispatchTouchEvent(MotionEvent event){
        int x=(int)event.getRawX(),y=(int)event.getRawY();
        if(event.getActionMasked()==MotionEvent.ACTION_DOWN){
            touchX=x;touchY=y;touchStart=event.getEventTime();blankDown=false;touchItem=null;downRevision=pickRevision;
            if(list!=null&&containsScreen(list,x,y)){
                PickBox hit=hitPick(list,x,y);touchItem=hit==null?null:hit.item;
                blankDown=hit==null&&(pickMode||!picked.isEmpty()||textSelectionMode!=null);
            }
        }
        boolean tap=event.getActionMasked()==MotionEvent.ACTION_UP&&Math.hypot(x-touchX,y-touchY)<dp(10)&&event.getEventTime()-touchStart<400;
        boolean clear=tap&&blankDown;
        JSONObject candidate=touchItem;long revision=downRevision;
        boolean handled=super.dispatchTouchEvent(event);
        if(clear)clearPicks();
        else if(tap&&candidate!=null&&textSelectionMode==null&&list!=null&&containsScreen(list,x,y)){
            PickBox hit=hitPick(list,x,y);
            if(hit!=null&&pickKey(hit.item).equals(pickKey(candidate))){
                // Native View.performClick may be posted rather than called inline.
                list.postDelayed(()->{if(!destroyed&&pickRevision==revision&&textSelectionMode==null&&("chat".equals(screen)||"gallery".equals(screen)))rowTap(candidate);},80);
            }
        }
        if(event.getActionMasked()==MotionEvent.ACTION_CANCEL||event.getActionMasked()==MotionEvent.ACTION_UP){touchItem=null;blankDown=false;}
        return handled;
    }
    private boolean singleOpen(){return state.optBoolean("open_on_click",false);}
    private void rowTap(JSONObject row){
        if(textSelectionMode!=null)return;
        pickRevision++;
        JSONObject content=row.optJSONObject("content");if(content==null)return;
        boolean file=!"text".equals(content.optString("kind"));
        if(singleOpen()&&!pickMode){if(file){lastTapKey="";messageAction("open_file",row);}return;}
        if(!singleOpen()&&file){String key=pickKey(row);long now=android.os.SystemClock.uptimeMillis();if(key.equals(lastTapKey)&&now-lastTapAt<=android.view.ViewConfiguration.getDoubleTapTimeout()){lastTapKey="";clearPicks();messageAction("open_file",row);return;}lastTapKey=key;lastTapAt=now;}
        togglePick(row);
    }
    private boolean rowHold(JSONObject row){lastTapKey="";pickMode=true;if(!picked.containsKey(pickKey(row)))togglePick(row);else{pickRevision++;updatePickHeader();}return true;}
    private void togglePick(JSONObject row){
        pickRevision++;
        if(textSelectionMode!=null){textSelectionMode.finish();textSelectionMode=null;}
        String key=pickKey(row);
        if(picked.containsKey(key))picked.remove(key);else picked.put(key,row);
        updatePickHeader();
    }
    private void clearPicks(){
        pickRevision++;
        if(textSelectionMode!=null){ActionMode mode=textSelectionMode;textSelectionMode=null;mode.finish();}
        picked.clear();pickMode=false;lastTapKey="";updatePickHeader();
    }
    private void updatePickHeader(){
        if(list!=null)paintPicks(list);
        if(pickHeader==null||header==null)return;
        boolean active=pickMode||!picked.isEmpty();
        header.setVisibility(active?View.GONE:View.VISIBLE);pickHeader.setVisibility(active?View.VISIBLE:View.GONE);
        pickHeader.removeAllViews();if(!active)return;
        addIcon(pickHeader,"close","Снять выделение",()->clearPicks());
        TextView count=heading(String.valueOf(picked.size()));count.setContentDescription("Выбрано "+picked.size());pickHeader.addView(count,new LinearLayout.LayoutParams(0,-2,1));
        if(picked.isEmpty())return;
        if(picked.size()==1){
            JSONObject one=picked.values().iterator().next();JSONObject content=one.optJSONObject("content");
            if(content!=null&&!"text".equals(content.optString("kind"))){
                addIcon(pickHeader,"open","Открыть файл",()->{clearPicks();messageAction("open_file",one);});
                addIcon(pickHeader,"save","Сохранить файл",()->{clearPicks();messageAction("save_file",one);});
                if(!one.isNull("error"))addIcon(pickHeader,"send","Повторить отправку",()->{clearPicks();messageAction("retry",one);});
            }
        }
        addIcon(pickHeader,"copy","Копировать выбранное",()->{
            ArrayList<JSONObject> items=new ArrayList<>(picked.values());items.sort((a,b)->{int peer=a.optString("peer").compareTo(b.optString("peer"));return peer!=0?peer:Integer.compare(a.optInt("index"),b.optInt("index"));});
            StringBuilder result=new StringBuilder();for(JSONObject item:items){JSONObject content=item.optJSONObject("content");if(content==null)continue;if(result.length()>0)result.append('\n');result.append("text".equals(content.optString("kind"))?content.optString("text"):content.optString("name"));}
            easyCopyText(result.toString());clearPicks();
        });
        addIcon(pickHeader,"delete","Удалить выбранное",()->{
            JSONArray items=new JSONArray(picked.values());boolean files="gallery".equals(screen);
            confirm("Удалить выбранное ("+items.length()+") на этом устройстве?",()->{action("delete_selected","items",items,"files",files);clearPicks();});
        });
    }
    private void buildScreen(){
        applySystemTheme();rememberDraft();
        composer=null;attachmentStrip=null;attachmentScroll=null;attachmentCount=null;preparationBar=null;title=null;subtitle=null;list=null;rows=null;pickHeader=null;
        screen=localSettings?"settings":state.optBoolean("gallery")?"gallery":composerKey.isEmpty()?"home":"chat";
        root=column();root.setBackgroundColor(bg());root.setFocusableInTouchMode(true);
        setContentView(root);root.requestFocus();
        header=horizontal();header.setPadding(dp(6),dp(4),dp(6),dp(4));root.addView(header,new LinearLayout.LayoutParams(-1,dp(60)));
        if("settings".equals(screen)){addIcon(header,"back","Назад",()->{localSettings=false;buildScreen();});header.addView(heading("Настройки"),new LinearLayout.LayoutParams(0,-2,1));buildSettings();return;}
        if("gallery".equals(screen)){
            addIcon(header,"back","Назад",()->{search="";galleryFilter="";action("gallery","value",false);});
            LinearLayout info=column();info.addView(heading("Файлы"));TextView peer=label(filePeer().isEmpty()?"Все устройства":state.optString("name"),12,muted());peer.setSingleLine(true);peer.setEllipsize(android.text.TextUtils.TruncateAt.END);info.addView(peer);header.addView(info,new LinearLayout.LayoutParams(0,-2,1));
            if(!filePeer().isEmpty())addIcon(header,"chat","Открыть чат",()->action("file_chat"));
            addIcon(header,galleryTiles?"list":"grid",galleryTiles?"Список":"Плитка",()->{galleryTiles=!galleryTiles;getSharedPreferences("native-ui",MODE_PRIVATE).edit().putBoolean("tiles",galleryTiles).apply();buildScreen();});
            addIcon(header,"search","Поиск файлов",()->searchDialog());buildGalleryFilters();
        }
        else if("home".equals(screen)){
            header.addView(brandLogo(),new LinearLayout.LayoutParams(dp(38),dp(38)));
            title=heading("Интерком");title.setTextColor(accent());title.setPadding(dp(9),0,0,0);header.addView(title,new LinearLayout.LayoutParams(0,-2,1));
            addIcon(header,"search","Поиск",()->searchDialog());addIcon(header,"folder","Файлы",()->action("gallery","value",true));addIcon(header,"settings","Настройки",()->{localSettings=true;buildScreen();});
        }else{
            addIcon(header,"back","Назад",()->{rememberDraft();closeComposer();action("back");});
            header.addView(deviceAvatar(composerKey,state.optString("name"),state.optInt("icon",1)),new LinearLayout.LayoutParams(dp(40),dp(40)));
            LinearLayout info=column();info.setPadding(dp(10),0,0,0);title=heading(state.optString("name"));title.setSingleLine(true);title.setEllipsize(android.text.TextUtils.TruncateAt.END);subtitle=label(state.optBoolean("online")?"●  В сети":"●  Не в сети",12,state.optBoolean("online")?accent():muted());info.addView(title);info.addView(subtitle);header.addView(info,new LinearLayout.LayoutParams(0,-2,1));addIcon(header,"folder","Файлы чата",()->{rememberDraft();closeComposer();search="";action("gallery","value",true);});addIcon(header,"more","Меню чата",()->chatMenu());
        }
        pickHeader=horizontal();pickHeader.setPadding(dp(6),dp(4),dp(6),dp(4));pickHeader.setVisibility(View.GONE);root.addView(pickHeader,1,new LinearLayout.LayoutParams(-1,dp(60)));
        list=new ListView(this);list.setDivider(null);list.setDividerHeight(0);list.setCacheColorHint(Color.TRANSPARENT);list.setClipToPadding(false);list.setPadding(dp(9),dp(3),dp(9),dp(4));list.setVerticalScrollBarEnabled(false);list.setItemsCanFocus(true);list.setSelector(new android.graphics.drawable.ColorDrawable(Color.TRANSPARENT));
        list.setStackFromBottom("chat".equals(screen));list.setTranscriptMode("chat".equals(screen)?ListView.TRANSCRIPT_MODE_NORMAL:ListView.TRANSCRIPT_MODE_DISABLED);
        rows=new Rows();list.setAdapter(rows);root.addView(list,new LinearLayout.LayoutParams(-1,0,1));
        if("chat".equals(screen)){buildComposer();list.addOnLayoutChangeListener((v,a,b,c,d,oa,ob,oc,od)->{if(d<od&&rows!=null&&rows.getCount()>0&&list.getLastVisiblePosition()>=rows.getCount()-2)list.post(()->{if(list!=null&&rows!=null)list.setSelection(rows.getCount()-1);});});}
        if("gallery".equals(screen))buildFileComposer();
        refreshRows();updatePickHeader();
    }
    private void buildGalleryFilters(){
        HorizontalScrollView bar=new HorizontalScrollView(this);bar.setHorizontalScrollBarEnabled(false);
        LinearLayout filters=horizontal();filters.setPadding(dp(9),dp(2),dp(9),dp(5));bar.addView(filters);
        String[] keys={"","photo","video","audio","file"},names={"Все","Фото","Видео","Аудио","Файлы"};
        for(int i=0;i<keys.length;i++){final String key=keys[i];TextView chip=label(names[i],14,key.equals(galleryFilter)?outgoingInk():fg());chip.setPadding(dp(14),dp(10),dp(14),dp(10));chip.setGravity(Gravity.CENTER);chip.setBackground(rounded(key.equals(galleryFilter)?outgoing():surface(),18));LinearLayout.LayoutParams p=new LinearLayout.LayoutParams(-2,-2);p.rightMargin=dp(6);filters.addView(chip,p);chip.setOnClickListener(v->{galleryFilter=key;for(int z=0;z<filters.getChildCount();z++){TextView child=(TextView)filters.getChildAt(z);boolean selected=keys[z].equals(key);child.setBackground(rounded(selected?outgoing():surface(),18));child.setTextColor(selected?outgoingInk():fg());}refreshRows();});}
        root.addView(bar,new LinearLayout.LayoutParams(-1,-2));
    }
    private void searchDialog(){
        clearPicks();
        EditText e=new EditText(this);e.setSingleLine(true);e.setText(search);
        dialog().setTitle("Поиск").setView(e).setPositiveButton("Найти",(d,w)->{search=e.getText().toString().toLowerCase(java.util.Locale.ROOT);refreshRows();}).setNeutralButton("Сбросить",(d,w)->{search="";refreshRows();}).setNegativeButton("Отмена",null).show();
    }
    private void chatMenu(){
        String[] options={"Поиск по чату","Файлы","Тест скорости","Удалить чат","Настройки"};
        dialog().setItems(options,(d,w)->{switch(w){case 0:searchDialog();break;case 1:rememberDraft();closeComposer();search="";action("gallery","value",true);break;case 2:action("speed","peer",composerKey);break;case 3:confirm("Удалить локальную историю чата?",()->action("delete_chat","peer",composerKey));break;case 4:localSettings=true;buildScreen();break;}}).show();
    }
    private void confirm(String text,Runnable run){dialog().setMessage(text).setPositiveButton("Удалить",(d,w)->run.run()).setNegativeButton("Отмена",null).show();}
    private void settingsAdd(LinearLayout content,View view,int height){
        LinearLayout.LayoutParams p=new LinearLayout.LayoutParams(-1,height);p.bottomMargin=dp(10);content.addView(view,p);
    }
    private void settingsHeading(LinearLayout content,String title){
        TextView heading=label(title,21,fg());heading.setTypeface(android.graphics.Typeface.DEFAULT,android.graphics.Typeface.BOLD);heading.setPadding(0,dp(18),0,dp(10));settingsAdd(content,heading,-2);
    }
    private Button settingsButton(){
        Button b=new Button(this);b.setAllCaps(false);b.setTextSize(17);b.setTextColor(fg());b.setMinHeight(dp(54));b.setPadding(dp(12),dp(8),dp(12),dp(8));
        b.setBackgroundTintList(ColorStateList.valueOf(surface()));return b;
    }
    private Switch settingsSwitch(){
        Switch s=new Switch(this);s.setTextSize(18);s.setTextColor(fg());s.setMinHeight(dp(62));s.setPadding(dp(14),dp(10),dp(12),dp(10));s.setSwitchPadding(dp(14));s.setBackground(rounded(surface(),12));return s;
    }
    private void buildSettings(){
        ScrollView scroll=new ScrollView(this);LinearLayout content=column();content.setPadding(dp(20),dp(12),dp(20),dp(24));scroll.addView(content);root.addView(scroll,new LinearLayout.LayoutParams(-1,0,1));
        settingsHeading(content,"Тема");LinearLayout themes=horizontal();
        Button light=settingsButton();light.setText("Светлая");light.setEnabled(composerDark);light.setOnClickListener(v->action("theme","value",false));
        Button dark=settingsButton();dark.setText("Тёмная");dark.setEnabled(!composerDark);dark.setOnClickListener(v->action("theme","value",true));
        LinearLayout.LayoutParams first=new LinearLayout.LayoutParams(0,dp(54),1);first.rightMargin=dp(8);themes.addView(light,first);themes.addView(dark,new LinearLayout.LayoutParams(0,dp(54),1));settingsAdd(content,themes,dp(54));
        settingsHeading(content,"Устройство");EditText name=new EditText(this);name.setSingleLine(true);name.setTextSize(18);name.setPadding(dp(14),dp(8),dp(14),dp(8));name.setBackground(rounded(surface(),12));name.setTextColor(fg());name.setText(state.optString("device_name"));settingsAdd(content,name,dp(54));
        Button save=settingsButton();save.setText("Сохранить имя");save.setOnClickListener(v->action("settings","name",name.getText().toString()));settingsAdd(content,save,dp(54));
        settingsHeading(content,"Сообщения и файлы");
        Switch notifications=settingsSwitch();notifications.setText("Уведомления");notifications.setTextColor(fg());notifications.setChecked(EasyService.enabled(this));settingsAdd(content,notifications,-2);
        notifications.setOnCheckedChangeListener((v,on)->{getSharedPreferences("native-ui",MODE_PRIVATE).edit().putBoolean("notifications",on).apply();if(on)requestNotificationPermission();else{android.app.NotificationManager nm=getSystemService(android.app.NotificationManager.class);if(nm!=null){JSONArray devices=state.optJSONArray("devices");if(devices!=null)for(int i=0;i<devices.length();i++){JSONObject d=devices.optJSONObject(i);if(d!=null)EasyService.clearPeer(this,d.optString("id"));}}}});
        Switch background=settingsSwitch();background.setText("Работа в фоне");background.setTextColor(fg());background.setChecked(state.optBoolean("background"));settingsAdd(content,background,-2);background.setOnCheckedChangeListener((v,on)->action("settings","background",on));
        Switch accept=settingsSwitch();accept.setText("Автоматически принимать файлы");accept.setTextColor(fg());accept.setChecked(state.optBoolean("auto_accept"));settingsAdd(content,accept,-2);accept.setOnCheckedChangeListener((v,on)->action("settings","auto_accept",on));
        Switch open=settingsSwitch();open.setText("Открывать файлы нажатием");open.setChecked(singleOpen());settingsAdd(content,open,-2);open.setOnCheckedChangeListener((v,on)->{clearPicks();action("settings","open_on_click",on);});
        settingsHeading(content,"Скорость");Switch unlimited=settingsSwitch();unlimited.setText("Без ограничений");unlimited.setTextColor(fg());unlimited.setChecked(state.optBoolean("unlimited"));settingsAdd(content,unlimited,-2);
        EditText limit=new EditText(this);limit.setTextColor(fg());limit.setTextSize(18);limit.setPadding(dp(14),dp(8),dp(14),dp(8));limit.setBackground(rounded(surface(),12));limit.setInputType(android.text.InputType.TYPE_CLASS_NUMBER);limit.setText(String.valueOf(state.optInt("limit",100)));limit.setEnabled(!unlimited.isChecked());settingsAdd(content,limit,dp(54));
        unlimited.setOnCheckedChangeListener((v,on)->{limit.setEnabled(!on);action("settings","unlimited",on);});
        Button apply=settingsButton();apply.setText("Скорость, Мбит/с — сохранить");apply.setOnClickListener(v->{try{action("settings","limit",Math.max(1,Math.min(10000,Integer.parseInt(limit.getText().toString()))));}catch(Exception e){toast("Введите число от 1 до 10000");}});settingsAdd(content,apply,dp(54));
        TextView about=label("Интерком "+state.optString("version")+" · локальная сеть, трафик не зашифрован",14,muted());about.setPadding(0,dp(20),0,0);settingsAdd(content,about,-2);
    }
    private void buildComposer(){
        LinearLayout box=column();box.setBackgroundColor(bg());root.addView(box,new LinearLayout.LayoutParams(-1,-2));
        attachmentScroll=new HorizontalScrollView(this);attachmentScroll.setHorizontalScrollBarEnabled(false);attachmentStrip=horizontal();attachmentStrip.setPadding(dp(6),dp(6),0,0);attachmentScroll.addView(attachmentStrip,new android.widget.FrameLayout.LayoutParams(-2,-1));box.addView(attachmentScroll,new LinearLayout.LayoutParams(-1,dp(94)));
        attachmentCount=label("",12,muted());attachmentCount.setPadding(dp(12),dp(4),dp(12),0);box.addView(attachmentCount);preparationBar=new ProgressBar(this,null,android.R.attr.progressBarStyleHorizontal);preparationBar.setMax(100);preparationBar.setProgressTintList(ColorStateList.valueOf(accent()));LinearLayout.LayoutParams progressParams=new LinearLayout.LayoutParams(-1,dp(5));progressParams.setMargins(dp(12),dp(3),dp(12),dp(4));box.addView(preparationBar,progressParams);updatePreparation();
        LinearLayout input=horizontal();input.setGravity(Gravity.BOTTOM);input.setPadding(dp(3),dp(3),dp(3),dp(5));box.addView(input,new LinearLayout.LayoutParams(-1,-2));
        addIcon(input,"plus","Прикрепить файл",()->{rememberDraft();closeComposer();action("pick","peer",composerKey);});
        composer=new ImageEditText();composer.setTextSize(17);composer.setTextColor(fg());composer.setHintTextColor(muted());composer.setHint("Сообщение");composer.setBackground(rounded(surface(),22));composer.setPadding(dp(13),dp(10),dp(13),dp(10));composer.setMinHeight(dp(44));composer.setMaxLines(5);composer.setInputType(android.text.InputType.TYPE_CLASS_TEXT|android.text.InputType.TYPE_TEXT_FLAG_CAP_SENTENCES|android.text.InputType.TYPE_TEXT_FLAG_MULTI_LINE);composer.setImeOptions(android.view.inputmethod.EditorInfo.IME_FLAG_NO_EXTRACT_UI);composer.setFilters(new android.text.InputFilter[]{new android.text.InputFilter.LengthFilter(16000)});composer.setText(drafts.getOrDefault(composerKey,""));composer.setSelection(composer.length());
        composer.setOnFocusChangeListener((v,focus)->{if(focus&&list!=null&&rows!=null&&list.getLastVisiblePosition()>=rows.getCount()-2){list.postDelayed(()->{if(list!=null&&rows!=null&&composer!=null&&composer.hasFocus())list.setSelection(Math.max(0,rows.getCount()-1));},250);}});
        input.addView(composer,new LinearLayout.LayoutParams(0,-2,1));
        addIcon(input,"mic","Голосовое сообщение",()->{closeComposer();action("voice","peer",composerKey);});
        addIcon(input,"send","Отправить",()->submit());
        updateAttachmentCount();
    }
    private void chooseFilePeer(){
        JSONArray devices=state.optJSONArray("devices");
        if(devices==null||devices.length()==0){toast("Нет устройств");return;}
        String[] names=new String[devices.length()];for(int i=0;i<names.length;i++)names[i]=devices.optJSONObject(i).optString("name");
        dialog().setTitle("Кому отправить файлы?").setItems(names,(d,w)->{search="";galleryFilter="";action("open_files","peer",devices.optJSONObject(w).optString("id"));}).show();
    }
    private void buildFileComposer(){
        LinearLayout box=column();root.addView(box,new LinearLayout.LayoutParams(-1,-2));
        if(!filePeer().isEmpty()){
            attachmentScroll=new HorizontalScrollView(this);attachmentScroll.setHorizontalScrollBarEnabled(false);attachmentStrip=horizontal();attachmentStrip.setPadding(dp(6),dp(6),0,0);attachmentScroll.addView(attachmentStrip,new android.widget.FrameLayout.LayoutParams(-2,-1));box.addView(attachmentScroll,new LinearLayout.LayoutParams(-1,dp(94)));
            attachmentCount=label("",12,muted());attachmentCount.setPadding(dp(12),dp(4),dp(12),0);box.addView(attachmentCount);preparationBar=new ProgressBar(this,null,android.R.attr.progressBarStyleHorizontal);preparationBar.setMax(100);preparationBar.setProgressTintList(ColorStateList.valueOf(accent()));LinearLayout.LayoutParams progressParams=new LinearLayout.LayoutParams(-1,dp(5));progressParams.setMargins(dp(12),dp(3),dp(12),dp(4));box.addView(preparationBar,progressParams);updatePreparation();
        }
        LinearLayout buttons=horizontal();buttons.setPadding(dp(9),dp(4),dp(9),dp(7));box.addView(buttons);
        TextView add=label("+  Добавить файлы",16,fg());add.setGravity(Gravity.CENTER);add.setBackground(rounded(surface(),18));buttons.addView(add,new LinearLayout.LayoutParams(0,dp(46),1));add.setOnClickListener(v->{if(filePeer().isEmpty())chooseFilePeer();else action("pick","peer",composerKey);});
        if(!filePeer().isEmpty()){addIcon(buttons,"send","Отправить файлы",()->{if(importing>0||pickerPreparing){toast("Подготовка вложений…");return;}if(stagedImages.isEmpty())return;action("send","peer",composerKey,"text","","paths",new JSONArray(stagedImages));stagedImages.clear();stagedThumbs.clear();updateAttachmentCount();});updateAttachmentCount();}
    }
    private void submit(){
        if(composer==null)return;if(importing>0||pickerPreparing){toast("Подготовка вложений…");return;}
        String text=composer.getText().toString();
        if(text.trim().isEmpty()&&stagedImages.isEmpty())return;
        if(text.getBytes(java.nio.charset.StandardCharsets.UTF_8).length>32*1024){toast("Сообщение слишком длинное");return;}
        action("send","peer",composerKey,"text",text,"paths",new JSONArray(stagedImages));
        stagedImages.clear();stagedThumbs.clear();composer.setText("");drafts.remove(composerKey);updateAttachmentCount();
        if(list!=null&&rows!=null)list.setSelection(Math.max(0,rows.getCount()-1));
    }
    private void refreshRows(){
        if(rows==null||list==null)return;
        JSONArray source=state.optJSONArray("home".equals(screen)?"devices":"gallery".equals(screen)?"files":"messages");
        ArrayList<JSONObject> data=new ArrayList<>();
        if("chat".equals(screen)&&state.optBoolean("older")&&search.isEmpty()){try{data.add(new JSONObject().put("older",true));}catch(Exception ignored){}}
        if(source!=null)for(int i=0;i<source.length();i++){
            JSONObject row=source.optJSONObject(i);if(row==null)continue;
            if("gallery".equals(screen)&&!galleryFilter.isEmpty()&&(row.optJSONObject("content")==null||!galleryFilter.equals(row.optJSONObject("content").optString("kind"))))continue;
            if(!search.isEmpty()&&!row.toString().toLowerCase(java.util.Locale.ROOT).contains(search))continue;
            data.add(row);
        }
        if("gallery".equals(screen)&&galleryTiles&&!data.isEmpty()){
            ArrayList<JSONObject> grouped=new ArrayList<>();int cols=Math.max(2,Math.min(5,getResources().getDisplayMetrics().widthPixels/dp(155)));
            for(int i=0;i<data.size();i+=cols){JSONArray cells=new JSONArray();for(int k=i;k<Math.min(i+cols,data.size());k++)cells.put(data.get(k));try{grouped.add(new JSONObject().put("tiles",cells).put("columns",cols));}catch(Exception ignored){}}
            data=grouped;
        }
        if("gallery".equals(screen)&&state.optBoolean("files_older"))try{data.add(new JSONObject().put("more_files",true));}catch(Exception ignored){}
        if(data.isEmpty())try{data.add(new JSONObject().put("empty","home".equals(screen)?"Поиск устройств…":"gallery".equals(screen)?"Нет файлов":"Начните диалог"));}catch(Exception ignored){}
        String fingerprint=data.toString();if(fingerprint.equals(rows.fingerprint))return;
        if("chat".equals(screen)&&list.findFocus() instanceof TextView){TextView focused=(TextView)list.findFocus();if(focused.hasSelection()){if(!selectionRefreshPending){selectionRefreshPending=true;list.postDelayed(()->{selectionRefreshPending=false;if(!destroyed)refreshRows();},500);}return;}}
        int first=list.getFirstVisiblePosition(),top=list.getChildCount()>0?list.getChildAt(0).getTop():0;
        if(first<rows.items.size()&&rows.items.get(first).optBoolean("older")&&list.getChildCount()>1){first++;top=list.getChildAt(1).getTop();}
        String anchor=first<rows.items.size()?rowKey(rows.items.get(first)):"";
        boolean atEnd=rows.items.isEmpty()||list.getLastVisiblePosition()>=rows.items.size()-1;
        rows.items=data;rows.fingerprint=fingerprint;rows.notifyDataSetChanged();
        if("chat".equals(screen)&&atEnd)list.setSelection(data.size()-1);
        else if(!anchor.isEmpty()){for(int i=0;i<data.size();i++)if(rowKey(data.get(i)).equals(anchor)){list.setSelectionFromTop(i,top);break;}}
    }
    private String rowKey(JSONObject row){return row.optString("stamp",row.optString("id",row.toString()));}
    private final class Rows extends BaseAdapter{
        ArrayList<JSONObject> items=new ArrayList<>();String fingerprint="";
        @Override public int getCount(){return items.size();}
        @Override public Object getItem(int i){return items.get(i);}
        @Override public long getItemId(int i){return rowKey(items.get(i)).hashCode();}
        @Override public boolean hasStableIds(){return false;}
        @Override public View getView(int i,View old,android.view.ViewGroup parent){
            JSONObject data=items.get(i);String tag=screen+":"+singleOpen()+":"+data.toString();
            if(old!=null&&tag.equals(old.getTag())){paintPicks(old);return old;}
            View v=data.has("empty")?emptyRow(data.optString("empty")):data.optBoolean("older")?olderRow():data.optBoolean("more_files")?moreFilesRow():data.has("tiles")?tileRow(data):"home".equals(screen)?deviceRow(data):"gallery".equals(screen)?fileCard(data,false):messageRow(data,false);
            v.setTag(tag);return v;
        }
    }
    private View emptyRow(String text){TextView v=label(text,15,muted());v.setGravity(Gravity.CENTER);v.setPadding(dp(12),dp(20),dp(12),dp(20));return v;}
    private View moreFilesRow(){TextView v=label("Загрузить ещё файлы",14,accent());v.setPadding(dp(12),dp(15),dp(12),dp(15));v.setGravity(Gravity.CENTER);v.setOnClickListener(x->action("more_files"));return v;}
    private View olderRow(){TextView v=label("Загрузить предыдущие сообщения",14,accent());v.setPadding(dp(12),dp(15),dp(12),dp(15));v.setGravity(Gravity.CENTER);v.setOnClickListener(x->action("older"));return v;}
    private View deviceRow(JSONObject data){
        LinearLayout outer=column();outer.setPadding(0,dp(4),0,dp(4));LinearLayout row=horizontal();row.setPadding(dp(12),dp(10),dp(12),dp(10));row.setBackground(rounded(surface(),16));outer.addView(row,new LinearLayout.LayoutParams(-1,-2));
        row.addView(deviceAvatar(data.optString("id"),data.optString("name"),data.optInt("icon",1)),new LinearLayout.LayoutParams(dp(48),dp(48)));
        LinearLayout text=column();text.setPadding(dp(12),0,0,0);TextView name=heading(data.optString("name"));name.setSingleLine(true);name.setEllipsize(android.text.TextUtils.TruncateAt.END);text.addView(name);text.addView(label(data.optBoolean("online")?"●  В сети":"●  Не в сети",12,data.optBoolean("online")?accent():muted()));
        String last=data.optString("last");if(!last.isEmpty()){TextView preview=label(last,14,muted());preview.setSingleLine();preview.setEllipsize(android.text.TextUtils.TruncateAt.END);text.addView(preview);}row.addView(text,new LinearLayout.LayoutParams(0,-2,1));
        addIcon(row,"folder","Файлы "+data.optString("name"),()->{search="";galleryFilter="";action("open_files","peer",data.optString("id"));});
        row.setContentDescription("Чат "+data.optString("name"));row.setOnClickListener(v->{search="";action("open","peer",data.optString("id"));});row.setOnLongClickListener(v->{confirm("Удалить локальную историю чата?",()->action("delete_chat","peer",data.optString("id")));return true;});
        return outer;
    }
    private void messageAction(String op,JSONObject row){action(op,"peer",row.optString("peer"),"index",row.optInt("index"),"stamp",row.optString("stamp"));}
    private void messageMenu(JSONObject row,View anchor){
        PopupMenu p=new PopupMenu(this,anchor);JSONObject content=row.optJSONObject("content");boolean text=content!=null&&"text".equals(content.optString("kind"));
        if(text)p.getMenu().add("Копировать");
        else{p.getMenu().add("Сохранить как…");p.getMenu().add("Удалить файл");if(!row.isNull("error"))p.getMenu().add("Повторить");}
        p.getMenu().add("Удалить сообщение");
        p.setOnMenuItemClickListener(item->{String title=item.getTitle().toString();switch(title){case "Копировать":easyCopyText(content.optString("text"));break;case "Сохранить как…":messageAction("save_file",row);break;case "Повторить":messageAction("retry",row);break;case "Удалить файл":confirm("Удалить локальный файл и вложение?",()->messageAction("delete_file",row));break;default:confirm("Удалить сообщение на этом устройстве?",()->messageAction("delete",row));}return true;});p.show();
    }
    private String fileSize(long len){if(len<1024)return len+" Б";if(len<1048576)return String.format(java.util.Locale.ROOT,"%.1f КБ",len/1024.0);return String.format(java.util.Locale.ROOT,"%.2f МБ",len/1048576.0);}
    private View tileRow(JSONObject row){
        LinearLayout line=horizontal();line.setGravity(Gravity.TOP);JSONArray cells=row.optJSONArray("tiles");int cols=row.optInt("columns",2);
        for(int i=0;i<cols;i++){View cell=i<cells.length()?fileCard(cells.optJSONObject(i),true):new View(this);line.addView(cell,new LinearLayout.LayoutParams(0,-2,1));}
        return line;
    }
    private View fileCard(JSONObject data,boolean tile){
        JSONObject content=data.optJSONObject("content");if(content==null)return emptyRow("");
        String kind=content.optString("kind"),name=content.optString("name");
        LinearLayout outer=column();outer.setPadding(dp(3),dp(4),dp(3),dp(4));
        LinearLayout card=new PickBox(data,surface(),13);card.setOrientation(tile?LinearLayout.VERTICAL:LinearLayout.HORIZONTAL);card.setGravity(Gravity.CENTER_VERTICAL);card.setPadding(dp(8),dp(8),dp(8),dp(8));outer.addView(card,new LinearLayout.LayoutParams(-1,-2));
        int size=tile?dp(100):dp(58);
        if("photo".equals(kind)||"video".equals(kind)){
            ImageView image=new ImageView(this);image.setScaleType(ImageView.ScaleType.CENTER_CROP);image.setBackground(rounded(bg(),8));image.setClipToOutline(true);card.addView(image,new LinearLayout.LayoutParams(tile?-1:size,size));
            loadFileThumb(image,content.optString("path"),"video".equals(kind));image.setContentDescription(name);image.setOnClickListener(v->rowTap(data));image.setOnLongClickListener(v->rowHold(data));
        }else{
            TextView mark=label("audio".equals(kind)?"♫":extension(name),tile?21:15,accent());mark.setGravity(Gravity.CENTER);mark.setBackground(rounded(bg(),10));card.addView(mark,new LinearLayout.LayoutParams(tile?-1:size,size));
        }
        LinearLayout detail=column();detail.setPadding(tile?0:dp(10),tile?dp(8):0,0,0);card.addView(detail,tile?new LinearLayout.LayoutParams(-1,-2):new LinearLayout.LayoutParams(0,-2,1));
        TextView filename=label(name,15,fg());filename.setMaxLines(tile?2:3);if(tile)filename.setMinLines(2);filename.setEllipsize(android.text.TextUtils.TruncateAt.END);detail.addView(filename,new LinearLayout.LayoutParams(-1,-2));
        detail.addView(label(fileSize(content.optLong("len"))+(data.optBoolean("mine")?" · ↑":" · ↓"),12,muted()));
        if(filePeer().isEmpty()){JSONArray devices=state.optJSONArray("devices");if(devices!=null)for(int z=0;z<devices.length();z++){JSONObject device=devices.optJSONObject(z);if(device!=null&&device.optString("id").equals(data.optString("peer"))){TextView owner=label(device.optString("name"),11,muted());owner.setSingleLine(true);owner.setEllipsize(android.text.TextUtils.TruncateAt.END);detail.addView(owner);break;}}}
        if(data.optBoolean("pending"))detail.addView(label(data.isNull("error")?"Ожидает отправки":"Ошибка передачи",11,accent()));
        if(data.has("progress")&&!data.isNull("progress")){ProgressBar progress=new ProgressBar(this,null,android.R.attr.progressBarStyleHorizontal);progress.setMax(100);progress.setProgress(data.optInt("progress"));detail.addView(progress,new LinearLayout.LayoutParams(-1,dp(4)));}
        card.setOnClickListener(v->rowTap(data));card.setOnLongClickListener(v->rowHold(data));return outer;
    }
    private String extension(String name){int dot=name.lastIndexOf('.');return dot>=0&&name.length()-dot<=8?name.substring(dot+1).toUpperCase(java.util.Locale.ROOT):"ФАЙЛ";}
    private void loadFileThumb(ImageView view,String path,boolean video){
        view.setTag(path);String key="file:"+path;android.graphics.Bitmap cached=imageCache.get(key);if(cached!=null){view.setImageBitmap(cached);return;}
        try{thumbnails.execute(()->{
            android.graphics.Bitmap b=null;
            try{if(video){android.media.MediaMetadataRetriever mm=new android.media.MediaMetadataRetriever();try{mm.setDataSource(path);if(android.os.Build.VERSION.SDK_INT>=27)b=mm.getScaledFrameAtTime(0,android.media.MediaMetadataRetriever.OPTION_CLOSEST_SYNC,240,160);else b=mm.getFrameAtTime();}finally{mm.release();}}
            else{android.graphics.BitmapFactory.Options o=new android.graphics.BitmapFactory.Options();o.inJustDecodeBounds=true;android.graphics.BitmapFactory.decodeFile(path,o);o.inSampleSize=1;while(Math.max(o.outWidth,o.outHeight)/o.inSampleSize>320)o.inSampleSize*=2;o.inJustDecodeBounds=false;b=android.graphics.BitmapFactory.decodeFile(path,o);}
            }catch(Exception ignored){}
            if(b!=null)imageCache.put(key,b);final android.graphics.Bitmap result=b;runOnUiThread(()->{if(!destroyed&&path.equals(view.getTag())&&result!=null)view.setImageBitmap(result);});
        });}catch(java.util.concurrent.RejectedExecutionException ignored){}
    }
    private View messageRow(JSONObject data,boolean gallery){
        JSONObject content=data.optJSONObject("content");if(content==null)return emptyRow("");
        boolean mine=data.optBoolean("mine"),photo="photo".equals(content.optString("kind")),video="video".equals(content.optString("kind")),text="text".equals(content.optString("kind"));
        LinearLayout outer=column();outer.setGravity(gallery?Gravity.LEFT:mine?Gravity.RIGHT:Gravity.LEFT);outer.setPadding(0,dp(3),0,dp(3));
        int max=Math.max(dp(120),Math.min(dp(420),getResources().getDisplayMetrics().widthPixels*78/100));
        LinearLayout bubble=new PickBox(data,photo||video?Color.TRANSPARENT:mine?outgoing():surface(),15);bubble.setOrientation(LinearLayout.VERTICAL);bubble.setPadding(dp(9),dp(7),dp(9),dp(5));bubble.setOnClickListener(v->rowTap(data));bubble.setOnLongClickListener(v->rowHold(data));
        int ink=mine?outgoingInk():fg();
        TextView measure=label(text?content.optString("text"):content.optString("name"),text?17:16,ink);
        int desired=(int)Math.ceil(android.text.Layout.getDesiredWidth(measure.getText(),measure.getPaint()))+dp(text?18:42);
        int bubbleWidth=photo||video?max:Math.min(max,Math.max(dp(112),desired));
        outer.addView(bubble,new LinearLayout.LayoutParams(bubbleWidth,-2));
        if(text){
            TextView message=label(content.optString("text"),17,ink);message.setMaxWidth(bubbleWidth-dp(18));message.setTextIsSelectable(!singleOpen());message.setLongClickable(true);if(singleOpen())message.setOnLongClickListener(v->rowHold(data));message.setIncludeFontPadding(true);message.setMaxLines(Integer.MAX_VALUE);message.setHorizontallyScrolling(false);message.setHighlightColor(composerDark?0xff679964:0xffb2d49a);message.setTextDirection(View.TEXT_DIRECTION_FIRST_STRONG);message.setOnClickListener(v->{if(textSelectionMode==null)rowTap(data);});message.setCustomSelectionActionModeCallback(new ActionMode.Callback(){
                @Override public boolean onCreateActionMode(ActionMode mode,Menu menu){picked.clear();updatePickHeader();textSelectionMode=mode;menu.add(0,999,50,"Выбрать сообщение");return true;}
                @Override public boolean onPrepareActionMode(ActionMode mode,Menu menu){return false;}
                @Override public boolean onActionItemClicked(ActionMode mode,MenuItem item){if(item.getItemId()!=999)return false;mode.finish();togglePick(data);return true;}
                @Override public void onDestroyActionMode(ActionMode mode){if(textSelectionMode==mode)textSelectionMode=null;}
            });bubble.addView(message,new LinearLayout.LayoutParams(-1,-2));
        }else if(photo||video){
            ImageView image=new ImageView(this);image.setScaleType(ImageView.ScaleType.FIT_CENTER);image.setAdjustViewBounds(true);image.setMaxWidth(max);image.setMaxHeight(dp(270));image.setMinimumHeight(dp(72));bubble.addView(image,new LinearLayout.LayoutParams(max-dp(18),dp(180)));
            loadMedia(image,content.optString("path"),video,max-dp(18));
            image.setContentDescription(content.optString("name"));image.setOnClickListener(v->rowTap(data));image.setOnLongClickListener(v->rowHold(data));
        }else{
            TextView file=label(("audio".equals(content.optString("kind"))?"♫  ":"▤  ")+content.optString("name"),16,ink);file.setMaxWidth(bubbleWidth-dp(18));file.setMaxLines(Integer.MAX_VALUE);file.setHorizontallyScrolling(false);file.setOnClickListener(v->rowTap(data));file.setOnLongClickListener(v->rowHold(data));bubble.addView(file,new LinearLayout.LayoutParams(-1,-2));
            bubble.addView(label(fileSize(content.optLong("len")),12,ink));
        }
        if(data.has("progress")&&!data.isNull("progress")){ProgressBar progress=new ProgressBar(this,null,android.R.attr.progressBarStyleHorizontal);progress.setMax(100);progress.setProgress(data.optInt("progress"));progress.setProgressTintList(ColorStateList.valueOf(accent()));bubble.addView(progress,new LinearLayout.LayoutParams(-1,dp(4)));}
        if(!data.isNull("error")){TextView error=label(data.optString("error"),12,muted());error.setMaxWidth(bubbleWidth-dp(18));bubble.addView(error);}
        LinearLayout meta=horizontal();meta.setGravity(Gravity.RIGHT|Gravity.CENTER_VERTICAL);
        String time=new java.text.SimpleDateFormat("HH:mm",java.util.Locale.getDefault()).format(new java.util.Date(data.optLong("time")*1000L));
        TextView stamp=label(time+(mine?(data.optBoolean("pending")?"  ◷":"  ✓✓"):""),11,photo||video?muted():ink);stamp.setGravity(Gravity.RIGHT);meta.addView(stamp,new LinearLayout.LayoutParams(-2,-2));
        LinearLayout.LayoutParams metaParams=new LinearLayout.LayoutParams(-2,-2);metaParams.gravity=Gravity.RIGHT;bubble.addView(meta,metaParams);
        return outer;
    }
    private void loadMedia(ImageView image,String path,boolean video,int width){
        image.setTag(path);
        android.graphics.Bitmap cached=imageCache.get(path);
        if(cached!=null){showBitmap(image,cached,width);return;}
        try{thumbnails.execute(()->{
            android.graphics.Bitmap bmp=null;Drawable drawable=null;
            try{
                if(video){android.media.MediaMetadataRetriever mm=new android.media.MediaMetadataRetriever();try{mm.setDataSource(path);if(android.os.Build.VERSION.SDK_INT>=27)bmp=mm.getScaledFrameAtTime(0,android.media.MediaMetadataRetriever.OPTION_CLOSEST_SYNC,320,180);else bmp=mm.getFrameAtTime();}finally{mm.release();}}
                else if(android.os.Build.VERSION.SDK_INT>=28){
                    drawable=android.graphics.ImageDecoder.decodeDrawable(android.graphics.ImageDecoder.createSource(new File(path)),(decoder,info,source)->{
                        int w=info.getSize().getWidth(),h=info.getSize().getHeight();float scale=Math.min(1f,480f/Math.max(1,Math.max(w,h)));decoder.setTargetSize(Math.max(1,Math.round(w*scale)),Math.max(1,Math.round(h*scale)));
                    });
                    if(drawable instanceof BitmapDrawable){bmp=((BitmapDrawable)drawable).getBitmap();drawable=null;}
                }else{android.graphics.BitmapFactory.Options o=new android.graphics.BitmapFactory.Options();o.inJustDecodeBounds=true;android.graphics.BitmapFactory.decodeFile(path,o);o.inSampleSize=1;while(Math.max(o.outWidth,o.outHeight)/o.inSampleSize>480)o.inSampleSize*=2;o.inJustDecodeBounds=false;bmp=android.graphics.BitmapFactory.decodeFile(path,o);}
            }catch(Exception e){android.util.Log.w("Easy","Preview",e);}
            if(bmp!=null)imageCache.put(path,bmp);
            final android.graphics.Bitmap result=bmp;final Drawable anim=drawable;
            runOnUiThread(()->{if(destroyed||!path.equals(image.getTag()))return;if(result!=null)showBitmap(image,result,width);else if(anim!=null){image.setImageDrawable(anim);resizeMedia(image,anim.getIntrinsicWidth(),anim.getIntrinsicHeight(),width);if(anim instanceof Animatable){Animatable a=(Animatable)anim;if(image.isAttachedToWindow())a.start();image.addOnAttachStateChangeListener(new View.OnAttachStateChangeListener(){public void onViewAttachedToWindow(View v){a.start();}public void onViewDetachedFromWindow(View v){a.stop();}});}}});
        });}catch(java.util.concurrent.RejectedExecutionException ignored){}
    }
    private void showBitmap(ImageView image,android.graphics.Bitmap bitmap,int width){image.setImageBitmap(bitmap);resizeMedia(image,bitmap.getWidth(),bitmap.getHeight(),width);}
    private void resizeMedia(ImageView image,int w,int h,int width){if(w<=0||h<=0)return;float scale=Math.min((float)width/w,(float)dp(270)/h);image.setLayoutParams(new LinearLayout.LayoutParams(Math.max(dp(48),Math.round(w*scale)),Math.max(dp(48),Math.round(h*scale))));}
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
    private void discardStaged(){
        for(String path:stagedImages){File f=new File(path);f.delete();File p=f.getParentFile();if(p!=null)p.delete();}
        stagedImages.clear();stagedThumbs.clear();
    }
    public void easyStageFiles(String key,String json){
        runOnUiThread(()->{
            finishPreparation();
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
    private void updatePreparation(){
        if(attachmentCount==null||preparationBar==null)return;
        boolean show=pickerPreparing&&!preparationName.isEmpty();attachmentCount.setVisibility(show?View.VISIBLE:View.GONE);preparationBar.setVisibility(show?View.VISIBLE:View.GONE);
        if(show){attachmentCount.setText("Подготовка: "+preparationName+(preparationPercent<0?"":" · "+preparationPercent+"%"));preparationBar.setIndeterminate(preparationPercent<0);if(preparationPercent>=0)preparationBar.setProgress(preparationPercent);}
    }
    private void reportPreparation(String request,String name,int progress){runOnUiThread(()->{if(!destroyed&&pickerPreparing&&request.equals(token)){preparationName=name;preparationPercent=progress;updatePreparation();}});}
    private void finishPreparation(){pickerPreparing=false;preparationName="";preparationPercent=-1;updatePreparation();}
    private long documentSize(Uri uri){try(Cursor cursor=getContentResolver().query(uri,new String[]{OpenableColumns.SIZE},null,null,null)){if(cursor!=null&&cursor.moveToFirst()&&!cursor.isNull(0))return cursor.getLong(0);}catch(Exception ignored){}return -1;}
    private void copyForPicker(String request,String name,long expected,boolean gif,InputStream in,OutputStream out)throws IOException{
        if(in==null||out==null)throw new IOException("Unable to open document");
        long total=0,last=0;
        boolean large=!gif&&expected>=LARGE_IMPORT;
        reportPreparation(request,large?name:"",large?0:-1);
        byte[] buffer=new byte[256*1024];
        for(int n;(n=in.read(buffer))!=-1;){total+=n;if(total>MAX)throw new IOException("File exceeds 64 GiB");out.write(buffer,0,n);
            if(!gif&&total>=LARGE_IMPORT)large=true;
            long now=android.os.SystemClock.elapsedRealtime();if(large&&now-last>=100){last=now;reportPreparation(request,name,expected>0?(int)Math.min(99,total*100/expected):-1);}
        }
        out.flush();if(large)reportPreparation(request,name,100);
    }
    private void updateAttachmentCount(){
        if(attachmentCount==null||attachmentStrip==null||attachmentScroll==null)return;
        int n=stagedImages.size();
        updatePreparation();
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
        if(list!=null&&rows!=null&&list.getLastVisiblePosition()>=rows.getCount()-1)list.post(()->{if(list!=null&&rows!=null&&rows.getCount()>0)list.setSelection(rows.getCount()-1);});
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
            if(destroyed||currentActivity!=this)return;
            Intent service = new Intent(this, EasyService.class);
            if (!"1".equals(enabled)) { stopService(service); return; }
            try {
                if (android.os.Build.VERSION.SDK_INT >= 26) startForegroundService(service); else startService(service);
            } catch (Exception e) { android.util.Log.e("Easy", "Background start failed", e); }
        });
    }

    public void easyPick(String request) {
        runOnUiThread(() -> {
            closeComposer();
            if (busy||pickerPreparing) { finishResult(request, null, "Another file operation is active"); return; }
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
        if(requestCode==PICK){pickerPreparing=true;preparationName="";preparationPercent=-1;updatePreparation();}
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
                        long expected=documentSize(uri);
                        boolean gif=name.toLowerCase(java.util.Locale.ROOT).endsWith(".gif")||"image/gif".equalsIgnoreCase(getContentResolver().getType(uri));
                        reportPreparation(request,!gif&&expected>=LARGE_IMPORT?name:"",!gif&&expected>=LARGE_IMPORT?0:-1);
                        try (InputStream in = getContentResolver().openInputStream(uri);
                             OutputStream out = new FileOutputStream(dest)) { copyForPicker(request,name,expected,gif,in,out); }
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
        runOnUiThread(() -> { if (request.equals(token)) { token = null; source = null; busy = false;if(error!=null||files==null||files.length()==0)finishPreparation(); } });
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
