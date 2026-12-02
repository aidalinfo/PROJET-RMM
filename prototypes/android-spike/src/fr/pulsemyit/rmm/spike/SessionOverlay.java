package fr.pulsemyit.rmm.spike;

import android.content.Context;
import android.graphics.Color;
import android.graphics.PixelFormat;
import android.graphics.drawable.GradientDrawable;
import android.view.Gravity;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewConfiguration;
import android.view.WindowManager;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.TextView;
import java.text.SimpleDateFormat;
import java.util.Date;
import java.util.Locale;

/**
 * Superpositions de la session (maquette 3d et 3e), en {@code TYPE_ACCESSIBILITY_OVERLAY} : ni
 * permission « affichage par-dessus » ni {@code SYSTEM_ALERT_WINDOW}. La bordure et le point de
 * toucher laissent passer les gestes ({@code FLAG_NOT_TOUCHABLE}) ; seule la bulle est touchable.
 * Toutes les méthodes s'appellent sur le fil principal.
 */
final class SessionOverlay {
    private final Context context;
    private final WindowManager windows;

    private View border;
    private View hint;
    private FrameLayout bubble;
    private WindowManager.LayoutParams bubbleParams;
    private boolean expanded;
    private int collapsedX;
    private int collapsedY;

    SessionOverlay(Context context) {
        this.context = context;
        this.windows = context.getSystemService(WindowManager.class);
    }

    private WindowManager.LayoutParams params(int width, int height, boolean touchable) {
        int flags = WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE
                | WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN
                | WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS;
        if (!touchable) {
            flags |= WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE;
        }
        WindowManager.LayoutParams p = new WindowManager.LayoutParams(width, height,
                WindowManager.LayoutParams.TYPE_ACCESSIBILITY_OVERLAY, flags, PixelFormat.TRANSLUCENT);
        p.gravity = Gravity.TOP | Gravity.START;
        p.layoutInDisplayCutoutMode =
                WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS;
        return p;
    }

    private int dp(float v) {
        return Ui.dp(context, v);
    }

    // --- 3d : aide sous le dialogue système ---------------------------------------------------

    void showHint() {
        hideHint();
        // Un seul TextView : une rangée à poids se mesure mal dans une fenêtre en WRAP_CONTENT.
        String who = SessionState.technician;
        TextView box = Ui.text(context, "ⓘ  " + (android.os.Build.VERSION.SDK_INT >= 34
                ? "Écran imposé par Android. Touchez « Démarrer » pour que " + who
                        + " puisse vous aider."
                : "Écran imposé par Android. Choisissez « Tout l'écran » pour que " + who
                        + " puisse vous aider."), 13, Color.WHITE, false);
        box.setLineSpacing(0, 1.15f);
        box.setBackground(Ui.round(context, Ui.INK, 14));
        box.setPadding(dp(14), dp(12), dp(14), dp(12));
        WindowManager.LayoutParams p = params(FrameStore.screenWidth - dp(32), -2, false);
        p.gravity = Gravity.BOTTOM | Gravity.CENTER_HORIZONTAL;
        p.y = dp(56);
        hint = box;
        windows.addView(hint, p);
    }

    void hideHint() {
        hint = remove(hint);
    }

    // --- 3e : bordure, bulle, point de toucher ------------------------------------------------

    void showSession() {
        hideSession();
        View frame = new View(context);
        GradientDrawable stroke = new GradientDrawable();
        stroke.setColor(Color.TRANSPARENT);
        stroke.setStroke(dp(4), Ui.RED);
        stroke.setCornerRadius(dp(18));
        frame.setBackground(stroke);
        border = frame;
        windows.addView(border, params(-1, -1, false));

        bubble = new FrameLayout(context);
        collapsedX = FrameStore.screenWidth - dp(64);
        collapsedY = FrameStore.screenHeight - dp(220);
        bubbleParams = params(-2, -2, true);
        windows.addView(bubble, bubbleParams);
        expanded = false;
        render();
    }

    void hideSession() {
        border = remove(border);
        bubble = remove(bubble);
    }

    void hideAll() {
        hideHint();
        hideSession();
    }

    void refresh() {
        if (bubble != null) {
            render();
        }
    }

    void showMessage() {
        if (bubble != null) {
            expanded = true;
            render();
        }
    }

    void showTouch(int x, int y) {
        if (border == null) {
            return;
        }
        View dot = new View(context);
        GradientDrawable d = Ui.circle(Color.argb(64, 222, 61, 52));
        d.setStroke(dp(2), Ui.RED);
        dot.setBackground(d);
        int size = dp(34);
        WindowManager.LayoutParams p = params(size, size, false);
        p.x = x - size / 2;
        p.y = y - size / 2;
        windows.addView(dot, p);
        dot.postDelayed(() -> remove(dot), 600);
    }

    private <T extends View> T remove(T view) {
        if (view != null && view.isAttachedToWindow()) {
            windows.removeView(view);
        }
        return null;
    }

