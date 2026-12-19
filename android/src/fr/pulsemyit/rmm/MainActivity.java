package fr.pulsemyit.rmm;

import android.Manifest;
import android.app.Activity;
import android.app.AlertDialog;
import android.app.NotificationManager;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.PackageManager;
import android.graphics.Color;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.PowerManager;
import android.provider.Settings;
import android.text.InputType;
import android.view.Gravity;
import android.view.View;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import android.widget.Toast;

/**
 * Écran de l'utilisateur : enrôlement (lien du QR code ou saisie), autorisations (maquette 3a),
 * puis accueil de l'agent (3b).
 *
 * <p>Le QR code de la console contient un lien {@code rmm-enroll:v1?url=…&fp=…&token=…} : le bouton
 * « Scanner le QR code » le lit avec la caméra ({@link ScanActivity}, ADR 0028), et un lien ouvert par
 * intent (lecteur de QR code tiers) est accepté aussi ; dans les deux cas il pré-remplit le champ, et
 * rien n'est relié sans que l'utilisateur touche « Relier ». Le jeton n'est jamais journalisé.
 */
public class MainActivity extends Activity {
    /** Demande de la permission de la caméra, au moment du scan. */
    private static final int REQUEST_CAMERA = 1;
    /** Retour de {@link ScanActivity}. */
    private static final int REQUEST_SCAN = 2;

