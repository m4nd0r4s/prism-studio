package dev.prism.gestures;

import android.app.Activity;
import android.content.Context;
import android.hardware.Sensor;
import android.hardware.SensorEvent;
import android.hardware.SensorEventListener;
import android.hardware.SensorManager;
import android.hardware.display.DisplayManager;
import android.os.Handler;
import android.os.Looper;
import android.view.Display;
import android.view.Surface;

/** Which way is down for prism.gestures: in the directions of the screen, however it is turned. */
public final class Tilt implements SensorEventListener {
    private static final Tilt one = new Tilt();
    /** Right, up and towards the player, in m/s². */
    private static volatile float[] down;
    private static Display display;
    private static boolean on;

    private Tilt() {}

    /** False when the phone has no such sensor. */
    public static synchronized boolean listen(Activity a, boolean want) {
        SensorManager m = (SensorManager) a.getSystemService(Context.SENSOR_SERVICE);
        Sensor s = m.getDefaultSensor(Sensor.TYPE_GRAVITY);
        if (s == null) s = m.getDefaultSensor(Sensor.TYPE_ACCELEROMETER);
        if (s == null) return false;
        if (want == on) return true;
        on = want;
        if (want) {
            display = a.getSystemService(DisplayManager.class).getDisplay(Display.DEFAULT_DISPLAY);
            m.registerListener(one, s, SensorManager.SENSOR_DELAY_GAME, new Handler(Looper.getMainLooper()));
        } else {
            m.unregisterListener(one);
            down = null;
        }
        return true;
    }

    /** Empty until the sensor has said something. */
    public static float[] down() {
        float[] d = down;
        return d == null ? new float[0] : d;
    }

    @Override
    public void onSensorChanged(SensorEvent e) {
        float x = e.values[0];
        float y = e.values[1];
        float z = e.values[2];
        // the sensor counts from how the phone is built, not from how the picture stands on it
        switch (display.getRotation()) {
            case Surface.ROTATION_90: down = new float[] {-y, x, z}; break;
            case Surface.ROTATION_180: down = new float[] {-x, -y, z}; break;
            case Surface.ROTATION_270: down = new float[] {y, -x, z}; break;
            default: down = new float[] {x, y, z};
        }
    }

    @Override
    public void onAccuracyChanged(Sensor s, int accuracy) {}
}
