package fr.pulsemyit.rmm;

import android.content.Context;
import android.graphics.Color;
import android.graphics.Insets;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.os.Build;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.view.WindowInsets;
import android.widget.LinearLayout;
import android.widget.TextView;

/**
 * Couleurs et briques de la maquette « Agent Android » (Claude Design), converties d'oklch en sRGB.
 * Ni Geist ni Material Symbols : polices système et pictogrammes Unicode simples.
 */
final class Ui {
    static final int PRIMARY = Color.parseColor("#156CDD");
    static final int PRIMARY_BRIGHT = Color.parseColor("#297CEF");
    static final int PRIMARY_SOFT = Color.parseColor("#E2F0FF");
    static final int PRIMARY_TEXT = Color.parseColor("#005CCC");
    static final int INK = Color.parseColor("#171B20");
    static final int MUTED = Color.parseColor("#575B62");
    static final int FAINT = Color.parseColor("#6E7278");
    static final int BG = Color.parseColor("#F9FAFB");
    static final int BG_HOME = Color.parseColor("#F2F3F5");
    static final int LINE = Color.parseColor("#E3E5E8");
    static final int SEP = Color.parseColor("#E9EBEE");
    static final int INFO = Color.parseColor("#EFF1F4");
    static final int INFO_TEXT = Color.parseColor("#44484E");
    static final int OK = Color.parseColor("#05893E");
    static final int OK_DOT = Color.parseColor("#03A14A");
    static final int OK_TEXT = Color.parseColor("#09672E");
    static final int OK_SOFT = Color.parseColor("#D5F5DA");
    static final int WARN_BG = Color.parseColor("#FFF2D8");
    static final int WARN_LABEL = Color.parseColor("#7A4702");
    static final int WARN_TEXT = Color.parseColor("#6D3800");
    static final int DARK = Color.parseColor("#13161B");
    static final int DARK_CARD = Color.parseColor("#23272C");
    static final int DARK_LINE = Color.parseColor("#3F4348");
    static final int DARK_MUTED = Color.parseColor("#AAAEB4");
    static final int DANGER_TEXT = Color.parseColor("#FF8577");
    static final int RED = Color.parseColor("#DE3D34");
    static final int PANEL = Color.parseColor("#F513161C");
    static final int PANEL_TILE = Color.parseColor("#25292F");
    static final int TRACK = Color.parseColor("#303338");
    static final int BTN_LINE = Color.parseColor("#D5D7DB");
    static final int HANDLE = Color.parseColor("#CCCED1");

    private Ui() {}

    /**
     * Android 15+ dessine l'application sous les barres système (bord à bord imposé à partir de
     * targetSdk 35) : la racine de l'écran reçoit leur hauteur (et celle du clavier) en marge
     * intérieure, en plus de la sienne ; son fond passe sous les barres. Avant Android 15, Android
     * réserve lui-même la place : rien à faire.
     */
    static View fitSystemBars(View root) {
        if (Build.VERSION.SDK_INT < 35) {
            return root;
        }
        int left = root.getPaddingLeft();
        int top = root.getPaddingTop();
        int right = root.getPaddingRight();
        int bottom = root.getPaddingBottom();
        root.setOnApplyWindowInsetsListener((view, insets) -> {
            Insets bars = insets.getInsets(WindowInsets.Type.systemBars()
                    | WindowInsets.Type.displayCutout() | WindowInsets.Type.ime());
            view.setPadding(left + bars.left, top + bars.top, right + bars.right, bottom + bars.bottom);
            return WindowInsets.CONSUMED;
        });
        return root;
    }

    static int dp(Context c, float value) {
        return Math.round(TypedValue.applyDimension(
                TypedValue.COMPLEX_UNIT_DIP, value, c.getResources().getDisplayMetrics()));
    }

    static GradientDrawable round(Context c, int color, float radiusDp) {
        GradientDrawable d = new GradientDrawable();
        d.setColor(color);
        d.setCornerRadius(dp(c, radiusDp));
        return d;
    }

    static GradientDrawable outlined(Context c, int fill, int stroke, float radiusDp) {
        GradientDrawable d = round(c, fill, radiusDp);
        d.setStroke(dp(c, 1), stroke);
        return d;
    }

    static GradientDrawable circle(int color) {
        GradientDrawable d = new GradientDrawable();
        d.setShape(GradientDrawable.OVAL);
        d.setColor(color);
        return d;
    }

    static TextView text(Context c, String value, float sp, int color, boolean bold) {
        TextView t = new TextView(c);
        t.setText(value);
        t.setTextSize(TypedValue.COMPLEX_UNIT_SP, sp);
        t.setTextColor(color);
        if (bold) {
            t.setTypeface(Typeface.create("sans-serif-medium", Typeface.BOLD));
        }
        return t;
    }

    static TextView mono(Context c, String value, float sp, int color) {
        TextView t = text(c, value, sp, color, false);
        t.setTypeface(Typeface.MONOSPACE);
        return t;
    }

    static LinearLayout column(Context c, int gapDp) {
        LinearLayout l = new LinearLayout(c);
        l.setOrientation(LinearLayout.VERTICAL);
        if (gapDp > 0) {
            l.setShowDividers(LinearLayout.SHOW_DIVIDER_MIDDLE);
            l.setDividerDrawable(spacer(c, gapDp));
        }
        return l;
    }

    static LinearLayout row(Context c, int gapDp) {
        LinearLayout l = new LinearLayout(c);
        l.setOrientation(LinearLayout.HORIZONTAL);
        l.setGravity(Gravity.CENTER_VERTICAL);
        if (gapDp > 0) {
            l.setShowDividers(LinearLayout.SHOW_DIVIDER_MIDDLE);
            l.setDividerDrawable(spacer(c, gapDp));
        }
        return l;
    }

    private static GradientDrawable spacer(Context c, int gapDp) {
        GradientDrawable d = new GradientDrawable();
        d.setSize(dp(c, gapDp), dp(c, gapDp));
        d.setColor(Color.TRANSPARENT);
        return d;
    }

    /** Pastille ronde à initiales (avatar du technicien). */
    static TextView avatar(Context c, String name, int sizeDp, float sp) {
        TextView t = text(c, SessionState.initials(name), sp, PRIMARY, true);
        t.setGravity(Gravity.CENTER);
        t.setBackground(circle(PRIMARY_SOFT));
        t.setLayoutParams(new LinearLayout.LayoutParams(dp(c, sizeDp), dp(c, sizeDp)));
        return t;
    }

    /** Bouton en pilule : fond plein ou contour. */
    static TextView pill(Context c, String label, int fill, int textColor, int stroke, int heightDp) {
        TextView b = text(c, label, 15, textColor, true);
        b.setGravity(Gravity.CENTER);
        b.setPadding(dp(c, 16), 0, dp(c, 16), 0);
        b.setBackground(stroke == 0 ? round(c, fill, heightDp / 2f)
                : outlined(c, fill, stroke, heightDp / 2f));
        b.setMinHeight(dp(c, heightDp));
        b.setClickable(true);
        b.setFocusable(true);
        return b;
    }

    static LinearLayout.LayoutParams weight(Context c, int heightDp) {
        return new LinearLayout.LayoutParams(0, dp(c, heightDp), 1f);
    }

    static LinearLayout.LayoutParams fill(Context c, int heightDp) {
        return new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT,
                heightDp <= 0 ? LinearLayout.LayoutParams.WRAP_CONTENT : dp(c, heightDp));
    }

    static View grow(Context c) {
        View v = new View(c);
        v.setLayoutParams(new LinearLayout.LayoutParams(1, 0, 1f));
        return v;
    }
}
