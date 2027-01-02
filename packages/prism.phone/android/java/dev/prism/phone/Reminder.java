package dev.prism.phone;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.Context;
import android.content.Intent;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Paint;
import android.graphics.Typeface;
import android.graphics.drawable.Icon;
import androidx.work.Worker;
import androidx.work.WorkerParameters;

/** Shows a notification when its time has come; the game does not have to run. */
public final class Reminder extends Worker {
    static final int NUMBER = 1;
    private static final String CHANNEL = "game";

    public Reminder(Context context, WorkerParameters parameters) {
        super(context, parameters);
    }

    @Override
    public Result doWork() {
        Context c = getApplicationContext();
        NotificationManager m = c.getSystemService(NotificationManager.class);
        if (!m.areNotificationsEnabled()) return Result.success();
        String name = c.getApplicationInfo().loadLabel(c.getPackageManager()).toString();
        m.createNotificationChannel(new NotificationChannel(CHANNEL, name, NotificationManager.IMPORTANCE_DEFAULT));

        String id = getInputData().getString("id");
        Intent open = c.getPackageManager().getLaunchIntentForPackage(c.getPackageName());
        // not the launcher's own intent: with that Android only brings the old task to the front, and the id is lost
        open = new Intent(Phone.OPENED).setComponent(open.getComponent()).putExtra(Phone.OPENED, id)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_SINGLE_TOP | Intent.FLAG_ACTIVITY_CLEAR_TOP);
        PendingIntent tap = PendingIntent.getActivity(
                c, id.hashCode(), open, PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
        String text = getInputData().getString("text");
        Notification n = new Notification.Builder(c, CHANNEL)
                .setSmallIcon(letter(name))
                .setContentTitle(getInputData().getString("title"))
                .setContentText(text)
                .setStyle(new Notification.BigTextStyle().bigText(text))
                .setContentIntent(tap)
                .setAutoCancel(true)
                .build();
        m.notify(id, NUMBER, n);
        return Result.success();
    }

    /** Android paints this icon in one colour: the picture of the app would be a white square, its first letter is not. */
    private static Icon letter(String name) {
        int size = 96;
        Bitmap b = Bitmap.createBitmap(size, size, Bitmap.Config.ARGB_8888);
        Paint p = new Paint(Paint.ANTI_ALIAS_FLAG);
        p.setColor(Color.WHITE);
        p.setTypeface(Typeface.DEFAULT_BOLD);
        p.setTextAlign(Paint.Align.CENTER);
        p.setTextSize(84);
        String s = name.isEmpty() ? "!" : name.substring(0, name.offsetByCodePoints(0, 1)).toUpperCase();
        new Canvas(b).drawText(s, size / 2f, size / 2f - (p.ascent() + p.descent()) / 2, p);
        return Icon.createWithBitmap(b);
    }
}
