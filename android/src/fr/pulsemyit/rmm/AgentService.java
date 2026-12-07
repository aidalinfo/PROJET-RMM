package fr.pulsemyit.rmm;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.pm.ServiceInfo;
import android.content.res.Configuration;
import android.graphics.PixelFormat;
import android.hardware.display.DisplayManager;
import android.hardware.display.VirtualDisplay;
import android.media.Image;
import android.media.ImageReader;
import android.media.projection.MediaProjection;
import android.media.projection.MediaProjectionManager;
import android.os.Build;
import android.os.Handler;
import android.os.HandlerThread;
import android.os.IBinder;
import android.os.Looper;
import android.os.PowerManager;
import android.util.DisplayMetrics;
import android.util.Log;
import android.view.Display;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

/**
 * Service de premier plan qui héberge le cœur Rust de l'agent et le garde relié à la passerelle.
 *
 * <p>Type {@code specialUse} en permanence (Android 14+) ; {@code mediaProjection} est ajouté
 * seulement pendant une capture acceptée par l'utilisateur, puis retiré. La capture passe par un
 * {@link ImageReader} RGBA_8888 en demi-définition, dont chaque image est remise au cœur par un
 * tampon direct ({@link Native#pushFrame}).
 *
 * <p>Pendant la capture, l'extinction de l'écran (verrouillage, bouton marche) coupe la session
 * ({@link Native#screenLocked}, ADR 0020) : rien n'est capturé ni rejoué sur un téléphone verrouillé.
 * Sans service d'accessibilité, ni bordure ni bulle ne peuvent s'afficher : une notification de
 * session de haute importance, avec « Arrêter », les remplace ({@link #refreshSessionSignal}).
 *
 * <p>Il reçoit aussi les événements du cœur ({@link Native#onEvent}) et les répartit : écran de
 * demande, superpositions, gestes, mise à jour.
 */
public class AgentService extends Service {
    static volatile AgentService instance;

    static final String CHANNEL_SERVICE = "agent";
    static final String CHANNEL_REQUEST = "request";
    static final String CHANNEL_UPDATE = "update";
    /** Session en cours sans bordure ni bulle (service d'accessibilité absent ou coupé). */
    static final String CHANNEL_SESSION = "session";
    static final int NOTIFICATION_SERVICE = 1;
    static final int NOTIFICATION_REQUEST = 2;
    static final int NOTIFICATION_UPDATE = 3;
    static final int NOTIFICATION_SESSION = 4;
    static final String ACTION_END_SESSION = "fr.pulsemyit.rmm.END_SESSION";

    private static final String TAG = "RmmAgent";
    /** Au-delà, la capture est faite en demi-définition (1080×2400 → 540×1200). */
    private static final int HALF_ABOVE = 1280;
    /** Cadence maximale des images remises au cœur. */
    private static final long MIN_FRAME_INTERVAL_NS = 33_000_000L;
    private static final long DEVICE_REFRESH_MS = 15 * 60_000L;

    private final Handler main = new Handler(Looper.getMainLooper());
    private final Runnable refreshDevice = new Runnable() {
        @Override
        public void run() {
            Device.publish(AgentService.this);
            main.postDelayed(this, DEVICE_REFRESH_MS);
        }
    };

    private MediaProjection projection;
    private VirtualDisplay display;
    private ImageReader reader;
    private HandlerThread captureThread;
    private Handler captureHandler;
    private long lastFrameNs;
    private int captureWidth;
    private int captureHeight;
    private boolean capturing;
    /** Extinction de l'écran pendant la capture : la session est coupée. */
    private final BroadcastReceiver screenOff = new BroadcastReceiver() {
        @Override
        public void onReceive(Context context, Intent intent) {
            if (Intent.ACTION_SCREEN_OFF.equals(intent.getAction())) {
                onScreenLocked();
            }
        }
    };
    private boolean screenOffRegistered;

    /** Démarre le service si le téléphone est enrôlé (ou en cours d'enrôlement). */
    static void start(Context context) {
        if (!Native.isConfigured(context.getFilesDir().getPath())) {
            return;
        }
        context.startForegroundService(new Intent(context, AgentService.class));
    }

    static void stop(Context context) {
        context.stopService(new Intent(context, AgentService.class));
    }

