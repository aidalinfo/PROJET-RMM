package fr.pulsemyit.rmm.spike;

import android.accessibilityservice.AccessibilityService;
import android.accessibilityservice.GestureDescription;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.Intent;
import android.graphics.Path;
import android.graphics.Rect;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;
import android.view.WindowManager;
import android.view.accessibility.AccessibilityEvent;
import android.view.accessibility.AccessibilityNodeInfo;
import java.io.IOException;

/**
 * Service d'accessibilité : seul moyen pour une application d'injecter des gestes hors d'elle-même.
 * Coordonnées reçues en fraction de l'écran (0 à 1), converties en pixels de l'écran réel.
 *
 * <p>C'est aussi le seul composant résident du prototype : il sert le visualiseur (pour recevoir
 * une demande avant toute capture), affiche la demande plein écran et les superpositions de session.
 * Un service d'accessibilité vit sans notification de premier plan et figure parmi les exemptions
 * au lancement d'activité depuis l'arrière-plan.
 */
public class ControlService extends AccessibilityService {
    static volatile ControlService instance;

    private static final String TAG = "RmmSpike";
    private static final String CHANNEL_REQUEST = "request";
    static final int NOTIFICATION_REQUEST = 2;

    private final Handler main = new Handler(Looper.getMainLooper());
    private ViewerServer server;
    private SessionOverlay overlay;

    @Override
    protected void onServiceConnected() {
        instance = this;
        Rect bounds = getSystemService(WindowManager.class).getMaximumWindowMetrics().getBounds();
        FrameStore.screenWidth = bounds.width();
        FrameStore.screenHeight = bounds.height();
        overlay = new SessionOverlay(this);
        server = new ViewerServer(getAssets());
        try {
            server.start();
            Log.i(TAG, "visualiseur sur 127.0.0.1:" + ViewerServer.PORT);
        } catch (IOException e) {
            Log.e(TAG, "visualiseur indisponible", e);
        }
    }

    @Override
    public void onDestroy() {
        instance = null;
        if (server != null) {
            server.stop();
        }
        if (overlay != null) {
            overlay.hideAll();
        }
        SessionState.mode = SessionState.Mode.IDLE;
        stopService(new Intent(this, CaptureService.class));
        super.onDestroy();
    }

    @Override
    public void onAccessibilityEvent(AccessibilityEvent event) {}

    @Override
    public void onInterrupt() {}

    // --- Cycle de la session ---------------------------------------------------------------

