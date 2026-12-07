package fr.pulsemyit.rmm;

import android.app.Activity;
import android.graphics.Color;
import android.os.Bundle;
import android.view.Gravity;
import android.view.View;
import android.widget.LinearLayout;
import android.widget.TextView;
import android.widget.Toast;

/**
 * Fin de session (maquette 3f) : récapitulatif en feuille basse. L'agent ne sait pas ce que le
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

        View handle = new View(this);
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
        title.addView(Ui.text(this, getString(R.string.end_title), 17, Ui.INK, true));
        title.addView(Ui.text(this, getString(R.string.end_summary, who == null ? "" : who, minutes,
                getString(reasonLabel(reason))), 13, Ui.MUTED, false));
        head.addView(title);
        sheet.addView(head);

        LinearLayout done = Ui.column(this, 0);
        done.setBackground(Ui.round(this, Ui.INFO, 14));
        done.setPadding(dp(14), dp(4), dp(14), dp(4));
        if (viewOnly) {
            done.addView(line("◉   " + getString(R.string.end_view_only), Ui.INK));
        } else {
            done.addView(line("☝   " + getResources().getQuantityString(R.plurals.end_gestures, gestures,
                    gestures), Ui.INK));
            done.addView(line("⌨   " + getResources().getQuantityString(R.plurals.end_texts, texts, texts),
                    Ui.INK));
        }
        done.addView(line("⊘   " + getString(R.string.end_access_cut), Ui.MUTED));
        sheet.addView(done);

        LinearLayout ask = Ui.column(this, 8);
        ask.setGravity(Gravity.CENTER_HORIZONTAL);
        TextView question = Ui.text(this, getString(R.string.end_question), 13, Ui.INFO_TEXT, false);
        question.setGravity(Gravity.CENTER);
        ask.addView(question, Ui.fill(this, 0));
        LinearLayout buttons = Ui.row(this, 8);
        TextView yes = Ui.pill(this, getString(R.string.end_yes), Ui.PRIMARY, Color.WHITE, 0, 44);
        yes.setTextSize(14);
        yes.setOnClickListener(v -> finish());
        buttons.addView(yes, Ui.weight(this, 44));
        TextView notYet = Ui.pill(this, getString(R.string.end_not_yet), Color.WHITE, Ui.INK, Ui.BTN_LINE, 44);
        notYet.setTextSize(14);
        notYet.setOnClickListener(v -> {
            // Le problème n'est pas réglé : demande d'aide vers la console du technicien (lot 13).
            String failure = Help.send(this, Native.HELP_FROM_SESSION_END, null);
            Toast.makeText(getApplicationContext(),
                    failure == null ? getString(R.string.help_sent) : failure,
                    Toast.LENGTH_LONG).show();
            finish();
        });
        buttons.addView(notYet, Ui.weight(this, 44));
        ask.addView(buttons, Ui.fill(this, 0));
        sheet.addView(ask);

        root.addView(sheet, Ui.fill(this, 0));
        setContentView(Ui.fitSystemBars(root));
    }

    private TextView line(String label, int color) {
        TextView t = Ui.text(this, label, 13, color, false);
        t.setPadding(0, dp(8), 0, dp(8));
        return t;
    }

    private static int reasonLabel(String reason) {
        if ("TECHNICIAN".equals(reason)) {
            return R.string.end_by_technician;
        }
        if ("CAPTURE".equals(reason)) {
            return R.string.end_by_system;
        }
        if ("LOCKED".equals(reason)) {
            return R.string.end_by_lock;
        }
        return R.string.end_by_you;
    }

    private int dp(float v) {
        return Ui.dp(this, v);
    }
}
