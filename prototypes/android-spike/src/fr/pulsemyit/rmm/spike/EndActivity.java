package fr.pulsemyit.rmm.spike;

import android.app.Activity;
import android.graphics.Color;
import android.os.Bundle;
import android.view.Gravity;
import android.widget.LinearLayout;
import android.widget.TextView;
import java.util.Locale;

/**
 * Fin de session (maquette 3f) : récapitulatif en feuille basse. Le prototype ne sait pas ce que le
 * technicien a réparé ; il compte ce qu'il a fait et confirme que les accès sont coupés.
 */
public class EndActivity extends Activity {
    static final String EXTRA_TECHNICIAN = "technician";
    static final String EXTRA_DURATION = "duration";
    static final String EXTRA_REASON = "reason";
    static final String EXTRA_VIEW_ONLY = "view_only";
    static final String EXTRA_GESTURES = "gestures";
    static final String EXTRA_TEXTS = "texts";

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        String who = getIntent().getStringExtra(EXTRA_TECHNICIAN);
        long minutes = Math.max(1, Math.round(getIntent().getLongExtra(EXTRA_DURATION, 0) / 60_000.0));
        String reason = getIntent().getStringExtra(EXTRA_REASON);
        boolean viewOnly = getIntent().getBooleanExtra(EXTRA_VIEW_ONLY, false);
        int gestures = getIntent().getIntExtra(EXTRA_GESTURES, 0);
        int texts = getIntent().getIntExtra(EXTRA_TEXTS, 0);

        LinearLayout root = Ui.column(this, 0);
        root.setBackgroundColor(Color.parseColor("#66000000"));
        root.setGravity(Gravity.BOTTOM);
        root.setPadding(dp(8), 0, dp(8), dp(8));
        root.setOnClickListener(v -> finish());

        LinearLayout sheet = Ui.column(this, 16);
        sheet.setBackground(Ui.round(this, Ui.BG, 28));
        sheet.setPadding(dp(20), dp(10), dp(20), dp(20));
        sheet.setClickable(true);

        android.view.View handle = new android.view.View(this);
        handle.setBackground(Ui.round(this, Ui.HANDLE, 2));
        LinearLayout.LayoutParams hp = new LinearLayout.LayoutParams(dp(36), dp(4));
        hp.gravity = Gravity.CENTER_HORIZONTAL;
        sheet.addView(handle, hp);

        LinearLayout head = Ui.row(this, 12);
        TextView check = Ui.text(this, "✓", 22, Color.parseColor("#00682A"), true);
        check.setGravity(Gravity.CENTER);
        check.setBackground(Ui.circle(Ui.OK_SOFT));
        head.addView(check, new LinearLayout.LayoutParams(dp(44), dp(44)));
        LinearLayout title = Ui.column(this, 2);
        title.addView(Ui.text(this, "Session terminée", 17, Ui.INK, true));
        title.addView(Ui.text(this, who + " · " + minutes + " min · " + reasonLabel(reason), 13,
                Ui.MUTED, false));
        head.addView(title);
        sheet.addView(head);

        LinearLayout done = Ui.column(this, 0);
        done.setBackground(Ui.round(this, Ui.INFO, 14));
        done.setPadding(dp(14), dp(4), dp(14), dp(4));
        if (viewOnly) {
            done.addView(line("◉   Vue seule : aucune action sur l'appareil", Ui.INK));
        } else {
            done.addView(line(String.format(Locale.FRANCE, "☝   %d geste%s du technicien",
                    gestures, gestures > 1 ? "s" : ""), Ui.INK));
            done.addView(line(String.format(Locale.FRANCE, "⌨   %d texte%s saisi%s",
                    texts, texts > 1 ? "s" : "", texts > 1 ? "s" : ""), Ui.INK));
        }
        done.addView(line("⊘   Accès coupés : partage d'écran arrêté, contrôle refusé", Ui.MUTED));
        sheet.addView(done);

        LinearLayout ask = Ui.column(this, 8);
        ask.setGravity(Gravity.CENTER_HORIZONTAL);
        TextView question = Ui.text(this, "Votre problème est-il résolu ?", 13, Ui.INFO_TEXT, false);
        question.setGravity(Gravity.CENTER);
        ask.addView(question, Ui.fill(this, 0));
        LinearLayout buttons = Ui.row(this, 8);
        TextView yes = Ui.pill(this, "Oui, merci", Ui.PRIMARY, Color.WHITE, 0, 44);
        yes.setTextSize(14);
        yes.setOnClickListener(v -> finish());
        buttons.addView(yes, Ui.weight(this, 44));
        TextView notYet = Ui.pill(this, "Pas encore", Color.WHITE, Ui.INK, Ui.BTN_LINE, 44);
        notYet.setTextSize(14);
        notYet.setOnClickListener(v -> {
            // Remonte au technicien par la page du visualiseur (« demande d'aide »).
            SessionState.helpRequested = true;
            finish();
        });
        buttons.addView(notYet, Ui.weight(this, 44));
        ask.addView(buttons, Ui.fill(this, 0));
        sheet.addView(ask);

        root.addView(sheet, Ui.fill(this, 0));
        setContentView(root);
    }

    private TextView line(String label, int color) {
        TextView t = Ui.text(this, label, 13, color, false);
        t.setPadding(0, dp(8), 0, dp(8));
        return t;
    }

    private static String reasonLabel(String reason) {
        if ("TECHNICIAN".equals(reason)) {
            return "fin par le technicien";
        }
        if ("SYSTEM".equals(reason)) {
            return "partage arrêté par Android";
        }
        return "fin par vous";
    }

    private int dp(float v) {
        return Ui.dp(this, v);
    }
}