    /** Demande acceptée par {@link SessionState#request} : écran plein (3c) et refus automatique. */
    void onRequest() {
        main.post(() -> {
            showRequestNotification();
            Intent request = new Intent(this, RequestActivity.class)
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_CLEAR_TOP);
            try {
                startActivity(request);
                Log.i(TAG, "demande : activité lancée depuis le service d'accessibilité");
            } catch (RuntimeException e) {
                Log.w(TAG, "demande : lancement direct refusé, reste la notification", e);
            }
            long requestedAt = SessionState.requestedAt;
            main.postDelayed(() -> {
                if (SessionState.mode == SessionState.Mode.PENDING
                        && SessionState.requestedAt == requestedAt) {
                    refuse(SessionState.EndReason.TIMEOUT);
                }
            }, SessionState.REQUEST_TIMEOUT_MS);
        });
    }

    private void showRequestNotification() {
        NotificationManager nm = getSystemService(NotificationManager.class);
        nm.createNotificationChannel(new NotificationChannel(
                CHANNEL_REQUEST, "Demandes de prise en main", NotificationManager.IMPORTANCE_HIGH));
        PendingIntent open = PendingIntent.getActivity(this, 0,
                new Intent(this, RequestActivity.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
                PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
        boolean fullScreen = android.os.Build.VERSION.SDK_INT < 34 || nm.canUseFullScreenIntent();
        Log.i(TAG, "demande : notification plein écran " + (fullScreen ? "autorisée" : "refusée"));
        Notification.Builder builder = new Notification.Builder(this, CHANNEL_REQUEST)
                .setSmallIcon(android.R.drawable.ic_menu_view)
                .setContentTitle(SessionState.technician + " souhaite prendre la main")
                .setContentText("Touchez pour répondre")
                .setCategory(Notification.CATEGORY_CALL)
                .setOngoing(true)
                .setContentIntent(open);
        if (fullScreen) {
            builder.setFullScreenIntent(open, true);
        }
        nm.notify(NOTIFICATION_REQUEST, builder.build());
    }

    void refuse(SessionState.EndReason reason) {
        main.post(() -> {
            if (SessionState.mode != SessionState.Mode.PENDING
                    && SessionState.mode != SessionState.Mode.STARTING) {
                return;
            }
            SessionState.mode = SessionState.Mode.IDLE;
            overlay.hideHint();
            getSystemService(NotificationManager.class).cancel(NOTIFICATION_REQUEST);
            Log.i(TAG, "demande refusée : " + reason);
        });
    }

    /** L'utilisateur a accepté : le dialogue système de capture va s'ouvrir (3d). */
    void onAccepted(boolean viewOnly) {
        SessionState.viewOnlyRequested = viewOnly;
        SessionState.mode = SessionState.Mode.STARTING;
        getSystemService(NotificationManager.class).cancel(NOTIFICATION_REQUEST);
        main.post(overlay::showHint);
    }

    /** Capture démarrée par {@link CaptureService} : la session commence (3e). */
    void onCaptureStarted() {
        main.post(() -> {
            overlay.hideHint();
            SessionState.startedAt = System.currentTimeMillis();
            SessionState.mode = SessionState.viewOnlyRequested
                    ? SessionState.Mode.VIEW : SessionState.Mode.CONTROL;
            overlay.showSession();
        });
    }

    /** Fin de session, d'où qu'elle vienne ; sans effet hors session. */
    void endSession(SessionState.EndReason reason) {
        main.post(() -> {
            if (!SessionState.active()) {
                return;
            }
            boolean viewOnly = SessionState.viewOnlyRequested;
            long duration = System.currentTimeMillis() - SessionState.startedAt;
            SessionState.mode = SessionState.Mode.IDLE;
            SessionState.remember(this, viewOnly ? "vue seule" : "contrôle", duration);
            overlay.hideSession();
            stopService(new Intent(this, CaptureService.class));
            Log.i(TAG, "session terminée : " + reason);
            startActivity(new Intent(this, EndActivity.class)
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                    .putExtra(EndActivity.EXTRA_TECHNICIAN, SessionState.technician)
                    .putExtra(EndActivity.EXTRA_DURATION, duration)
                    .putExtra(EndActivity.EXTRA_REASON, reason.name())
                    .putExtra(EndActivity.EXTRA_VIEW_ONLY, viewOnly)
                    .putExtra(EndActivity.EXTRA_GESTURES, SessionState.gestures)
                    .putExtra(EndActivity.EXTRA_TEXTS, SessionState.texts));
        });
    }

    void togglePause() {
        main.post(() -> {
            if (SessionState.mode == SessionState.Mode.CONTROL) {
                SessionState.mode = SessionState.Mode.PAUSED;
            } else if (SessionState.mode == SessionState.Mode.PAUSED) {
                SessionState.mode = SessionState.Mode.CONTROL;
            }
            overlay.refresh();
        });
    }

    void onMessage() {
        main.post(overlay::showMessage);
    }

    // --- Commandes du technicien -------------------------------------------------------------

    /** Toucher (durée courte) ou appui long (durée longue) au point donné. */
    boolean press(float x, float y, long durationMs) {
        Path path = new Path();
        path.moveTo(px(x, FrameStore.screenWidth), px(y, FrameStore.screenHeight));
        showTouch(x, y);
        return stroke(path, durationMs);
    }

    boolean swipe(float x1, float y1, float x2, float y2, long durationMs) {
        Path path = new Path();
        path.moveTo(px(x1, FrameStore.screenWidth), px(y1, FrameStore.screenHeight));
        path.lineTo(px(x2, FrameStore.screenWidth), px(y2, FrameStore.screenHeight));
        showTouch(x1, y1);
        return stroke(path, durationMs);
    }

    /** Retour, Accueil, Récents, Notifications : sans équivalent dans les entrées souris et clavier. */
    boolean global(String action) {
        switch (action) {
            case "back":
                return performGlobalAction(GLOBAL_ACTION_BACK);
            case "home":
                return performGlobalAction(GLOBAL_ACTION_HOME);
            case "recents":
                return performGlobalAction(GLOBAL_ACTION_RECENTS);
            case "notifications":
                return performGlobalAction(GLOBAL_ACTION_NOTIFICATIONS);
            default:
                return false;
        }
    }

    /** Pas d'injection clavier générale : on remplace le texte du champ qui a le focus. */
    String setText(String value) {
        AccessibilityNodeInfo root = getRootInActiveWindow();
        if (root == null) {
            return "no_window";
        }
        AccessibilityNodeInfo field = root.findFocus(AccessibilityNodeInfo.FOCUS_INPUT);
        if (field == null || !field.isEditable()) {
            return "no_focused_field";
        }
        Bundle args = new Bundle();
        args.putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, value);
        return field.performAction(AccessibilityNodeInfo.ACTION_SET_TEXT, args) ? "ok" : "refused";
    }

    private void showTouch(float x, float y) {
        int sx = (int) px(x, FrameStore.screenWidth);
        int sy = (int) px(y, FrameStore.screenHeight);
        main.post(() -> overlay.showTouch(sx, sy));
    }

    private boolean stroke(Path path, long durationMs) {
        GestureDescription gesture = new GestureDescription.Builder()
                .addStroke(new GestureDescription.StrokeDescription(path, 0, Math.max(1, durationMs)))
                .build();
        return dispatchGesture(gesture, null, null);
    }

    private static float px(float fraction, int size) {
        float clamped = Math.max(0f, Math.min(1f, fraction));
        return Math.min(size - 1, clamped * size);
    }
}
