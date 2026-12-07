package org.easy.lan;

import android.app.*;
import android.content.*;
import android.os.*;
import java.io.File;
import java.util.HashSet;
import java.util.Arrays;

public final class EasyService extends Service {
    private static final String RUN = "easy_background", MSG = "easy_messages";
    private final Handler handler = new Handler(Looper.getMainLooper());
    private final HashSet<String> seen = new HashSet<>();
    private boolean running;
    private PowerManager.WakeLock wake;
    private final Runnable scan = new Runnable() {
        public void run() {
            if (!running) return;
            if (!EasyActivity.visible) {
                String[] names = new File(getFilesDir(), "inbox").list((d,n) -> n.endsWith(".json"));
                if (names != null) {
                    seen.retainAll(Arrays.asList(names));
                    int count = 0;
                    for (String name : names) if (seen.add(name)) count++;
                    if (count > 0) notifyInbox(names.length);
                }
            } else { seen.clear(); getSystemService(NotificationManager.class).cancel(82); }
            handler.postDelayed(this, 2000);
        }
    };
    @Override public void onCreate() {
        super.onCreate();
        NotificationManager nm = getSystemService(NotificationManager.class);
        if (Build.VERSION.SDK_INT >= 26) {
            nm.createNotificationChannel(new NotificationChannel(RUN, "Фоновая работа Easy", NotificationManager.IMPORTANCE_LOW));
            nm.createNotificationChannel(new NotificationChannel(MSG, "Сообщения Easy", NotificationManager.IMPORTANCE_DEFAULT));
        }
    }
    private Notification.Builder builder(String channel) {
        return Build.VERSION.SDK_INT >= 26 ? new Notification.Builder(this, channel) : new Notification.Builder(this);
    }
    private PendingIntent open() {
        Intent i = new Intent(this, EasyActivity.class).addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP | Intent.FLAG_ACTIVITY_SINGLE_TOP);
        return PendingIntent.getActivity(this, 0, i, PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE);
    }
    @Override public int onStartCommand(Intent intent, int flags, int id) {
        if (running) return START_NOT_STICKY;
        Notification n = builder(RUN).setSmallIcon(android.R.drawable.stat_notify_sync)
            .setContentTitle("Easy").setContentText("Локальная сеть · фоновый приём").setContentIntent(open()).setOngoing(true).build();
        startForeground(81, n);
        PowerManager pm = (PowerManager)getSystemService(POWER_SERVICE);
        wake = pm.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "Easy:receive");
        wake.acquire(60 * 60 * 1000L);
        running = true; handler.post(scan);
        return START_NOT_STICKY;
    }
    private void notifyInbox(int count) {
        try {
            Notification n = builder(MSG).setSmallIcon(android.R.drawable.stat_notify_chat)
                .setContentTitle("Easy · новые сообщения и файлы").setContentText("Новых элементов: " + count)
                .setContentIntent(open()).setAutoCancel(true).build();
            getSystemService(NotificationManager.class).notify(82, n);
        } catch (Exception e) { android.util.Log.w("Easy", "Notification unavailable", e); }
    }
    @Override public void onDestroy() {
        running = false; handler.removeCallbacksAndMessages(null);
        if (wake != null && wake.isHeld()) wake.release();
        stopForeground(true); super.onDestroy();
    }
    @Override public void onTaskRemoved(Intent root) { stopSelf(); super.onTaskRemoved(root); }
    @Override public IBinder onBind(Intent intent) { return null; }
}