    private void render() {
        bubble.removeAllViews();
        if (expanded) {
            bubbleParams.x = dp(12);
            bubbleParams.y = dp(40);
            bubbleParams.width = FrameStore.screenWidth - dp(24);
            bubble.addView(panel());
        } else {
            bubbleParams.x = collapsedX;
            bubbleParams.y = collapsedY;
            bubbleParams.width = -2;
            bubble.addView(collapsed());
        }
        windows.updateViewLayout(bubble, bubbleParams);
    }

    /** Bulle repliée : initiales du technicien, anneau rouge, déplaçable ; un toucher la déplie. */
    private View collapsed() {
        TextView chip = Ui.text(context, SessionState.initials(SessionState.technician), 14,
                Color.WHITE, true);
        chip.setGravity(Gravity.CENTER);
        GradientDrawable d = Ui.circle(Ui.INK);
        d.setStroke(dp(3), Ui.RED);
        chip.setBackground(d);
        chip.setLayoutParams(new FrameLayout.LayoutParams(dp(48), dp(48)));
        int slop = ViewConfiguration.get(context).getScaledTouchSlop();
        chip.setOnTouchListener(new View.OnTouchListener() {
            private float downX;
            private float downY;
            private int startX;
            private int startY;
            private boolean dragging;

            @Override
            public boolean onTouch(View v, MotionEvent e) {
                switch (e.getActionMasked()) {
                    case MotionEvent.ACTION_DOWN:
                        downX = e.getRawX();
                        downY = e.getRawY();
                        startX = bubbleParams.x;
                        startY = bubbleParams.y;
                        dragging = false;
                        return true;
                    case MotionEvent.ACTION_MOVE:
                        float dx = e.getRawX() - downX;
                        float dy = e.getRawY() - downY;
                        if (dragging || Math.hypot(dx, dy) > slop) {
                            dragging = true;
                            collapsedX = startX + (int) dx;
                            collapsedY = startY + (int) dy;
                            bubbleParams.x = collapsedX;
                            bubbleParams.y = collapsedY;
                            windows.updateViewLayout(bubble, bubbleParams);
                        }
                        return true;
                    case MotionEvent.ACTION_UP:
                        if (!dragging) {
                            expanded = true;
                            render();
                        }
                        return true;
                    default:
                        return false;
                }
            }
        });
        return chip;
    }

    /** Bulle dépliée (3e) : qui contrôle, depuis quand, Arrêter, Pause, Replier, message. */
    private View panel() {
        LinearLayout panel = Ui.column(context, 10);
        panel.setBackground(Ui.round(context, Ui.PANEL, 20));
        panel.setElevation(dp(10));
        panel.setPadding(dp(12), dp(12), dp(12), dp(12));

        SessionState.Mode mode = SessionState.mode;
        LinearLayout head = Ui.row(context, 10);
        head.addView(Ui.avatar(context, SessionState.technician, 32, 11));
        LinearLayout who = Ui.column(context, 1);
        String action = mode == SessionState.Mode.VIEW ? " voit votre écran"
                : mode == SessionState.Mode.PAUSED ? " · contrôle en pause"
                : " contrôle l'appareil";
        who.addView(Ui.text(context, "● " + SessionState.technician + action, 13, Color.WHITE, true));
        String since = new SimpleDateFormat("HH:mm", Locale.FRANCE)
                .format(new Date(SessionState.startedAt));
        who.addView(Ui.mono(context, "depuis " + since + " · non enregistrée", 11, Ui.DARK_MUTED));
        head.addView(who, new LinearLayout.LayoutParams(0, -2, 1f));
        TextView stop = Ui.pill(context, "Arrêter", Ui.RED, Color.WHITE, 0, 32);
        stop.setTextSize(13);
        stop.setOnClickListener(v -> {
            ControlService service = ControlService.instance;
            if (service != null) {
                service.endSession(SessionState.EndReason.USER);
            }
        });
        head.addView(stop);
        panel.addView(head);

        LinearLayout tiles = Ui.row(context, 6);
        if (mode != SessionState.Mode.VIEW) {
            tiles.addView(tile(mode == SessionState.Mode.PAUSED ? "▶\nReprendre" : "Ⅱ\nPause contrôle",
                    v -> {
                        ControlService service = ControlService.instance;
                        if (service != null) {
                            service.togglePause();
                        }
                    }), Ui.weight(context, 56));
        }
        tiles.addView(tile("▾\nReplier", v -> {
            expanded = false;
            render();
        }), Ui.weight(context, 56));
        panel.addView(tiles);

        String message = SessionState.message;
        if (message != null) {
            TextView bubbleText = Ui.text(context, "« " + message + " »", 13, Color.WHITE, false);
            bubbleText.setBackground(Ui.round(context, Ui.PRIMARY, 12));
            bubbleText.setPadding(dp(12), dp(10), dp(12), dp(10));
            panel.addView(bubbleText);
        }
        panel.setLayoutParams(new FrameLayout.LayoutParams(-1, -2));
        return panel;
    }

    private View tile(String label, View.OnClickListener click) {
        TextView t = Ui.text(context, label, 11, Color.WHITE, false);
        t.setGravity(Gravity.CENTER);
        t.setBackground(Ui.round(context, Ui.PANEL_TILE, 12));
        t.setOnClickListener(click);
        return t;
    }
}