    @Override
    public void onCreate() {
        super.onCreate();
        instance = this;
        createChannels(this);
        goForeground(false);
        Device.publish(this);
        String error = Native.start(getFilesDir().getPath(), getCacheDir().getPath(), Updater.enabled(this));
        if (error != null && !error.isEmpty()) {
            Log.w(TAG, "agent non démarré : " + error);
            SessionState.link = "failed";
            SessionState.linkDetail = error;
            SessionState.changed();
        }
        Accessibility.publish(this);
        main.postDelayed(refreshDevice, DEVICE_REFRESH_MS);
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        if (intent != null && ACTION_END_SESSION.equals(intent.getAction())) {
            Native.endSession();
        }
        return START_STICKY;
    }

    @Override
    public void onDestroy() {
        instance = null;
        main.removeCallbacks(refreshDevice);
        stopCapture();
        Native.stop();
        // Téléphone oublié ou agent arrêté : plus rien à activer (reposée au redémarrage).
        NotificationManager nm = getSystemService(NotificationManager.class);
        nm.cancel(Accessibility.NOTIFICATION_MISSING);
        nm.cancel(Accessibility.NOTIFICATION_REQUESTED);
        SessionState.link = "stopped";
        SessionState.idle();
        super.onDestroy();
    }

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }

    // --- Notification et type du service de premier plan ---------------------------------------

    static void createChannels(Context context) {
        NotificationManager nm = context.getSystemService(NotificationManager.class);
        nm.createNotificationChannel(new NotificationChannel(CHANNEL_SERVICE,
                context.getString(R.string.channel_service), NotificationManager.IMPORTANCE_LOW));
        nm.createNotificationChannel(new NotificationChannel(CHANNEL_REQUEST,
                context.getString(R.string.channel_request), NotificationManager.IMPORTANCE_HIGH));
        nm.createNotificationChannel(new NotificationChannel(CHANNEL_UPDATE,
                context.getString(R.string.channel_update), NotificationManager.IMPORTANCE_DEFAULT));
        nm.createNotificationChannel(new NotificationChannel(CHANNEL_SESSION,
                context.getString(R.string.channel_session), NotificationManager.IMPORTANCE_HIGH));
        Accessibility.createChannel(context);
    }

    private Notification notification() {
        PendingIntent open = PendingIntent.getActivity(this, 0,
                new Intent(this, MainActivity.class), PendingIntent.FLAG_IMMUTABLE);
        Notification.Builder builder = new Notification.Builder(this, CHANNEL_SERVICE)
                .setSmallIcon(android.R.drawable.ic_menu_view)
                .setOngoing(true)
                .setContentIntent(open);
        if (SessionState.active()) {
            builder.setContentTitle(getString(R.string.notif_sharing, SessionState.technician))
                    .setContentText(getString(SessionState.mode == SessionState.Mode.VIEW
                            ? R.string.notif_view_only : R.string.notif_control))
                    .addAction(stopAction());
        } else {
            builder.setContentTitle(getString(R.string.app_name))
                    .setContentText(getString(linkLabel(SessionState.link)));
        }
        return builder.build();
    }

    private Notification.Action stopAction() {
        return new Notification.Action.Builder(null, getString(R.string.stop),
                PendingIntent.getService(this, 1,
                        new Intent(this, AgentService.class).setAction(ACTION_END_SESSION),
                        PendingIntent.FLAG_IMMUTABLE)).build();
    }

    /**
     * Signal de session sans superposition : une session ouverte a toujours un signal visible et un
     * bouton d'arrêt. Sans service d'accessibilité (vue seule, ou service coupé en cours de
     * session), ni bordure ni bulle ne peuvent s'afficher : une notification de haute importance
     * (bandeau, persistante) les remplace. Retirée quand les superpositions reviennent ou à la fin.
     */
    void refreshSessionSignal() {
        NotificationManager nm = getSystemService(NotificationManager.class);
        if (!SessionState.active() || ControlService.instance != null) {
            nm.cancel(NOTIFICATION_SESSION);
            return;
        }
        PendingIntent open = PendingIntent.getActivity(this, 0,
                new Intent(this, MainActivity.class), PendingIntent.FLAG_IMMUTABLE);
        Notification n = new Notification.Builder(this, CHANNEL_SESSION)
                .setSmallIcon(android.R.drawable.ic_menu_view)
                .setContentTitle(getString(R.string.notif_sharing, SessionState.technician))
                .setContentText(getString(R.string.notif_session_no_overlay))
                .setCategory(Notification.CATEGORY_STATUS)
                .setOngoing(true)
                .setOnlyAlertOnce(true)
                .setContentIntent(open)
                .addAction(stopAction())
                .build();
        nm.notify(NOTIFICATION_SESSION, n);
    }

    /** Appelé par le service d'accessibilité quand il démarre ou s'arrête (fil principal). */
    static void accessibilityChanged() {
        AgentService service = instance;
        if (service != null) {
            service.refreshSessionSignal();
        }
    }

    static int linkLabel(String link) {
        switch (link) {
            case "online":
            case "enrolled":
                return R.string.link_online;
            case "connecting":
                return R.string.link_connecting;
            case "offline":
                return R.string.link_offline;
            case "failed":
                return R.string.link_failed;
            default:
                return R.string.link_stopped;
        }
    }

    /** (Re)passe au premier plan avec le type qui convient : specialUse, plus mediaProjection en capture. */
    private void goForeground(boolean capture) {
        Notification n = notification();
        if (Build.VERSION.SDK_INT >= 34) {
            int type = ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE;
            if (capture) {
                type |= ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION;
            }
            startForeground(NOTIFICATION_SERVICE, n, type);
        } else if (capture) {
            startForeground(NOTIFICATION_SERVICE, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION);
        } else {
            startForeground(NOTIFICATION_SERVICE, n);
        }
    }

    private void refreshNotification() {
        getSystemService(NotificationManager.class).notify(NOTIFICATION_SERVICE, notification());
    }

    // --- Événements du cœur ------------------------------------------------------------------

    void dispatch(String json) {
        try {
            JSONObject event = new JSONObject(json);
            switch (event.getString("type")) {
                case "status":
                    SessionState.link = event.getString("state");
                    SessionState.linkDetail = event.optString("detail", null);
                    refreshNotification();
                    SessionState.changed();
                    break;
                case "session_request":
                    SessionState.requested(event.getLong("request"), event.getString("operator"),
                            event.getBoolean("view_only"), event.getLong("timeout_secs"));
                    showRequest();
                    break;
                case "session_cancelled":
                    if (event.getLong("request") == SessionState.request) {
                        cancelRequest();
                    }
                    break;
                case "session_started":
                    onSessionStarted(event.getBoolean("view_only"));
                    break;
                case "session_ended":
                    onSessionEnded(event.getString("reason"));
                    break;
                case "paused":
                    if (SessionState.active() && SessionState.mode != SessionState.Mode.VIEW) {
                        SessionState.mode = event.getBoolean("paused")
                                ? SessionState.Mode.PAUSED : SessionState.Mode.CONTROL;
                    }
                    withControl(ControlService::refreshOverlay);
                    SessionState.changed();
                    break;
                case "gesture":
                    onGesture(event.getJSONArray("points"), event.getLong("duration_ms"));
                    break;
                case "global":
                    withControl(c -> c.global(event.optString("action")));
                    break;
                case "text":
                    String text = event.getString("text");
                    // Compté seulement s'il est appliqué (récapitulatif 3f) : sans accessibilité, rien ne l'est.
                    withControl(c -> {
                        SessionState.texts++;
                        c.typeText(text);
                    });
                    break;
                case "key":
                    String key = event.getString("key");
                    withControl(c -> c.key(key));
                    break;
                case "operator_message":
                    SessionState.message = event.getString("text");
                    withControl(ControlService::showMessage);
                    break;
                case "accessibility_requested":
                    Accessibility.requested(this);
                    break;
                case "install":
                    Updater.install(this, event.getString("version"), event.getString("path"));
                    break;
                default:
                    Log.d(TAG, "événement inconnu ignoré");
            }
        } catch (JSONException e) {
            Log.w(TAG, "événement du cœur illisible", e);
        }
    }

    private interface ControlAction {
        void run(ControlService control);
    }

    private static void withControl(ControlAction action) {
        ControlService control = ControlService.instance;
        if (control != null) {
            action.run(control);
        }
    }

    private void onGesture(JSONArray points, long durationMs) throws JSONException {
        float[] xy = new float[points.length() * 2];
        for (int i = 0; i < points.length(); i++) {
            JSONArray p = points.getJSONArray(i);
            xy[2 * i] = (float) p.getDouble(0);
            xy[2 * i + 1] = (float) p.getDouble(1);
        }
        if (xy.length == 0) {
            return;
        }
        withControl(c -> {
            SessionState.gestures++;
            c.gesture(xy, durationMs);
        });
    }

    /** Écran 3c : lancé depuis le service d'accessibilité (exempté des limites de lancement en
     *  arrière-plan), et notification plein écran en secours. */
    private void showRequest() {
        NotificationManager nm = getSystemService(NotificationManager.class);
        PendingIntent open = PendingIntent.getActivity(this, 2,
                new Intent(this, RequestActivity.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
                PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
        boolean fullScreen = Build.VERSION.SDK_INT < 34 || nm.canUseFullScreenIntent();
        Notification.Builder builder = new Notification.Builder(this, CHANNEL_REQUEST)
                .setSmallIcon(android.R.drawable.ic_menu_view)
                .setContentTitle(getString(SessionState.viewOnlyRequested
                        ? R.string.request_title_view : R.string.request_title_control,
                        SessionState.technician))
                .setContentText(getString(R.string.request_touch))
                .setCategory(Notification.CATEGORY_CALL)
                .setOngoing(true)
                .setContentIntent(open);
        if (fullScreen) {
            builder.setFullScreenIntent(open, true);
        }
        nm.notify(NOTIFICATION_REQUEST, builder.build());
        Context launcher = ControlService.instance != null ? ControlService.instance : this;
        try {
            launcher.startActivity(new Intent(launcher, RequestActivity.class)
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_CLEAR_TOP));
        } catch (RuntimeException e) {
            Log.w(TAG, "demande : lancement direct refusé, reste la notification", e);
        }
    }

    /** La demande n'attend plus de réponse (délai, technicien parti). */
    void cancelRequest() {
        getSystemService(NotificationManager.class).cancel(NOTIFICATION_REQUEST);
        withControl(ControlService::hideHint);
        if (!SessionState.active()) {
            SessionState.idle();
        }
    }

    private void onSessionStarted(boolean viewOnly) {
        getSystemService(NotificationManager.class).cancel(NOTIFICATION_REQUEST);
        SessionState.startedAt = System.currentTimeMillis();
        SessionState.mode = viewOnly ? SessionState.Mode.VIEW : SessionState.Mode.CONTROL;
        withControl(c -> {
            c.hideHint();
            c.showSession();
        });
        refreshNotification();
        refreshSessionSignal();
        SessionState.changed();
    }

    private void onSessionEnded(String reason) {
        boolean wasActive = SessionState.active();
        boolean viewOnly = SessionState.mode == SessionState.Mode.VIEW;
        long duration = System.currentTimeMillis() - SessionState.startedAt;
        stopCapture();
        withControl(ControlService::hideAll);
        getSystemService(NotificationManager.class).cancel(NOTIFICATION_REQUEST);
        SessionState.idle();
        refreshNotification();
        refreshSessionSignal();
        if (!wasActive) {
            return;
        }
        SessionState.remember(this, viewOnly, duration);
        SessionState.EndReason why = "user".equals(reason) ? SessionState.EndReason.USER
                : "capture".equals(reason) ? SessionState.EndReason.CAPTURE
                : "locked".equals(reason) ? SessionState.EndReason.LOCKED
                : SessionState.EndReason.TECHNICIAN;
        Context launcher = ControlService.instance != null ? ControlService.instance : this;
        try {
            launcher.startActivity(new Intent(launcher, EndActivity.class)
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                    .putExtra(EndActivity.EXTRA_TECHNICIAN, SessionState.technician)
                    .putExtra(EndActivity.EXTRA_DURATION, duration)
                    .putExtra(EndActivity.EXTRA_REASON, why.name())
                    .putExtra(EndActivity.EXTRA_VIEW_ONLY, viewOnly)
                    .putExtra(EndActivity.EXTRA_GESTURES, SessionState.gestures)
                    .putExtra(EndActivity.EXTRA_TEXTS, SessionState.texts));
        } catch (RuntimeException e) {
            Log.w(TAG, "récapitulatif non affiché", e);
        }
    }

    // --- Capture -------------------------------------------------------------------------------

    /** Taille de l'écran (pixels réels, orientation courante). */
    @SuppressWarnings("deprecation")
    private int[] screenSize() {
        Display d = getSystemService(DisplayManager.class).getDisplay(Display.DEFAULT_DISPLAY);
        DisplayMetrics metrics = new DisplayMetrics();
        d.getRealMetrics(metrics);
        return new int[] {metrics.widthPixels, metrics.heightPixels, metrics.densityDpi};
    }

    /** Consentement de capture obtenu (3d) : premier plan en mediaProjection, puis capture. */
    void startCapture(int resultCode, Intent data) {
        if (capturing) {
            return;
        }
        try {
            // Android 14 : le type mediaProjection doit être actif AVANT getMediaProjection().
            goForeground(true);
            projection = getSystemService(MediaProjectionManager.class).getMediaProjection(resultCode, data);
        } catch (RuntimeException e) {
            Log.w(TAG, "projection refusée par le système", e);
            projection = null;
        }
        if (projection == null) {
            goForeground(false);
            Native.captureRefused();
            return;
        }
        captureThread = new HandlerThread("rmm-capture-java");
        captureThread.start();
        captureHandler = new Handler(captureThread.getLooper());
        // Obligatoire avant createVirtualDisplay depuis Android 14.
        projection.registerCallback(new MediaProjection.Callback() {
            @Override
            public void onStop() {
                main.post(() -> {
                    if (capturing) {
                        stopCapture();
                        Native.captureStopped();
                    }
                });
            }
        }, captureHandler);
        int[] size = captureSize();
        reader = newReader(size[0], size[1]);
        display = projection.createVirtualDisplay("rmm-agent", size[0], size[1], size[2],
                DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR, reader.getSurface(), null, captureHandler);
        capturing = true;
        Log.i(TAG, "capture " + size[0] + "x" + size[1]);
        Native.captureStarted(size[0], size[1]);
        // Diffusion du système : reçue même non exportée (exigé sur Android 14+ pour un récepteur
        // déclaré à l'exécution).
        IntentFilter off = new IntentFilter(Intent.ACTION_SCREEN_OFF);
        if (Build.VERSION.SDK_INT >= 33) {
            registerReceiver(screenOff, off, Context.RECEIVER_NOT_EXPORTED);
        } else {
            registerReceiver(screenOff, off);
        }
        screenOffRegistered = true;
        // Éteint entre le consentement et ici : la session est coupée tout de suite.
        if (!getSystemService(PowerManager.class).isInteractive()) {
            onScreenLocked();
        }
    }

    /**
     * Écran éteint (verrouillage) pendant la capture : le cœur coupe la session (plus aucun geste
     * admis, motif « verrouillage »), puis la capture s'arrête, sans attendre Android.
     */
    private void onScreenLocked() {
        if (!capturing) {
            return;
        }
        Log.i(TAG, "écran éteint : prise en main coupée");
        Native.screenLocked();
        stopCapture();
    }

    /** Taille capturée : moitié de l'écran au-delà de {@link #HALF_ABOVE}, dimensions paires. */
    private int[] captureSize() {
        int[] screen = screenSize();
        boolean half = Math.max(screen[0], screen[1]) > HALF_ABOVE;
        int w = (half ? screen[0] / 2 : screen[0]) & ~1;
        int h = (half ? screen[1] / 2 : screen[1]) & ~1;
        int dpi = half ? screen[2] / 2 : screen[2];
        captureWidth = w;
        captureHeight = h;
        return new int[] {w, h, dpi};
    }

    private ImageReader newReader(int width, int height) {
        ImageReader r = ImageReader.newInstance(width, height, PixelFormat.RGBA_8888, 2);
        r.setOnImageAvailableListener(this::onImage, captureHandler);
        return r;
    }

    private void onImage(ImageReader source) {
        Image image;
        try {
            image = source.acquireLatestImage();
        } catch (IllegalStateException e) {
            return;
        }
        if (image == null) {
            return;
        }
        try {
            long now = System.nanoTime();
            if (now - lastFrameNs < MIN_FRAME_INTERVAL_NS) {
                return;
            }
            lastFrameNs = now;
            Image.Plane plane = image.getPlanes()[0];
            Native.pushFrame(plane.getBuffer(), image.getWidth(), image.getHeight(), plane.getRowStride());
        } finally {
            image.close();
        }
    }

    /** Rotation : nouvelle surface à la nouvelle taille, sans redemander le consentement. */
    @Override
    public void onConfigurationChanged(Configuration config) {
        super.onConfigurationChanged(config);
        if (!capturing || display == null) {
            return;
        }
        int oldW = captureWidth;
        int oldH = captureHeight;
        int[] size = captureSize();
        if (size[0] == oldW && size[1] == oldH) {
            return;
        }
        ImageReader old = reader;
        reader = newReader(size[0], size[1]);
        display.resize(size[0], size[1], size[2]);
        display.setSurface(reader.getSurface());
        old.close();
        Native.captureStarted(size[0], size[1]);
    }

    /** Arrête la capture (sans effet hors capture) et retire le type mediaProjection. */
    void stopCapture() {
        boolean was = capturing || projection != null;
        capturing = false;
        if (screenOffRegistered) {
            unregisterReceiver(screenOff);
            screenOffRegistered = false;
        }
        if (display != null) {
            display.release();
            display = null;
        }
        if (reader != null) {
            reader.close();
            reader = null;
        }
        if (projection != null) {
            projection.stop();
            projection = null;
        }
        if (captureThread != null) {
            captureThread.quitSafely();
            captureThread = null;
        }
        if (was && instance == this) {
            goForeground(false);
        }
    }
}
