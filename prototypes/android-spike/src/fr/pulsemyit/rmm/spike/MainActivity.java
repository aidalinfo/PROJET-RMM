package fr.pulsemyit.rmm.spike;

import android.Manifest;
import android.app.Activity;
import android.app.NotificationManager;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.SharedPreferences;
import android.content.pm.PackageManager;
import android.graphics.Color;
import android.net.ConnectivityManager;
import android.net.NetworkCapabilities;
import android.net.Uri;
import android.os.BatteryManager;
import android.os.Build;
import android.os.Bundle;
import android.os.Environment;
import android.os.StatFs;
import android.provider.Settings;
import android.view.Gravity;
import android.view.View;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import java.util.Locale;

/**
 * Écran de l'utilisateur : autorisations (maquette 3a), puis accueil de l'agent (3b). Rien n'est
 * enrôlé : pas d'organisation, le prototype ne parle à aucun serveur.
 */
public class MainActivity extends Activity {
    private boolean showSetup;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        getWindow().setStatusBarColor(Ui.BG_HOME);
        getWindow().getDecorView().setSystemUiVisibility(View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR);
        showSetup = !prefs().getBoolean("onboarded", false);
    }

    @Override
    protected void onResume() {
        super.onResume();
        render();
    }

    private SharedPreferences prefs() {
        return getSharedPreferences("agent", MODE_PRIVATE);
    }

    private int dp(float v) {
        return Ui.dp(this, v);
    }

    private void render() {
        boolean ready = ControlService.instance != null;
        setContentView(showSetup || !ready ? setup() : home());
    }

    // --- 3a : enrôlement et autorisations --------------------------------------------------

    private View setup() {
        LinearLayout root = Ui.column(this, 18);
        root.setBackgroundColor(Ui.BG);
        root.setPadding(dp(20), dp(44), dp(20), dp(16));

        TextView logo = Ui.text(this, "✣", 24, Color.WHITE, true);
        logo.setGravity(Gravity.CENTER);
        logo.setBackground(Ui.round(this, Ui.PRIMARY, 12));
        root.addView(logo, new LinearLayout.LayoutParams(dp(44), dp(44)));

        LinearLayout heading = Ui.column(this, 4);
        heading.addView(Ui.text(this, "Relier cet appareil", 22, Ui.INK, true));
        int missing = 0;
        boolean notifications = Build.VERSION.SDK_INT < 33
                || checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS)
                        == PackageManager.PERMISSION_GRANTED;
        boolean accessibility = ControlService.instance != null;
        NotificationManager nm = getSystemService(NotificationManager.class);
        boolean fullScreen = Build.VERSION.SDK_INT < 34 || nm.canUseFullScreenIntent();
        missing += notifications ? 0 : 1;
        missing += accessibility ? 0 : 1;
        missing += fullScreen ? 0 : 1;
        heading.addView(Ui.text(this, missing == 0 ? "Toutes les autorisations sont accordées"
                : missing + " autorisation" + (missing > 1 ? "s" : "") + " à accorder", 13,
                Ui.MUTED, false));
        root.addView(heading);

        LinearLayout list = Ui.column(this, 0);
        list.setBackground(Ui.outlined(this, Color.WHITE, Ui.LINE, 14));
        list.addView(permission("Notifications", "Pour vous prévenir d'une demande", notifications,
                () -> requestPermissions(new String[] {Manifest.permission.POST_NOTIFICATIONS}, 0)));
        list.addView(separator());
        list.addView(permission("Demandes en plein écran", "Comme un appel, même verrouillé",
                fullScreen, () -> startActivity(new Intent(
                        Settings.ACTION_MANAGE_APP_USE_FULL_SCREEN_INTENT,
                        Uri.parse("package:" + getPackageName())))));
        list.addView(separator());
        list.addView(permission("Service d'accessibilité",
                "Permet au technicien de toucher et saisir", accessibility,
                () -> startActivity(new Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS))));
        root.addView(list, Ui.fill(this, 0));

        LinearLayout note = Ui.row(this, 10);
        note.setGravity(Gravity.TOP);
        note.setBackground(Ui.round(this, Ui.INFO, 12));
        note.setPadding(dp(14), dp(12), dp(14), dp(12));
        note.addView(Ui.text(this, "⛨", 15, Ui.INFO_TEXT, false));
        note.addView(Ui.text(this, "Aucune prise en main sans votre accord. Le partage d'écran est "
                + "redemandé à chaque session.", 12, Ui.INFO_TEXT, false),
                new LinearLayout.LayoutParams(0, -2, 1f));
        root.addView(note, Ui.fill(this, 0));

        root.addView(Ui.grow(this));

        TextView next = Ui.pill(this, "Continuer", accessibility ? Ui.PRIMARY : Ui.BTN_LINE,
                Color.WHITE, 0, 48);
        next.setEnabled(accessibility);
        next.setOnClickListener(v -> {
            prefs().edit().putBoolean("onboarded", true).apply();
            showSetup = false;
            render();
        });
        root.addView(next, Ui.fill(this, 48));
        TextView foot = Ui.mono(this, "Prototype · non enrôlé (aucun serveur)", 11, Ui.FAINT);
        foot.setGravity(Gravity.CENTER);
        root.addView(foot, Ui.fill(this, 0));
        return root;
    }

    private View permission(String title, String detail, boolean granted, Runnable enable) {
        LinearLayout row = Ui.row(this, 12);
        row.setPadding(dp(14), dp(12), dp(14), dp(12));
        row.addView(Ui.text(this, granted ? "✔" : "○", 18, granted ? Ui.OK : Ui.PRIMARY, true));
        LinearLayout labels = Ui.column(this, 1);
        labels.addView(Ui.text(this, title, 14, Ui.INK, true));
        labels.addView(Ui.text(this, detail, 12, Ui.MUTED, false));
        row.addView(labels, new LinearLayout.LayoutParams(0, -2, 1f));
        if (!granted) {
            TextView button = Ui.pill(this, "Activer", Ui.PRIMARY_SOFT, Ui.PRIMARY_TEXT, 0, 30);
            button.setTextSize(12);
            button.setPadding(dp(12), 0, dp(12), 0);
            button.setOnClickListener(v -> enable.run());
            row.addView(button);
        }
        return row;
    }

    private View separator() {
        View line = new View(this);
        line.setBackgroundColor(Ui.SEP);
        LinearLayout.LayoutParams p = new LinearLayout.LayoutParams(-1, 1);
        p.leftMargin = dp(48);
        line.setLayoutParams(p);
        return line;
    }

    // --- 3b : accueil de l'agent ---------------------------------------------------------------

    private View home() {
        LinearLayout root = Ui.column(this, 0);
        root.setBackgroundColor(Ui.BG_HOME);
        root.setPadding(0, dp(28), 0, 0);

        LinearLayout bar = Ui.row(this, 10);
        bar.setPadding(dp(18), dp(10), dp(18), dp(10));
        TextView logo = Ui.text(this, "✣", 18, Color.WHITE, true);
        logo.setGravity(Gravity.CENTER);
        logo.setBackground(Ui.round(this, Ui.PRIMARY, 9));
        bar.addView(logo, new LinearLayout.LayoutParams(dp(32), dp(32)));
        bar.addView(Ui.text(this, "myIT Agent", 17, Ui.INK, true),
                new LinearLayout.LayoutParams(0, -2, 1f));
        TextView settings = Ui.text(this, "⚙", 22, Ui.INFO_TEXT, false);
        settings.setOnClickListener(v -> {
            showSetup = true;
            render();
        });
        bar.addView(settings);
        root.addView(bar);

        LinearLayout body = Ui.column(this, 12);
        body.setPadding(dp(14), dp(6), dp(14), dp(14));

        // Carte de l'appareil : état et santé, lus sur le téléphone.
        LinearLayout card = Ui.column(this, 12);
        card.setBackground(Ui.outlined(this, Color.WHITE, Ui.LINE, 18));
        card.setPadding(dp(16), dp(16), dp(16), dp(16));
        boolean inSession = SessionState.active();
        LinearLayout state = Ui.row(this, 8);
        View dot = new View(this);
        dot.setBackground(Ui.circle(inSession ? Ui.RED : Ui.OK_DOT));
        state.addView(dot, new LinearLayout.LayoutParams(dp(8), dp(8)));
        state.addView(Ui.text(this, inSession ? "Session en cours avec " + SessionState.technician
                : "Prêt · aucune session", 13, inSession ? Ui.RED : Ui.OK_TEXT, true));
        card.addView(state);
        LinearLayout name = Ui.column(this, 2);
        name.addView(Ui.text(this, deviceName(), 20, Ui.INK, true));
        name.addView(Ui.mono(this, Build.MANUFACTURER + " " + Build.MODEL + " · Android "
                + Build.VERSION.RELEASE, 12, Ui.FAINT));
        card.addView(name);
        LinearLayout grid1 = Ui.row(this, 8);
        grid1.addView(tile("Batterie", battery(), false), Ui.weight(this, 58));
        grid1.addView(tile("Stockage", storage(), false), Ui.weight(this, 58));
        card.addView(grid1, Ui.fill(this, 0));
        LinearLayout grid2 = Ui.row(this, 8);
        grid2.addView(tile("Réseau", network(), false), Ui.weight(this, 58));
        grid2.addView(tile("Correctif de sécurité", Build.VERSION.SECURITY_PATCH, patchIsOld()),
                Ui.weight(this, 58));
        card.addView(grid2, Ui.fill(this, 0));
        body.addView(card, Ui.fill(this, 0));

        // Demander de l'aide : remonte au technicien par la page du visualiseur.
        LinearLayout help = Ui.row(this, 12);
        help.setBackground(Ui.round(this, Ui.PRIMARY, 16));
        help.setPadding(dp(16), 0, dp(16), 0);
        help.addView(Ui.text(this, "☏", 22, Color.WHITE, false));
        LinearLayout helpText = Ui.column(this, 1);
        boolean asked = SessionState.helpRequested;
        helpText.addView(Ui.text(this, asked ? "Demande envoyée" : "Demander de l'aide", 15,
                Color.WHITE, true));
        helpText.addView(Ui.text(this, asked ? "Toucher pour annuler"
                : "Le technicien la voit dans sa console", 12, Color.parseColor("#D9FFFFFF"), false));
        help.addView(helpText, new LinearLayout.LayoutParams(0, -2, 1f));
        help.addView(Ui.text(this, "›", 22, Color.WHITE, false));
        help.setOnClickListener(v -> {
            SessionState.helpRequested = !SessionState.helpRequested;
            render();
        });
        body.addView(help, Ui.fill(this, 56));

        LinearLayout recent = Ui.column(this, 2);
        recent.setPadding(dp(4), 0, dp(4), 0);
        recent.addView(Ui.text(this, "Dernières sessions", 12, Ui.FAINT, true));
        String[] history = SessionState.history(this);
        if (history.length == 0) {
            recent.addView(Ui.text(this, "Aucune session pour l'instant", 13, Ui.MUTED, false));
        }
        for (String entry : history) {
            String[] parts = entry.split("\t", 2);
            LinearLayout line = Ui.row(this, 10);
            line.setPadding(0, dp(6), 0, dp(6));
            line.addView(Ui.avatar(this, parts[0].split(" · ")[0], 28, 10));
            line.addView(Ui.text(this, parts[0], 13, Ui.INK, false),
                    new LinearLayout.LayoutParams(0, -2, 1f));
            line.addView(Ui.mono(this, parts.length > 1 ? parts[1] : "", 11, Ui.FAINT));
            recent.addView(line);
        }
        body.addView(recent);

        ScrollView scroll = new ScrollView(this);
        scroll.addView(body);
        root.addView(scroll, new LinearLayout.LayoutParams(-1, 0, 1f));
        return root;
    }

    private View tile(String label, String value, boolean warm) {
        LinearLayout t = Ui.column(this, 3);
        t.setBackground(Ui.round(this, warm ? Ui.WARN_BG : Ui.BG_HOME, 10));
        t.setPadding(dp(10), dp(10), dp(10), dp(10));
        t.addView(Ui.text(this, label, 11, warm ? Ui.WARN_LABEL : Ui.FAINT, false));
        t.addView(Ui.text(this, value, 14, warm ? Ui.WARN_TEXT : Ui.INK, true));
        return t;
    }

    /** Correctif de sécurité de plus de 90 jours : tuile orange, comme la mise à jour en attente de la maquette. */
    private static boolean patchIsOld() {
        try {
            java.util.Date patch = new java.text.SimpleDateFormat("yyyy-MM-dd", Locale.ROOT)
                    .parse(Build.VERSION.SECURITY_PATCH);
            return patch != null && System.currentTimeMillis() - patch.getTime() > 90L * 86_400_000L;
        } catch (java.text.ParseException e) {
            return false;
        }
    }

    private String deviceName() {
        String name = Settings.Global.getString(getContentResolver(), Settings.Global.DEVICE_NAME);
        return name == null || name.isEmpty() ? Build.MODEL : name;
    }

    private String battery() {
        Intent status = registerReceiver(null, new IntentFilter(Intent.ACTION_BATTERY_CHANGED));
        if (status == null) {
            return "inconnue";
        }
        int level = status.getIntExtra(BatteryManager.EXTRA_LEVEL, -1);
        int scale = status.getIntExtra(BatteryManager.EXTRA_SCALE, 100);
        boolean charging = status.getIntExtra(BatteryManager.EXTRA_PLUGGED, 0) != 0;
        return Math.round(100f * level / scale) + " %" + (charging ? " · en charge" : "");
    }

    private String storage() {
        StatFs fs = new StatFs(Environment.getDataDirectory().getPath());
        double gb = 1e9;
        long total = fs.getTotalBytes();
        return String.format(Locale.FRANCE, "%.0f / %.0f Go",
                (total - fs.getAvailableBytes()) / gb, total / gb);
    }

    private String network() {
        ConnectivityManager cm = getSystemService(ConnectivityManager.class);
        NetworkCapabilities caps = cm.getNetworkCapabilities(cm.getActiveNetwork());
        if (caps == null) {
            return "Hors ligne";
        }
        if (caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI)) {
            return "Wi-Fi";
        }
        if (caps.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR)) {
            return "Données mobiles";
        }
        return "Connecté";
    }
}
