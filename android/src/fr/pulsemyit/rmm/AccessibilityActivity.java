package fr.pulsemyit.rmm;

import android.app.Activity;
import android.content.Intent;
import android.graphics.Color;
import android.os.Bundle;
import android.view.Gravity;
import android.view.View;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import android.widget.Toast;

/**
 * « Activer le contrôle à distance » : écran plein qui explique pourquoi le service d'accessibilité
 * est nécessaire, affiche l'avertissement exigé par Google Play (usage, données, accord explicite
 * par « Accepter et ouvrir… » ou « Refuser ») et emmène l'utilisateur au bon réglage d'Android. Tous
 * les chemins vers le réglage (écran 3a, accueil, notification, demande du technicien) passent ici.
 *
 * <p>Le bouton suit l'état des paramètres restreints ({@link Accessibility#restriction}) :
 * <ul>
 *   <li>rien ne bloque : page du service ;</li>
 *   <li>bloqué, jamais tenté : page du service, pour que l'utilisateur voie le refus d'Android, qui
 *       fait apparaître l'entrée « Autoriser les paramètres restreints » ;</li>
 *   <li>bloqué : fiche de l'application, avec la consigne ⋮ › « Autoriser les paramètres restreints » ;</li>
 *   <li>état illisible : page du service d'abord ; revenu sans service actif, l'utilisateur est
 *       envoyé sur la fiche de l'application (heuristique : le blocage est la cause la plus probable).</li>
 * </ul>
 * Au retour dans l'application, l'état est relu : service actif, l'écran se ferme (la session ou
 * l'accueil reprend) ; paramètres restreints levés, la page du service s'ouvre d'elle-même.
 */
public class AccessibilityActivity extends Activity {
    /** Dernier réglage ouvert, pour enchaîner au retour. */
    private enum Step { NONE, SERVICE, APP }

