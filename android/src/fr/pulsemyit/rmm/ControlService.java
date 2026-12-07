package fr.pulsemyit.rmm;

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
import android.view.KeyEvent;
import android.view.View;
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
        // Bordure et bulle de retour : la notification de session qui les remplaçait est retirée.
        AgentService.accessibilityChanged();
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
        // Plus de bordure ni de bulle : la session garde un signal visible et un bouton d'arrêt.
        AgentService.accessibilityChanged();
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
     * Saisie dans le champ actif : d'abord en remplaçant la sélection du champ qui a le focus
     * ({@code ACTION_SET_TEXT}, dont le système dit s'il l'a appliqué), sinon par l'IME
     * d'accessibilité sur Android 13+ (champs qui refusent {@code ACTION_SET_TEXT}, pages web).
     *
     * <p>L'IME d'accessibilité passe en second : {@code commitText} ne dit pas si le texte est
     * arrivé, alors qu'un refus d'{@code ACTION_SET_TEXT} se voit et laisse essayer l'autre voie.
     */
    void typeText(String text) {
        AccessibilityNodeInfo field = focusedField();
        if (field != null && replaceSelection(field, text)) {
            return;
        }
        if (Build.VERSION.SDK_INT >= 33 && commitByIme(text)) {
            return;
        }
        Log.i(TAG, "saisie : aucun champ actif");
    }

    /**
     * Touche d'édition dans le champ actif (Entrée, Retour arrière, Suppr, Tab, flèches) : par le
     * champ qui a le focus, sinon par l'IME d'accessibilité sur Android 13+.
     */
    void key(String key) {
        AccessibilityNodeInfo field = focusedField();
        if (field != null && editField(field, key)) {
            return;
        }
        if (Build.VERSION.SDK_INT >= 33 && keyByIme(key)) {
            return;
        }
        Log.i(TAG, "touche : aucun champ actif");
    }

    /**
     * Champ de saisie qui a le focus, dans toutes les fenêtres : quand le clavier est affiché, la
     * fenêtre active peut être la sienne, et {@code getRootInActiveWindow()} ne voit pas le champ.
     */
    private AccessibilityNodeInfo focusedField() {
        AccessibilityNodeInfo field = findFocus(AccessibilityNodeInfo.FOCUS_INPUT);
        if (field == null) {
            AccessibilityNodeInfo root = getRootInActiveWindow();
            field = root == null ? null : root.findFocus(AccessibilityNodeInfo.FOCUS_INPUT);
        }
        return field != null && field.isEditable() ? field : null;
    }

    private static CharSequence textOf(AccessibilityNodeInfo field) {
        return field.isShowingHintText() || field.getText() == null ? "" : field.getText();
    }

    /** Sélection du champ {@code [début, fin]}, ramenée à la fin du texte si elle est inconnue. */
    private static int[] selectionOf(AccessibilityNodeInfo field, int length) {
        int start = field.getTextSelectionStart();
        int end = field.getTextSelectionEnd();
        if (start < 0 || end < 0 || start > length || end > length) {
            return new int[] {length, length};
        }
        return new int[] {Math.min(start, end), Math.max(start, end)};
    }

    /** Remplace {@code [from, to]} par {@code text} et place le curseur après ; vrai si appliqué. */
    private static boolean replaceRange(AccessibilityNodeInfo field, int from, int to, String text) {
        CharSequence current = textOf(field);
        String next = current.subSequence(0, from) + text + current.subSequence(to, current.length());
        Bundle args = new Bundle();
        args.putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, next);
        if (!field.performAction(AccessibilityNodeInfo.ACTION_SET_TEXT, args)) {
            Log.w(TAG, "saisie refusée par le champ");
            return false;
        }
        Bundle selection = new Bundle();
        int caret = from + text.length();
        selection.putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_START_INT, caret);
        selection.putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_END_INT, caret);
        field.performAction(AccessibilityNodeInfo.ACTION_SET_SELECTION, selection);
        return true;
    }

    private static boolean replaceSelection(AccessibilityNodeInfo field, String text) {
        int[] sel = selectionOf(field, textOf(field).length());
        return replaceRange(field, sel[0], sel[1], text);
    }

    private static boolean editField(AccessibilityNodeInfo field, String key) {
        CharSequence current = textOf(field);
        int[] sel = selectionOf(field, current.length());
        switch (key) {
            case "enter":
                if (field.isMultiLine()) {
                    return replaceRange(field, sel[0], sel[1], "\n");
                }
                // Action « Entrée » du clavier (rechercher, envoyer, suivant…), Android 11+.
                return Build.VERSION.SDK_INT >= 30
                        && field.performAction(
                                AccessibilityNodeInfo.AccessibilityAction.ACTION_IME_ENTER.getId());
            case "backspace":
                if (sel[0] != sel[1]) {
                    return replaceRange(field, sel[0], sel[1], "");
                }
                if (sel[0] == 0) {
                    return true;
                }
                return replaceRange(field, Character.offsetByCodePoints(current, sel[0], -1), sel[0], "");
            case "delete":
                if (sel[0] != sel[1]) {
                    return replaceRange(field, sel[0], sel[1], "");
                }
                if (sel[1] >= current.length()) {
                    return true;
                }
                return replaceRange(field, sel[0], Character.offsetByCodePoints(current, sel[1], 1), "");
            case "left":
                return move(field, false, AccessibilityNodeInfo.MOVEMENT_GRANULARITY_CHARACTER);
            case "right":
                return move(field, true, AccessibilityNodeInfo.MOVEMENT_GRANULARITY_CHARACTER);
            case "up":
                return move(field, false, AccessibilityNodeInfo.MOVEMENT_GRANULARITY_LINE);
            case "down":
                return move(field, true, AccessibilityNodeInfo.MOVEMENT_GRANULARITY_LINE);
            case "tab":
                AccessibilityNodeInfo next = field.focusSearch(View.FOCUS_FORWARD);
                return next != null && next.performAction(AccessibilityNodeInfo.ACTION_FOCUS);
            default:
                Log.d(TAG, "touche inconnue ignorée");
                return true;
        }
    }

    private static boolean move(AccessibilityNodeInfo field, boolean forward, int granularity) {
        Bundle args = new Bundle();
        args.putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_MOVEMENT_GRANULARITY_INT, granularity);
        args.putBoolean(AccessibilityNodeInfo.ACTION_ARGUMENT_EXTEND_SELECTION_BOOLEAN, false);
        return field.performAction(
                forward
                        ? AccessibilityNodeInfo.ACTION_NEXT_AT_MOVEMENT_GRANULARITY
                        : AccessibilityNodeInfo.ACTION_PREVIOUS_AT_MOVEMENT_GRANULARITY,
                args);
    }

    private InputMethod.AccessibilityInputConnection imeConnection() {
        InputMethod ime = getInputMethod();
        return ime == null ? null : ime.getCurrentInputConnection();
    }

    private boolean commitByIme(String text) {
        InputMethod.AccessibilityInputConnection connection = imeConnection();
        if (connection == null) {
            return false;
        }
        connection.commitText(text, 1, null);
        return true;
    }

    private boolean keyByIme(String key) {
        int code;
        switch (key) {
            case "enter":
                code = KeyEvent.KEYCODE_ENTER;
                break;
            case "backspace":
                code = KeyEvent.KEYCODE_DEL;
                break;
            case "delete":
                code = KeyEvent.KEYCODE_FORWARD_DEL;
                break;
            case "tab":
                code = KeyEvent.KEYCODE_TAB;
                break;
            case "up":
                code = KeyEvent.KEYCODE_DPAD_UP;
                break;
            case "down":
                code = KeyEvent.KEYCODE_DPAD_DOWN;
                break;
            case "left":
                code = KeyEvent.KEYCODE_DPAD_LEFT;
                break;
            case "right":
                code = KeyEvent.KEYCODE_DPAD_RIGHT;
                break;
            default:
                return false;
        }
        InputMethod.AccessibilityInputConnection connection = imeConnection();
        if (connection == null) {
            return false;
        }
        connection.sendKeyEvent(new KeyEvent(KeyEvent.ACTION_DOWN, code));
        connection.sendKeyEvent(new KeyEvent(KeyEvent.ACTION_UP, code));
        return true;
    }
}