    private boolean showSetup;
    private boolean detailed;
    private String pendingLink;
    private String enrollError;
    private EditText linkField;
    private EditText urlField;
    private EditText fpField;
    private EditText tokenField;
    /** Lancement de l'écran : l'accessibilité manquante est demandée une fois (accueil). */
    private boolean askAccessibility;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        getWindow().setStatusBarColor(Ui.BG_HOME);
        getWindow().getDecorView().setSystemUiVisibility(View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR);
        showSetup = !prefs().getBoolean("onboarded", false);
        askAccessibility = savedInstanceState == null;
        readLink(getIntent());
        AgentService.start(this);
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        readLink(intent);
        render();
    }

    @Override
    protected void onResume() {
        super.onResume();
        SessionState.listener = () -> runOnUiThread(this::render);
        if (configured()) {
            Accessibility.publish(this);
        }
        render();
        if (askAccessibility && configured() && !showSetup && !Accessibility.active()) {
            askAccessibility = false;
            askForAccessibility();
        }
    }

    /** Écran « Activer le contrôle à distance » (le bouton mène au bon réglage d'Android). */
    private void askForAccessibility() {
        startActivity(new Intent(this, AccessibilityActivity.class));
    }

    @Override
    protected void onPause() {
        SessionState.listener = null;
        super.onPause();
    }

    /** Lien d'enrôlement ouvert depuis un lecteur de QR code. */
    private void readLink(Intent intent) {
        Uri data = intent == null ? null : intent.getData();
        if (data == null || !"rmm-enroll".equalsIgnoreCase(data.getScheme())) {
            return;
        }
        if (configured()) {
            Toast.makeText(this, R.string.enroll_already, Toast.LENGTH_LONG).show();
            return;
        }
        pendingLink = data.toString();
        detailed = false;
    }

    /** Scan du QR code : la permission de la caméra n'est demandée qu'ici. */
    private void startScan() {
        if (checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) {
            startActivityForResult(new Intent(this, ScanActivity.class), REQUEST_SCAN);
        } else {
            requestPermissions(new String[] {Manifest.permission.CAMERA}, REQUEST_CAMERA);
        }
    }

    @Override
    public void onRequestPermissionsResult(int requestCode, String[] permissions, int[] grantResults) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults);
        if (requestCode != REQUEST_CAMERA) {
            return;
        }
        if (grantResults.length > 0 && grantResults[0] == PackageManager.PERMISSION_GRANTED) {
            startActivityForResult(new Intent(this, ScanActivity.class), REQUEST_SCAN);
        } else {
            // Refus : on reste sur l'écran, le lien peut toujours être collé.
            Toast.makeText(this, R.string.scan_denied, Toast.LENGTH_LONG).show();
        }
    }

    /** Lien lu par {@link ScanActivity} : même chemin qu'un lien ouvert par intent. */
    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        if (requestCode != REQUEST_SCAN) {
            return;
        }
        if (resultCode == ScanActivity.RESULT_UNAVAILABLE) {
            Toast.makeText(this, R.string.scan_unavailable, Toast.LENGTH_LONG).show();
            return;
        }
        String link = resultCode == RESULT_OK && data != null ? data.getStringExtra(ScanActivity.EXTRA_LINK) : null;
        if (link == null || configured()) {
            return;
        }
        pendingLink = link;
        detailed = false;
        enrollError = null;
        render();
    }

    private SharedPreferences prefs() {
        return getSharedPreferences("agent", MODE_PRIVATE);
    }

    private boolean configured() {
        return Native.isConfigured(getFilesDir().getPath());
    }

    /** Dialogue de la demande d'aide : texte facultatif, envoi, puis confirmation ou motif de l'échec. */
    private void askForHelp() {
        EditText text = new EditText(this);
        text.setHint(R.string.help_hint);
        text.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_MULTI_LINE
                | InputType.TYPE_TEXT_FLAG_CAP_SENTENCES);
        text.setFilters(new android.text.InputFilter[] {new android.text.InputFilter.LengthFilter(Help.MAX_CHARS)});
        text.setMaxLines(4);
        LinearLayout box = Ui.column(this, 0);
        box.setPadding(dp(20), dp(4), dp(20), 0);
        box.addView(text, Ui.fill(this, 0));
        new AlertDialog.Builder(this)
                .setTitle(R.string.help_title)
                .setMessage(R.string.help_prompt)
                .setView(box)
                .setNegativeButton(R.string.cancel, null)
                .setPositiveButton(R.string.help_send, (dialog, which) -> {
                    String failure = Help.send(this, Native.HELP_FROM_HOME, text.getText().toString());
                    if (failure == null) {
                        new AlertDialog.Builder(this)
                                .setTitle(R.string.help_sent)
                                .setMessage(R.string.help_sent_detail)
                                .setPositiveButton(android.R.string.ok, null)
                                .show();
                    } else {
                        new AlertDialog.Builder(this)
                                .setTitle(R.string.help_failed_title)
                                .setMessage(failure)
                                .setPositiveButton(android.R.string.ok, null)
                                .show();
                    }
                })
                .show();
    }

    private int dp(float v) {
        return Ui.dp(this, v);
    }

    private void render() {
        View screen;
        if (!configured()) {
            screen = enroll();
        } else if (showSetup) {
            screen = setup();
        } else {
            screen = home();
        }
        setContentView(Ui.fitSystemBars(screen));
    }

    // --- Enrôlement ----------------------------------------------------------------------------

    private EditText field(String hint, String value, boolean secret) {
        EditText e = new EditText(this);
        e.setHint(hint);
        e.setText(value);
        e.setTextSize(14);
        e.setTextColor(Ui.INK);
        e.setBackground(Ui.outlined(this, Color.WHITE, Ui.LINE, 10));
        e.setPadding(dp(12), dp(10), dp(12), dp(10));
        int variation = secret ? InputType.TYPE_TEXT_VARIATION_PASSWORD
                : InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD;
        e.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS | variation);
        return e;
    }

    private static String text(EditText e) {
        return e == null ? "" : e.getText().toString();
    }

    private View enroll() {
        LinearLayout root = Ui.column(this, 16);
        root.setBackgroundColor(Ui.BG);
        root.setPadding(dp(20), dp(44), dp(20), dp(16));

        root.addView(logo(44), new LinearLayout.LayoutParams(dp(44), dp(44)));
        LinearLayout heading = Ui.column(this, 4);
        heading.addView(Ui.text(this, getString(R.string.enroll_title), 22, Ui.INK, true));
        heading.addView(Ui.text(this, getString(R.string.enroll_subtitle), 13, Ui.MUTED, false));
        root.addView(heading);

        String keptLink = pendingLink != null ? pendingLink : text(linkField);
        pendingLink = null;
        if (!detailed) {
            if (getPackageManager().hasSystemFeature(PackageManager.FEATURE_CAMERA_ANY)) {
                TextView scan = Ui.pill(this, getString(R.string.enroll_scan), Ui.PRIMARY_SOFT, Ui.PRIMARY_TEXT, 0, 44);
                scan.setOnClickListener(v -> startScan());
                root.addView(scan, Ui.fill(this, 44));
            }
            linkField = field(getString(R.string.enroll_link_hint), keptLink, false);
            linkField.setMinLines(3);
            linkField.setGravity(Gravity.TOP | Gravity.START);
            root.addView(linkField, Ui.fill(this, 0));
            LinearLayout actions = Ui.row(this, 8);
            TextView paste = Ui.pill(this, getString(R.string.enroll_paste), Ui.PRIMARY_SOFT, Ui.PRIMARY_TEXT, 0, 36);
            paste.setTextSize(13);
            paste.setOnClickListener(v -> paste());
            actions.addView(paste);
            TextView manual = Ui.pill(this, getString(R.string.enroll_manual), Color.TRANSPARENT, Ui.PRIMARY_TEXT,
                    Ui.BTN_LINE, 36);
            manual.setTextSize(13);
            manual.setOnClickListener(v -> {
                detailed = true;
                render();
            });
            actions.addView(manual);
            root.addView(actions);
        } else {
            urlField = field(getString(R.string.enroll_url_hint), text(urlField), false);
            fpField = field(getString(R.string.enroll_fp_hint), text(fpField), false);
            tokenField = field(getString(R.string.enroll_token_hint), text(tokenField), true);
            root.addView(urlField, Ui.fill(this, 0));
            root.addView(fpField, Ui.fill(this, 0));
            root.addView(tokenField, Ui.fill(this, 0));
            TextView back = Ui.pill(this, getString(R.string.enroll_link_mode), Color.TRANSPARENT, Ui.PRIMARY_TEXT,
                    Ui.BTN_LINE, 36);
            back.setTextSize(13);
            back.setOnClickListener(v -> {
                detailed = false;
                render();
            });
            root.addView(back);
        }

        if (enrollError != null) {
            root.addView(Ui.text(this, enrollError, 13, Ui.RED, false), Ui.fill(this, 0));
        }
        root.addView(note(getString(R.string.enroll_note)), Ui.fill(this, 0));
        root.addView(Ui.grow(this));

        TextView link = Ui.pill(this, getString(R.string.enroll_button), Ui.PRIMARY, Color.WHITE, 0, 48);
        link.setOnClickListener(v -> submit());
        root.addView(link, Ui.fill(this, 48));
        root.addView(footer(), Ui.fill(this, 0));
        return scroll(root);
    }

    private void paste() {
        ClipboardManager clipboard = getSystemService(ClipboardManager.class);
        ClipData clip = clipboard == null ? null : clipboard.getPrimaryClip();
        if (clip != null && clip.getItemCount() > 0 && clip.getItemAt(0).getText() != null) {
            linkField.setText(clip.getItemAt(0).getText());
        }
    }

    private void submit() {
        String error = detailed
                ? Native.enroll(getFilesDir().getPath(), text(urlField), text(fpField), text(tokenField))
                : Native.enroll(getFilesDir().getPath(), text(linkField), "", "");
        if (error != null && !error.isEmpty()) {
            enrollError = error;
            render();
            return;
        }
        enrollError = null;
        linkField = null;
        urlField = null;
        fpField = null;
        tokenField = null;
        showSetup = true;
        SessionState.clearHistory(this);
        // Nouvelle configuration : l'agent repart avec elle.
        AgentService.stop(this);
        AgentService.start(this);
        render();
    }

    // --- 3a : autorisations --------------------------------------------------------------------

    private View setup() {
        LinearLayout root = Ui.column(this, 18);
        root.setBackgroundColor(Ui.BG);
        root.setPadding(dp(20), dp(44), dp(20), dp(16));

        root.addView(logo(44), new LinearLayout.LayoutParams(dp(44), dp(44)));
        boolean notifications = Build.VERSION.SDK_INT < 33
                || checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED;
        boolean accessibility = ControlService.instance != null;
        NotificationManager nm = getSystemService(NotificationManager.class);
        boolean fullScreen = Build.VERSION.SDK_INT < 34 || nm.canUseFullScreenIntent();
        PowerManager power = getSystemService(PowerManager.class);
        boolean battery = power != null && power.isIgnoringBatteryOptimizations(getPackageName());
        boolean selfUpdate = Updater.enabled(this);
        boolean installs = !selfUpdate || getPackageManager().canRequestPackageInstalls();
        int missing = (notifications ? 0 : 1) + (accessibility ? 0 : 1) + (fullScreen ? 0 : 1);

        LinearLayout heading = Ui.column(this, 4);
        heading.addView(Ui.text(this, getString(R.string.setup_title), 22, Ui.INK, true));
        heading.addView(Ui.text(this, missing == 0 ? getString(R.string.setup_all_granted)
                : getResources().getQuantityString(R.plurals.setup_missing, missing, missing), 13, Ui.MUTED, false));
        heading.addView(linkLine());
        root.addView(heading);

        LinearLayout list = Ui.column(this, 0);
        list.setBackground(Ui.outlined(this, Color.WHITE, Ui.LINE, 14));
        list.addView(permission(R.string.perm_notifications, R.string.perm_notifications_detail, notifications,
                () -> requestPermissions(new String[] {Manifest.permission.POST_NOTIFICATIONS}, 0)));
        list.addView(separator());
        list.addView(permission(R.string.perm_fullscreen, R.string.perm_fullscreen_detail, fullScreen,
                () -> open(new Intent(Settings.ACTION_MANAGE_APP_USE_FULL_SCREEN_INTENT,
                        Uri.parse("package:" + getPackageName())))));
        list.addView(separator());
        // L'écran dédié mène au service, ou d'abord aux paramètres restreints s'ils bloquent.
        list.addView(permission(R.string.perm_accessibility, R.string.perm_accessibility_detail, accessibility,
                this::askForAccessibility));
        list.addView(separator());
        list.addView(permission(R.string.perm_battery, R.string.perm_battery_detail, battery,
                () -> open(new Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS,
                        Uri.parse("package:" + getPackageName())))));
        if (selfUpdate) {
            // Voie Google Play : le Play Store met l'application à jour, rien à autoriser.
            list.addView(separator());
            list.addView(permission(R.string.perm_updates, R.string.perm_updates_detail, installs,
                    () -> open(new Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
                            Uri.parse("package:" + getPackageName())))));
        }
        root.addView(list, Ui.fill(this, 0));

        root.addView(note(getString(R.string.setup_note)), Ui.fill(this, 0));
        root.addView(Ui.grow(this));

        TextView next = Ui.pill(this, getString(R.string.setup_continue), Ui.PRIMARY, Color.WHITE, 0, 48);
        next.setOnClickListener(v -> {
            prefs().edit().putBoolean("onboarded", true).apply();
            showSetup = false;
            render();
            if (!Accessibility.active()) {
                askForAccessibility();
            }
        });
        root.addView(next, Ui.fill(this, 48));
        TextView forget = Ui.pill(this, getString(R.string.setup_forget), Color.TRANSPARENT, Ui.RED, Ui.BTN_LINE, 40);
        forget.setTextSize(13);
        forget.setOnClickListener(v -> confirmForget());
        root.addView(forget, Ui.fill(this, 40));
        root.addView(footer(), Ui.fill(this, 0));
        return scroll(root);
    }

    private void open(Intent intent) {
        try {
            startActivity(intent);
        } catch (RuntimeException e) {
            Toast.makeText(this, R.string.settings_unavailable, Toast.LENGTH_LONG).show();
        }
    }

    private void confirmForget() {
        new AlertDialog.Builder(this)
                .setTitle(R.string.forget_title)
                .setMessage(R.string.forget_message)
                .setNegativeButton(R.string.cancel, null)
                .setPositiveButton(R.string.forget_confirm, (d, w) -> {
                    AgentService.stop(this);
                    String error = Native.forget(getFilesDir().getPath());
                    if (error != null && !error.isEmpty()) {
                        Toast.makeText(this, error, Toast.LENGTH_LONG).show();
                    }
                    prefs().edit().clear().apply();
                    SessionState.clearHistory(this);
                    SessionState.link = "stopped";
                    showSetup = true;
                    render();
                })
                .show();
    }

    private View permission(int title, int detail, boolean granted, Runnable enable) {
        LinearLayout row = Ui.row(this, 12);
        row.setPadding(dp(14), dp(12), dp(14), dp(12));
        row.addView(Ui.text(this, granted ? "✔" : "○", 18, granted ? Ui.OK : Ui.PRIMARY, true));
        LinearLayout labels = Ui.column(this, 1);
        labels.addView(Ui.text(this, getString(title), 14, Ui.INK, true));
        labels.addView(Ui.text(this, getString(detail), 12, Ui.MUTED, false));
        row.addView(labels, new LinearLayout.LayoutParams(0, -2, 1f));
        if (!granted) {
            TextView button = Ui.pill(this, getString(R.string.enable), Ui.PRIMARY_SOFT, Ui.PRIMARY_TEXT, 0, 30);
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

    // --- 3b : accueil --------------------------------------------------------------------------

    private View home() {
        LinearLayout root = Ui.column(this, 0);
        root.setBackgroundColor(Ui.BG_HOME);
        root.setPadding(0, dp(28), 0, 0);

        LinearLayout bar = Ui.row(this, 10);
        bar.setPadding(dp(18), dp(10), dp(18), dp(10));
        bar.addView(logo(32), new LinearLayout.LayoutParams(dp(32), dp(32)));
        bar.addView(Ui.text(this, getString(R.string.app_name), 17, Ui.INK, true),
                new LinearLayout.LayoutParams(0, -2, 1f));
        TextView settings = Ui.text(this, "⚙", 22, Ui.INFO_TEXT, false);
        settings.setContentDescription(getString(R.string.settings));
        settings.setOnClickListener(v -> {
            showSetup = true;
            render();
        });
        bar.addView(settings);
        root.addView(bar);

        LinearLayout body = Ui.column(this, 12);
        body.setPadding(dp(14), dp(6), dp(14), dp(14));

        Device device = Device.read(this);
        LinearLayout card = Ui.column(this, 12);
        card.setBackground(Ui.outlined(this, Color.WHITE, Ui.LINE, 18));
        card.setPadding(dp(16), dp(16), dp(16), dp(16));
        card.addView(stateLine());
        LinearLayout name = Ui.column(this, 2);
        name.addView(Ui.text(this, device.name, 20, Ui.INK, true));
        name.addView(Ui.mono(this, Build.MANUFACTURER + " " + Build.MODEL + " · Android "
                + Build.VERSION.RELEASE, 12, Ui.FAINT));
        card.addView(name);
        LinearLayout grid1 = Ui.row(this, 8);
        grid1.addView(tile(getString(R.string.tile_battery), battery(device), false), Ui.weight(this, 58));
        grid1.addView(tile(getString(R.string.tile_storage), storage(device), false), Ui.weight(this, 58));
        card.addView(grid1, Ui.fill(this, 0));
        LinearLayout grid2 = Ui.row(this, 8);
        grid2.addView(tile(getString(R.string.tile_network), network(device), false), Ui.weight(this, 58));
        grid2.addView(tile(getString(R.string.tile_patch), Build.VERSION.SECURITY_PATCH, Device.patchIsOld()),
                Ui.weight(this, 58));
        card.addView(grid2, Ui.fill(this, 0));
        body.addView(card, Ui.fill(this, 0));

        if (!Accessibility.active()) {
            body.addView(accessibilityBanner(), Ui.fill(this, 0));
        }

        // « Demander de l'aide » : la demande part vers la console du technicien (lot 13) ; hors
        // connexion, l'application dit qu'elle n'est pas partie.
        LinearLayout help = Ui.row(this, 12);
        help.setBackground(Ui.round(this, Ui.PRIMARY, 16));
        help.setPadding(dp(16), 0, dp(16), 0);
        help.addView(Ui.text(this, "☏", 22, Color.WHITE, false));
        LinearLayout helpText = Ui.column(this, 1);
        helpText.addView(Ui.text(this, getString(R.string.help_title), 15, Color.WHITE, true));
        helpText.addView(Ui.text(this, getString(R.string.help_subtitle), 12, Color.parseColor("#D9FFFFFF"), false));
        help.addView(helpText, new LinearLayout.LayoutParams(0, -2, 1f));
        help.addView(Ui.text(this, "›", 22, Color.WHITE, false));
        help.setOnClickListener(v -> askForHelp());
        body.addView(help, Ui.fill(this, 56));

        LinearLayout recent = Ui.column(this, 2);
        recent.setPadding(dp(4), 0, dp(4), 0);
        recent.addView(Ui.text(this, getString(R.string.history_title), 12, Ui.FAINT, true));
        String[] history = SessionState.history(this);
        if (history.length == 0) {
            recent.addView(Ui.text(this, getString(R.string.history_empty), 13, Ui.MUTED, false));
        }
        for (String entry : history) {
            String[] parts = entry.split("\t", 2);
            LinearLayout line = Ui.row(this, 10);
            line.setPadding(0, dp(6), 0, dp(6));
            line.addView(Ui.avatar(this, parts[0].split(" · ")[0], 28, 10));
            line.addView(Ui.text(this, parts[0], 13, Ui.INK, false), new LinearLayout.LayoutParams(0, -2, 1f));
            line.addView(Ui.mono(this, parts.length > 1 ? parts[1] : "", 11, Ui.FAINT));
            recent.addView(line);
        }
        body.addView(recent);
        body.addView(footer());

        ScrollView scroll = new ScrollView(this);
        scroll.addView(body);
        root.addView(scroll, new LinearLayout.LayoutParams(-1, 0, 1f));
        return root;
    }

    /** Contrôle à distance impossible : bandeau qui mène à l'écran d'activation. */
    private View accessibilityBanner() {
        LinearLayout banner = Ui.row(this, 12);
        banner.setBackground(Ui.round(this, Ui.WARN_BG, 16));
        banner.setPadding(dp(16), dp(12), dp(12), dp(12));
        banner.addView(Ui.text(this, "☝", 20, Ui.WARN_TEXT, false));
        LinearLayout text = Ui.column(this, 1);
        text.addView(Ui.text(this, getString(R.string.a11y_banner_title), 14, Ui.WARN_TEXT, true));
        text.addView(Ui.text(this, getString(R.string.a11y_banner_text), 12, Ui.WARN_LABEL, false));
        banner.addView(text, new LinearLayout.LayoutParams(0, -2, 1f));
        TextView enable = Ui.pill(this, getString(R.string.enable), Ui.PRIMARY, Color.WHITE, 0, 32);
        enable.setTextSize(12);
        enable.setPadding(dp(12), 0, dp(12), 0);
        banner.addView(enable);
        banner.setOnClickListener(v -> askForAccessibility());
        enable.setOnClickListener(v -> askForAccessibility());
        return banner;
    }

    /** Point d'état et texte : session en cours, ou état de la liaison. */
    private View stateLine() {
        LinearLayout state = Ui.row(this, 8);
        boolean inSession = SessionState.active();
        boolean online = "online".equals(SessionState.link) || "enrolled".equals(SessionState.link);
        int color = inSession ? Ui.RED : online ? Ui.OK_DOT : Ui.FAINT;
        View dot = new View(this);
        dot.setBackground(Ui.circle(color));
        state.addView(dot, new LinearLayout.LayoutParams(dp(8), dp(8)));
        String label = inSession ? getString(R.string.state_session, SessionState.technician)
                : getString(online ? R.string.state_ready : AgentService.linkLabel(SessionState.link));
        state.addView(Ui.text(this, label, 13, inSession ? Ui.RED : online ? Ui.OK_TEXT : Ui.MUTED, true));
        return state;
    }

    private TextView linkLine() {
        String detail = SessionState.linkDetail;
        String label = getString(AgentService.linkLabel(SessionState.link));
        if (detail != null && !detail.isEmpty() && !"online".equals(SessionState.link)) {
            label += " · " + detail;
        }
        return Ui.text(this, label, 12, Ui.FAINT, false);
    }

    private View tile(String label, String value, boolean warm) {
        LinearLayout t = Ui.column(this, 3);
        t.setBackground(Ui.round(this, warm ? Ui.WARN_BG : Ui.BG_HOME, 10));
        t.setPadding(dp(10), dp(10), dp(10), dp(10));
        t.addView(Ui.text(this, label, 11, warm ? Ui.WARN_LABEL : Ui.FAINT, false));
        t.addView(Ui.text(this, value, 14, warm ? Ui.WARN_TEXT : Ui.INK, true));
        return t;
    }

    private String battery(Device device) {
        if (device.batteryPercent < 0) {
            return getString(R.string.unknown);
        }
        return device.batteryPercent + " %" + (device.charging ? " · " + getString(R.string.charging) : "");
    }

    private String storage(Device device) {
        double gb = 1e9;
        return getString(R.string.storage_value, (device.storageTotal - device.storageFree) / gb,
                device.storageTotal / gb);
    }

    private String network(Device device) {
        if (device.network == null) {
            return getString(R.string.network_offline);
        }
        switch (device.network) {
            case "wifi":
                return getString(R.string.network_wifi);
            case "cellular":
                return getString(R.string.network_cellular);
            case "ethernet":
                return getString(R.string.network_ethernet);
            default:
                return getString(R.string.network_other);
        }
    }

    // --- Briques communes ----------------------------------------------------------------------

    private TextView logo(int sizeDp) {
        TextView logo = Ui.text(this, "✣", sizeDp * 0.55f, Color.WHITE, true);
        logo.setGravity(Gravity.CENTER);
        logo.setBackground(Ui.round(this, Ui.PRIMARY, sizeDp / 3.6f));
        return logo;
    }

    private View note(String text) {
        LinearLayout note = Ui.row(this, 10);
        note.setGravity(Gravity.TOP);
        note.setBackground(Ui.round(this, Ui.INFO, 12));
        note.setPadding(dp(14), dp(12), dp(14), dp(12));
        note.addView(Ui.text(this, "⛨", 15, Ui.INFO_TEXT, false));
        note.addView(Ui.text(this, text, 12, Ui.INFO_TEXT, false), new LinearLayout.LayoutParams(0, -2, 1f));
        return note;
    }

    private View footer() {
        String flavor = getString(R.string.build_flavor);
        String label = getString(R.string.footer_version, Native.version())
                + ("release".equals(flavor) ? "" : " · " + getString(R.string.footer_debug));
        TextView foot = Ui.mono(this, label, 11, "release".equals(flavor) ? Ui.FAINT : Ui.RED);
        foot.setGravity(Gravity.CENTER);
        // Licence AGPL, notices et code source (issue #257) : accessibles depuis chaque écran principal.
        TextView licence = Ui.text(this, getString(R.string.licence_link), 12, Ui.PRIMARY_TEXT, true);
        licence.setGravity(Gravity.CENTER);
        licence.setPadding(0, dp(8), 0, dp(8));
        licence.setOnClickListener(v -> startActivity(new Intent(this, LicenceActivity.class)));
        LinearLayout box = Ui.column(this, 0);
        box.addView(foot, Ui.fill(this, 0));
        box.addView(licence, Ui.fill(this, 0));
        return box;
    }

    private View scroll(View content) {
        ScrollView scroll = new ScrollView(this);
        scroll.setFillViewport(true);
        scroll.setBackgroundColor(Ui.BG);
        scroll.addView(content);
        return scroll;
    }
}