    private Step opened = Step.NONE;
    /** L'utilisateur est revenu de la page du service sans l'activer (état illisible). */
    private boolean serviceTried;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        getWindow().setStatusBarColor(Ui.BG);
        getWindow().getDecorView().setSystemUiVisibility(View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR);
        if (savedInstanceState != null) {
            opened = Step.values()[savedInstanceState.getInt("opened", 0)];
            serviceTried = savedInstanceState.getBoolean("serviceTried", false);
        }
    }

    @Override
    protected void onSaveInstanceState(Bundle out) {
        super.onSaveInstanceState(out);
        out.putInt("opened", opened.ordinal());
        out.putBoolean("serviceTried", serviceTried);
    }

    @Override
    protected void onResume() {
        super.onResume();
        Accessibility.publish(this);
        if (Accessibility.active()) {
            if (opened != Step.NONE) {
                Toast.makeText(this, R.string.a11y_enabled, Toast.LENGTH_SHORT).show();
            }
            setResult(RESULT_OK);
            finish();
            return;
        }
        Step back = opened;
        opened = Step.NONE;
        Accessibility.Restriction restriction = Accessibility.restriction(this);
        if (back == Step.SERVICE && restriction == Accessibility.Restriction.UNKNOWN) {
            serviceTried = true;
        }
        if (back == Step.APP && (restriction == Accessibility.Restriction.NONE
                || restriction == Accessibility.Restriction.UNKNOWN)) {
            // Paramètres restreints levés (ou présumés levés) : on enchaîne sur le service.
            open(Step.SERVICE);
            return;
        }
        setContentView(Ui.fitSystemBars(build(restriction, back == Step.APP)));
    }

    private int dp(float v) {
        return Ui.dp(this, v);
    }

    /** Réglage qu'ouvre le bouton principal. */
    private Step target(Accessibility.Restriction restriction) {
        switch (restriction) {
            case BLOCKED:
                return Step.APP;
            case UNKNOWN:
                return serviceTried ? Step.APP : Step.SERVICE;
            default:
                return Step.SERVICE;
        }
    }

    private int instruction(Accessibility.Restriction restriction, boolean stillBlocked) {
        if (stillBlocked) {
            return R.string.a11y_still_restricted;
        }
        switch (restriction) {
            case UNTRIED:
                return R.string.a11y_step_try;
            case BLOCKED:
                return R.string.a11y_step_restricted;
            case UNKNOWN:
                return serviceTried ? R.string.a11y_step_restricted : R.string.a11y_step_service;
            default:
                return R.string.a11y_step_service;
        }
    }

    private View build(Accessibility.Restriction restriction, boolean stillBlocked) {
        LinearLayout root = Ui.column(this, 18);
        root.setBackgroundColor(Ui.BG);
        root.setPadding(dp(22), dp(56), dp(22), dp(20));

        TextView icon = Ui.text(this, "☝", 30, Ui.PRIMARY, true);
        icon.setGravity(Gravity.CENTER);
        icon.setBackground(Ui.circle(Ui.PRIMARY_SOFT));
        root.addView(icon, new LinearLayout.LayoutParams(dp(64), dp(64)));

        LinearLayout heading = Ui.column(this, 6);
        heading.addView(Ui.text(this, getString(R.string.a11y_title), 22, Ui.INK, true));
        heading.addView(Ui.text(this, getString(R.string.a11y_why), 14, Ui.MUTED, false));
        root.addView(heading, Ui.fill(this, 0));

        // Avertissement visible exigé par Google Play (AccessibilityService) : ce que fait le service,
        // pourquoi, et ce qu'il ne fait pas, avant tout envoi vers le réglage. Le bouton principal
        // vaut accord, « Refuser » ferme l'écran sans rien ouvrir.
        LinearLayout disclosure = Ui.column(this, 8);
        disclosure.setBackground(Ui.outlined(this, Color.WHITE, Ui.LINE, 12));
        disclosure.setPadding(dp(14), dp(12), dp(14), dp(12));
        disclosure.addView(Ui.text(this, getString(R.string.a11y_disclosure_title), 14, Ui.INK, true));
        disclosure.addView(Ui.text(this, getString(R.string.a11y_disclosure), 13, Ui.MUTED, false));
        disclosure.addView(Ui.text(this, getString(R.string.a11y_disclosure_uses), 13, Ui.MUTED, false));
        disclosure.addView(Ui.text(this, getString(R.string.a11y_disclosure_data), 13, Ui.MUTED, false));
        root.addView(disclosure, Ui.fill(this, 0));

        LinearLayout step = Ui.row(this, 10);
        step.setGravity(Gravity.TOP);
        step.setBackground(Ui.round(this, Ui.INFO, 12));
        step.setPadding(dp(14), dp(12), dp(14), dp(12));
        step.addView(Ui.text(this, "➜", 15, Ui.INFO_TEXT, false));
        step.addView(Ui.text(this, getString(instruction(restriction, stillBlocked)), 13, Ui.INFO_TEXT, false),
                new LinearLayout.LayoutParams(0, -2, 1f));
        root.addView(step, Ui.fill(this, 0));
        root.addView(Ui.grow(this));

        Step main = target(restriction);
        TextView go = Ui.pill(this, getString(main == Step.APP ? R.string.a11y_open_app : R.string.a11y_open_service),
                Ui.PRIMARY, Color.WHITE, 0, 50);
        go.setOnClickListener(v -> open(main));
        root.addView(go, Ui.fill(this, 50));
        if (restriction == Accessibility.Restriction.UNKNOWN) {
            // Sans état lisible, l'autre chemin reste à portée.
            Step other = main == Step.APP ? Step.SERVICE : Step.APP;
            TextView alt = Ui.pill(this, getString(other == Step.APP ? R.string.a11y_open_app
                    : R.string.a11y_open_service), Color.TRANSPARENT, Ui.PRIMARY_TEXT, Ui.BTN_LINE, 44);
            alt.setTextSize(14);
            alt.setOnClickListener(v -> open(other));
            root.addView(alt, Ui.fill(this, 44));
        }
        TextView later = Ui.pill(this, getString(R.string.a11y_later), Color.TRANSPARENT, Ui.MUTED, 0, 40);
        later.setTextSize(14);
        later.setOnClickListener(v -> finish());
        root.addView(later, Ui.fill(this, 40));

        ScrollView scroll = new ScrollView(this);
        scroll.setFillViewport(true);
        scroll.setBackgroundColor(Ui.BG);
        scroll.addView(root);
        return scroll;
    }

    private void open(Step step) {
        Intent[] candidates = step == Step.APP ? new Intent[] {Accessibility.appDetails(this)}
                : Accessibility.serviceSettings(this);
        for (Intent intent : candidates) {
            try {
                startActivity(intent);
                opened = step;
                return;
            } catch (RuntimeException e) {
                // Réglage inconnu de ce téléphone : essai suivant.
            }
        }
        Toast.makeText(this, R.string.settings_unavailable, Toast.LENGTH_LONG).show();
    }
}
