package org.easy.lan;

import android.app.*;
import android.content.*;
import android.os.*;
import java.io.*;
import java.util.*;
import org.json.*;

public final class EasyService extends Service {
    private static final String RUN="easy_background", MSG="easy_messages";
    private static final LinkedHashSet<String> notified=new LinkedHashSet<>();
    private HandlerThread scanThread;
    private Handler handler;
    private volatile boolean running;
    private PowerManager.WakeLock wake;
    public static boolean enabled(Context context){return context.getSharedPreferences("native-ui",Context.MODE_PRIVATE).getBoolean("notifications",true);}
    public static void channels(Context context){
        NotificationManager nm=context.getSystemService(NotificationManager.class);
        if(Build.VERSION.SDK_INT>=26&&nm!=null){
            nm.createNotificationChannel(new NotificationChannel(RUN,"Фоновый приём · Интерком",NotificationManager.IMPORTANCE_LOW));
            nm.createNotificationChannel(new NotificationChannel(MSG,"Сообщения и файлы · Интерком",NotificationManager.IMPORTANCE_HIGH));
        }
    }
    private static Notification.Builder builder(Context c,String channel){return Build.VERSION.SDK_INT>=26?new Notification.Builder(c,channel):new Notification.Builder(c);}
    private static PendingIntent open(Context context,String peer){
        Intent i=new Intent(context,EasyActivity.class).addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP|Intent.FLAG_ACTIVITY_SINGLE_TOP);
        if(!peer.isEmpty())i.putExtra("open_peer",peer);
        return PendingIntent.getActivity(context,peer.hashCode(),i,PendingIntent.FLAG_UPDATE_CURRENT|PendingIntent.FLAG_IMMUTABLE);
    }
    public static synchronized void notifyIncoming(Context context,String key,String peer,String sender,String body,boolean suppress){
        if(!notified.add(key))return;
        while(notified.size()>2048)notified.remove(notified.iterator().next());
        if(suppress||!enabled(context))return;
        if(Build.VERSION.SDK_INT>=33&&context.checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS)!=android.content.pm.PackageManager.PERMISSION_GRANTED)return;
        try{
            channels(context);
            Notification.Builder b=builder(context,MSG).setSmallIcon(android.R.drawable.stat_notify_chat)
                .setContentTitle(sender).setContentText(body).setStyle(new Notification.BigTextStyle().bigText(body))
                .setContentIntent(open(context,peer)).setAutoCancel(true).setCategory(Notification.CATEGORY_MESSAGE)
                .setVisibility(Notification.VISIBILITY_PRIVATE).setDefaults(Notification.DEFAULT_SOUND|Notification.DEFAULT_VIBRATE);
            context.getSystemService(NotificationManager.class).notify("peer:"+peer,82,b.build());
        }catch(Exception e){android.util.Log.w("Easy","Notification unavailable",e);}
    }
    public static void clearPeer(Context context,String peer){NotificationManager nm=context.getSystemService(NotificationManager.class);if(nm!=null)nm.cancel("peer:"+peer,82);}
    private final Runnable scan=new Runnable(){
        public void run(){
            if(!running)return;
            if(!EasyActivity.visible){
                File[] files=new File(getFilesDir(),"inbox").listFiles((d,n)->n.endsWith(".json"));
                if(files!=null){
                    Arrays.sort(files,(a,b)->Long.compare(a.lastModified(),b.lastModified()));
                    for(File file:files){
                        synchronized(EasyService.class){if(notified.contains(file.getName()))continue;}
                        try{
                            if(file.length()>1024*1024)continue;
                            ByteArrayOutputStream out=new ByteArrayOutputStream();
                            try(InputStream in=new FileInputStream(file)){byte[] b=new byte[8192];for(int n;(n=in.read(b))!=-1;)out.write(b,0,n);}
                            JSONObject item=new JSONObject(new String(out.toByteArray(),java.nio.charset.StandardCharsets.UTF_8));
                            JSONObject who=item.getJSONObject("peer").getJSONObject("who");
                            JSONObject content=item.getJSONObject("message").getJSONObject("content");
                            JSONObject attachment=content.optJSONObject("File");
                            String body=attachment==null?content.optString("Text","Новое сообщение"):"Файл: "+attachment.optString("name","Вложение");
                            notifyIncoming(EasyService.this,file.getName(),who.optString("id"),who.optString("name","Устройство"),body,false);
                        }catch(Exception ignored){}
                    }
                }
            }
            if(running&&handler!=null)handler.postDelayed(this,2000);
        }
    };
    @Override public void onCreate(){super.onCreate();channels(this);}
    @Override public int onStartCommand(Intent intent,int flags,int id){
        if(running)return START_NOT_STICKY;
        Notification n=builder(this,RUN).setSmallIcon(android.R.drawable.stat_notify_sync)
            .setContentTitle("Интерком").setContentText("Локальная сеть · фоновый приём").setContentIntent(open(this,"")).setOngoing(true).build();
        startForeground(81,n);
        PowerManager pm=(PowerManager)getSystemService(POWER_SERVICE);
        wake=pm.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK,"Easy:receive");wake.acquire(60*60*1000L);
        scanThread=new HandlerThread("Easy-inbox-notifications");scanThread.start();handler=new Handler(scanThread.getLooper());
        running=true;handler.post(scan);return START_NOT_STICKY;
    }
    @Override public void onDestroy(){running=false;if(handler!=null)handler.removeCallbacksAndMessages(null);if(scanThread!=null)scanThread.quitSafely();if(wake!=null&&wake.isHeld())wake.release();stopForeground(true);super.onDestroy();}
    @Override public void onTaskRemoved(Intent root){stopSelf();super.onTaskRemoved(root);}
    @Override public IBinder onBind(Intent intent){return null;}
}
