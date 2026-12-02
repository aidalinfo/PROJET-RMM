package fr.aidalinfo.rmm.agent;

import android.accessibilityservice.AccessibilityService;
import android.accessibilityservice.GestureDescription;
import android.accessibilityservice.InputMethod;
import android.content.Intent;
import android.graphics.Path;
import android.hardware.display.DisplayManager;
import android.os.Build;
import android.os.Bundle;
import android.util.DisplayMetrics;
import android.util.Log;
import android.view.Display;
import android.view.accessibility.AccessibilityEvent;
import android.view.accessibility.AccessibilityNodeInfo;

/**
 * Service d'accessibilité : seul moyen pour une application d'agir hors d'elle-même. Il rejoue les
 * gestes du technicien ({@code dispatchGesture}), les actions système ({@code performGlobalAction})
 * et la saisie dans le champ actif, et porte les superpositions de la session
 * ({@code TYPE_ACCESSIBILITY_OVERLAY}, sans permission « affichage par-dessus »).
 *
 * <p>Il n'agit que sur ordre du cœur Rust, qui refuse toute entrée hors session, en vue seule ou
 * pendant une pause. Aucun événement d'accessibilité n'est lu.
 */
public class ControlService extends AccessibilityService {
    static volatile ControlService instance;

    private static final String TAG = "RmmAgent";

    private SessionOverlay overlay;

    @Override
    protected void onServiceConnected() {
        instance = this;
        overlay = new SessionOverlay(this);
        if (SessionState.active()) {
            overlay.showSession();
        }
        Accessibility.publish(this);
        SessionState.changed();
    }

    @Override
    public boolean onUnbind(Intent intent) {
        release();
        return super.onUnbind(intent);
    }

    @Override
    public void onDestroy() {
        release();
        super.onDestroy();
    }

    private void release() {
        instance = null;
        if (overlay != null) {
            overlay.hideAll();
        }
        Accessibility.publish(this);
        SessionState.changed();
    }

    @Override
    public void onAccessibilityEvent(AccessibilityEvent event) {}

    @Override
    public void onInterrupt() {}

    // --- Superpositions ------------------------------------------------------------------------

    void showHint() {
        overlay.showHint();
    }

    void hideHint() {
        overlay.hideHint();
    }

    void showSession() {
        overlay.showSession();
    }

    void hideAll() {
        overlay.hideAll();
    }

    void refreshOverlay() {
        overlay.refresh();
    }

    void showMessage() {
        overlay.showMessage();
    }

    // --- Commandes du technicien ---------------------------------------------------------------

    @SuppressWarnings("deprecation")
    private int[] screenSize() {
        Display d = getSystemService(DisplayManager.class).getDisplay(Display.DEFAULT_DISPLAY);
        DisplayMetrics metrics = new DisplayMetrics();
        d.getRealMetrics(metrics);
        return new int[] {metrics.widthPixels, metrics.heightPixels};
    }

    private static float px(float fraction, int size) {
        float clamped = Math.max(0f, Math.min(1f, fraction));
        return Math.min(size - 1, clamped * size);
    }

    /** Trait (points en fraction de l'écran, x et y alternés) rejoué en {@code durationMs}. */
    void gesture(float[] xy, long durationMs) {
        int[] size = screenSize();
        Path path = new Path();
        float x0 = px(xy[0], size[0]);
        float y0 = px(xy[1], size[1]);
        path.moveTo(x0, y0);
        for (int i = 2; i + 1 < xy.length; i += 2) {
            path.lineTo(px(xy[i], size[0]), px(xy[i + 1], size[1]));
        }
        long duration = Math.max(1, Math.min(durationMs, GestureDescription.getMaxGestureDuration()));
        GestureDescription gesture = new GestureDescription.Builder()
                .addStroke(new GestureDescription.StrokeDescription(path, 0, duration))
                .build();
        if (!dispatchGesture(gesture, null, null)) {
            Log.w(TAG, "geste refusé par le système");
        }
        overlay.showTouch((int) x0, (int) y0);
    }

    /** Retour, Accueil, Récents, Notifications. */
    void global(String action) {
        int id;
        switch (action) {
            case "back":
                id = GLOBAL_ACTION_BACK;
                break;
            case "home":
                id = GLOBAL_ACTION_HOME;
                break;
            case "recents":
                id = GLOBAL_ACTION_RECENTS;
                break;
            case "notifications":
                id = GLOBAL_ACTION_NOTIFICATIONS;
                break;
            default:
                Log.d(TAG, "action système inconnue ignorée");
                return;
        }
        if (!performGlobalAction(id)) {
            Log.w(TAG, "action système refusée");
        }
    }

    /**
     * Saisie dans le champ actif : par l'IME d'accessibilité sur Android 13+ (vraie frappe), sinon
     * en insérant le texte à la place de la sélection du champ qui a le focus.
     */
    void typeText(String text) {
        if (Build.VERSION.SDK_INT >= 33 && commitByIme(text)) {
            return;
        }
        insertIntoFocusedField(text);
    }

    private boolean commitByIme(String text) {
        InputMethod ime = getInputMethod();
        if (ime == null) {
            return false;
        }
        InputMethod.AccessibilityInputConnection connection = ime.getCurrentInputConnection();
        if (connection == null) {
            return false;
        }
        connection.commitText(text, 1, null);
        return true;
    }

    private void insertIntoFocusedField(String text) {
        AccessibilityNodeInfo root = getRootInActiveWindow();
        if (root == null) {
            Log.i(TAG, "saisie : aucune fenêtre active");
            return;
        }
        AccessibilityNodeInfo field = root.findFocus(AccessibilityNodeInfo.FOCUS_INPUT);
        if (field == null || !field.isEditable()) {
            Log.i(TAG, "saisie : aucun champ actif");
            return;
        }
        CharSequence current = field.isShowingHintText() || field.getText() == null ? "" : field.getText();
        int start = field.getTextSelectionStart();
        int end = field.getTextSelectionEnd();
        if (start < 0 || end < 0 || start > current.length() || end > current.length()) {
            start = current.length();
            end = current.length();
        }
        int from = Math.min(start, end);
        int to = Math.max(start, end);
        String next = current.subSequence(0, from) + text + current.subSequence(to, current.length());
        Bundle args = new Bundle();
        args.putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, next);
        if (!field.performAction(AccessibilityNodeInfo.ACTION_SET_TEXT, args)) {
            Log.w(TAG, "saisie refusée par le champ");
            return;
        }
        Bundle selection = new Bundle();
        int caret = from + text.length();
        selection.putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_START_INT, caret);
        selection.putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_END_INT, caret);
        field.performAction(AccessibilityNodeInfo.ACTION_SET_SELECTION, selection);
    }
}
