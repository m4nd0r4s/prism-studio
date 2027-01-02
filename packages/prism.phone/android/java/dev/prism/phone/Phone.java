package dev.prism.phone;

import android.Manifest;
import android.app.Activity;
import android.app.NotificationManager;
import android.content.ActivityNotFoundException;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.net.Uri;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.os.VibrationEffect;
import android.os.Vibrator;
import android.util.Log;
import android.view.WindowManager;
import androidx.work.Data;
import androidx.work.ExistingWorkPolicy;
import androidx.work.OneTimeWorkRequest;
import androidx.work.WorkManager;
import com.google.android.play.core.review.ReviewManager;
import com.google.android.play.core.review.ReviewManagerFactory;
import java.io.File;
import java.util.concurrent.TimeUnit;

/** What prism.phone asks of Android. The game calls from its own thread; windows are touched on the UI thread. */
public final class Phone {
    static final String TAG = "PrismPhone";
    /** In the intent that opens the game: the id of the notification that was tapped. */
    static final String OPENED = "prism.phone.opened";
    private static final String TAG_ALL = "prism.phone";
    private static final Handler ui = new Handler(Looper.getMainLooper());

    private Phone() {}

    /** kind: 0 light, 1 medium, 2 heavy. */
    public static void tap(Activity a, int kind) {
        if (Build.VERSION.SDK_INT >= 29) {
            int[] effects = {VibrationEffect.EFFECT_TICK, VibrationEffect.EFFECT_CLICK, VibrationEffect.EFFECT_HEAVY_CLICK};
            vibrate(a, VibrationEffect.createPredefined(effects[kind]));
        } else {
            vibrate(a, 10 + 15 * kind, 80 + 80 * kind);
        }
    }

    /** strength: 1 to 255. */
    public static void vibrate(Activity a, int milliseconds, int strength) {
        vibrate(a, VibrationEffect.createOneShot(milliseconds, strength));
    }

    private static void vibrate(Activity a, VibrationEffect effect) {
        Vibrator v = (Vibrator) a.getSystemService(Context.VIBRATOR_SERVICE);
        if (v != null && v.hasVibrator()) v.vibrate(effect);
    }

    // ---- notifications

    private static SharedPreferences memory(Context c) {
        return c.getSharedPreferences("prism.phone", Context.MODE_PRIVATE);
    }

    /** 0 not asked yet, 1 the question is on the screen, 2 allowed, 3 refused. */
    public static int notifications(Activity a) {
        NotificationManager m = a.getSystemService(NotificationManager.class);
        if (m.areNotificationsEnabled()) return 2;
        if (Build.VERSION.SDK_INT < 33) return 3;
        if (!memory(a).getBoolean("asked", false)) return 0;
        return a.hasWindowFocus() ? 3 : 1;
    }

    public static void askNotifications(Activity a) {
        if (Build.VERSION.SDK_INT < 33 || notifications(a) == 2) return;
        memory(a).edit().putBoolean("asked", true).apply();
        ui.post(() -> a.requestPermissions(new String[] {Manifest.permission.POST_NOTIFICATIONS}, 7301));
    }

    /** Android chooses the exact moment (it saves battery); it also happens after a restart of the phone. */
    public static void notifyIn(Activity a, String id, String title, String text, long seconds) {
        Data data = new Data.Builder().putString("id", id).putString("title", title).putString("text", text).build();
        OneTimeWorkRequest work = new OneTimeWorkRequest.Builder(Reminder.class)
                .setInputData(data)
                .setInitialDelay(seconds, TimeUnit.SECONDS)
                .addTag(TAG_ALL)
                .build();
        WorkManager.getInstance(a).enqueueUniqueWork(TAG_ALL + "/" + id, ExistingWorkPolicy.REPLACE, work);
    }

    public static void cancel(Activity a, String id) {
        WorkManager.getInstance(a).cancelUniqueWork(TAG_ALL + "/" + id);
        a.getSystemService(NotificationManager.class).cancel(id, Reminder.NUMBER);
    }

    public static void cancelAll(Activity a) {
        WorkManager.getInstance(a).cancelAllWorkByTag(TAG_ALL);
        a.getSystemService(NotificationManager.class).cancelAll();
    }

    /** The notification that opened the game, said once. */
    public static String openedBy(Activity a) {
        Intent i = a.getIntent();
        String id = i == null ? null : i.getStringExtra(OPENED);
        if (id == null) return "";
        i.removeExtra(OPENED);
        return id;
    }

    // ---- the screen, other apps, the store

    public static void keepAwake(Activity a, boolean on) {
        ui.post(() -> {
            if (on) {
                a.getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
            } else {
                a.getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
            }
        });
    }

    public static void openLink(Activity a, String url) {
        go(a, new Intent(Intent.ACTION_VIEW, Uri.parse(url)));
    }

    /** Where the picture to share is written. */
    public static String pictureFile(Activity a) {
        return Pictures.file(a).getAbsolutePath();
    }

    /** With the picture of {@link #pictureFile} when {@code picture}. */
    public static void share(Activity a, String text, boolean picture) {
        Intent send = new Intent(Intent.ACTION_SEND);
        if (!text.isEmpty()) send.putExtra(Intent.EXTRA_TEXT, text);
        if (picture) {
            File f = Pictures.file(a);
            Uri uri = Uri.parse("content://" + a.getPackageName() + ".pictures/" + f.lastModified() + ".png");
            send.setType("image/png");
            send.putExtra(Intent.EXTRA_STREAM, uri);
            send.setClipData(android.content.ClipData.newRawUri("", uri));
            send.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
        } else {
            send.setType("text/plain");
        }
        go(a, Intent.createChooser(send, null));
    }

    private static void go(Activity a, Intent intent) {
        ui.post(() -> {
            try {
                a.startActivity(intent);
            } catch (ActivityNotFoundException e) {
                Log.w(TAG, "no app for it: " + e.getMessage());
            }
        });
    }

    /** Google decides whether the stars are shown, and does not say. Only an app that came from the store has them. */
    public static void askReview(Activity a) {
        ReviewManager m = ReviewManagerFactory.create(a);
        m.requestReviewFlow().addOnCompleteListener(t -> {
            if (t.isSuccessful() && !a.isFinishing()) {
                m.launchReviewFlow(a, t.getResult());
            } else {
                Log.w(TAG, "no review now: " + t.getException());
            }
        });
    }
}
