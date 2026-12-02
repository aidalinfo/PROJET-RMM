package fr.pulsemyit.rmm.spike;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.Intent;
import android.content.pm.ServiceInfo;
import android.graphics.Bitmap;
import android.graphics.PixelFormat;
import android.graphics.Rect;
import android.hardware.display.DisplayManager;
import android.hardware.display.VirtualDisplay;
import android.media.Image;
import android.media.ImageReader;
import android.media.projection.MediaProjection;
import android.media.projection.MediaProjectionManager;
import android.os.Handler;
import android.os.HandlerThread;
import android.os.IBinder;
import android.util.Log;
import android.view.WindowManager;
import java.io.ByteArrayOutputStream;
import java.nio.ByteBuffer;

/**
 * Service de premier plan (type mediaProjection) : capture l'écran par MediaProjection, en JPEG,
 * à la moitié de la définition et au plus 15 images par seconde, et sert le visualiseur.
 */
public class CaptureService extends Service {
    static final String EXTRA_RESULT_CODE = "result_code";
    static final String EXTRA_RESULT_DATA = "result_data";
    static final String ACTION_STOP = "fr.pulsemyit.rmm.spike.STOP";
    static volatile boolean running;

    private static final String TAG = "RmmSpike";
    private static final String CHANNEL = "capture";
    private static final long MIN_FRAME_INTERVAL_NS = 66_000_000L;
    private static final int JPEG_QUALITY = 60;

    private MediaProjection projection;
    private VirtualDisplay display;
    private ImageReader reader;
    private HandlerThread thread;
    private long lastFrame;

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        if (intent != null && ACTION_STOP.equals(intent.getAction())) {
            // « Arrêter » de la notification persistante.
            ControlService control = ControlService.instance;
            if (control != null) {
                control.endSession(SessionState.EndReason.USER);
            } else {
                stopSelf();
            }
            return START_NOT_STICKY;
        }
        if (running || intent == null) {
            return START_NOT_STICKY;
        }
        NotificationManager notifications = getSystemService(NotificationManager.class);
        notifications.createNotificationChannel(
                new NotificationChannel(CHANNEL, "Partage d'écran", NotificationManager.IMPORTANCE_LOW));
        PendingIntent stop = PendingIntent.getService(this, 0,
                new Intent(this, CaptureService.class).setAction(ACTION_STOP),
                PendingIntent.FLAG_IMMUTABLE);
        Notification notification = new Notification.Builder(this, CHANNEL)
                .setContentTitle("Écran partagé avec " + SessionState.technician)
                .setContentText(SessionState.viewOnlyRequested ? "Vue seule" : "Contrôle autorisé")
                .setSmallIcon(android.R.drawable.ic_menu_view)
                .setOngoing(true)
                .addAction(new Notification.Action.Builder(null, "Arrêter", stop).build())
                .build();
        startForeground(1, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION);

        int code = intent.getIntExtra(EXTRA_RESULT_CODE, 0);
        @SuppressWarnings("deprecation")
        Intent data = intent.getParcelableExtra(EXTRA_RESULT_DATA);
        projection = getSystemService(MediaProjectionManager.class).getMediaProjection(code, data);
        if (projection == null) {
            Log.e(TAG, "getMediaProjection a rendu null");
            stopSelf();
            return START_NOT_STICKY;
        }

        thread = new HandlerThread("capture");
        thread.start();
        Handler handler = new Handler(thread.getLooper());
        // Obligatoire avant createVirtualDisplay depuis Android 14.
        projection.registerCallback(new MediaProjection.Callback() {
            @Override
            public void onStop() {
                stopSelf();
            }
        }, handler);

        Rect bounds = getSystemService(WindowManager.class).getMaximumWindowMetrics().getBounds();
        FrameStore.screenWidth = bounds.width();
        FrameStore.screenHeight = bounds.height();
        int width = (bounds.width() / 2) & ~1;
        int height = (bounds.height() / 2) & ~1;
        FrameStore.captureWidth = width;
        FrameStore.captureHeight = height;
        int dpi = getResources().getDisplayMetrics().densityDpi / 2;

        reader = ImageReader.newInstance(width, height, PixelFormat.RGBA_8888, 2);
        reader.setOnImageAvailableListener(this::onImage, handler);
        display = projection.createVirtualDisplay("rmm-spike", width, height, dpi,
                DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR, reader.getSurface(), null, handler);

        running = true;
        Log.i(TAG, "capture " + width + "x" + height + " (écran " + bounds.width() + "x"
                + bounds.height() + ")");
        ControlService control = ControlService.instance;
        if (control != null) {
            control.onCaptureStarted();
        }
        return START_NOT_STICKY;
    }

    private void onImage(ImageReader source) {
        Image image = source.acquireLatestImage();
        if (image == null) {
            return;
        }
        try {
            long start = System.nanoTime();
            if (start - lastFrame < MIN_FRAME_INTERVAL_NS) {
                return;
            }
            lastFrame = start;
            Image.Plane plane = image.getPlanes()[0];
            ByteBuffer buffer = plane.getBuffer();
            int pixelStride = plane.getPixelStride();
            int rowPadding = plane.getRowStride() - pixelStride * image.getWidth();
            Bitmap padded = Bitmap.createBitmap(image.getWidth() + rowPadding / pixelStride,
                    image.getHeight(), Bitmap.Config.ARGB_8888);
            padded.copyPixelsFromBuffer(buffer);
            Bitmap frame = rowPadding == 0 ? padded
                    : Bitmap.createBitmap(padded, 0, 0, image.getWidth(), image.getHeight());
            ByteArrayOutputStream out = new ByteArrayOutputStream(64 * 1024);
            frame.compress(Bitmap.CompressFormat.JPEG, JPEG_QUALITY, out);
            if (frame != padded) {
                frame.recycle();
            }
            padded.recycle();
            FrameStore.publish(out.toByteArray(), System.nanoTime() - start);
        } finally {
            image.close();
        }
    }

    @Override
    public void onDestroy() {
        running = false;
        // Partage coupé par Android (icône de diffusion, verrouillage…) : la session se termine.
        ControlService control = ControlService.instance;
        if (control != null) {
            control.endSession(SessionState.EndReason.SYSTEM);
        }
        if (display != null) {
            display.release();
        }
        if (reader != null) {
            reader.close();
        }
        if (projection != null) {
            projection.stop();
        }
        if (thread != null) {
            thread.quitSafely();
        }
        FrameStore.clear();
        super.onDestroy();
    }

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }
}
