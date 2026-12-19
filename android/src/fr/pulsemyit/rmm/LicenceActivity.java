package fr.pulsemyit.rmm;

import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.text.util.Linkify;
import android.view.View;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import android.widget.Toast;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;

/**
 * « Licence et code source » (issue #257) : l'application contient du code sous GNU AGPL-3.0, dont
 * le texte, le copyright, la mention d'absence de garantie et l'accès au code source doivent être
 * accessibles à l'utilisateur. Les textes ne sont jamais écrits dans le Java : ce sont les assets
 * {@code assets/licences/*} que build.sh ajoute à l'APK et à l'AAB (répertoire {@code LICENSES_DIR}
 * de la chaîne de construction). Le lien du code source vient de {@code SOURCE.txt}.
 */
public class LicenceActivity extends Activity {
    /** Répertoire des assets (voir android/build.sh). */
    private static final String DIR = "licences/";

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        getWindow().setStatusBarColor(Ui.BG);
        getWindow().getDecorView().setSystemUiVisibility(View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR);

        LinearLayout body = Ui.column(this, 14);
        body.setBackgroundColor(Ui.BG);
        body.setPadding(Ui.dp(this, 20), Ui.dp(this, 44), Ui.dp(this, 20), Ui.dp(this, 24));
        body.addView(Ui.text(this, getString(R.string.licence_title), 22, Ui.INK, true));

        // Copyright, puis mention de garantie (AGPL-3.0, article 15 : absence de garantie).
        body.addView(selectable(read("COPYRIGHT.txt"), 14, Ui.INK, false));
        body.addView(Ui.text(this, getString(R.string.licence_warranty), 13, Ui.MUTED, false));

        // Code source : lien lu dans SOURCE.txt (jamais en dur), ouvert par le navigateur.
        String source = read("SOURCE.txt");
        body.addView(Ui.text(this, getString(R.string.licence_source_title), 15, Ui.INK, true));
        TextView sourceText = selectable(source, 14, Ui.PRIMARY_TEXT, false);
        sourceText.setAutoLinkMask(Linkify.WEB_URLS);
        body.addView(sourceText);
        String url = firstUrl(source);
        if (url != null) {
            TextView open = Ui.pill(this, getString(R.string.licence_open_source), Ui.PRIMARY_SOFT, Ui.PRIMARY_TEXT, 0, 44);
            open.setOnClickListener(v -> openUrl(url));
            body.addView(open, Ui.fill(this, 44));
        }

        section(body, R.string.licence_text_title, "LICENSE");
        section(body, R.string.licence_notice_title, "NOTICE");
        section(body, R.string.licence_third_party_title, "THIRD-PARTY-NOTICES.txt");

        ScrollView scroll = new ScrollView(this);
        scroll.setFillViewport(true);
        scroll.setBackgroundColor(Ui.BG);
        scroll.addView(body);
        setContentView(Ui.fitSystemBars(scroll));
    }

    private void section(LinearLayout body, int title, String asset) {
        body.addView(Ui.text(this, getString(title), 15, Ui.INK, true));
        body.addView(selectable(read(asset), 12, Ui.INFO_TEXT, true));
    }

    private TextView selectable(String value, float sp, int color, boolean mono) {
        TextView t = mono ? Ui.mono(this, value, sp, color) : Ui.text(this, value, sp, color, false);
        t.setTextIsSelectable(true);
        return t;
    }

    /** Premier mot de {@code text} qui est une adresse http(s), ou {@code null}. */
    static String firstUrl(String text) {
        for (String word : text.split("\\s+")) {
            if (word.startsWith("https://") || word.startsWith("http://")) {
                return word;
            }
        }
        return null;
    }

    private void openUrl(String url) {
        try {
            startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(url)));
        } catch (ActivityNotFoundException e) {
            Toast.makeText(this, R.string.licence_no_browser, Toast.LENGTH_LONG).show();
        }
    }

    /** Contenu d'un asset ; un asset illisible est signalé à l'écran plutôt que masqué. */
    private String read(String name) {
        try (InputStream in = getAssets().open(DIR + name)) {
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            byte[] buffer = new byte[8192];
            int n;
            while ((n = in.read(buffer)) > 0) {
                out.write(buffer, 0, n);
            }
            return new String(out.toByteArray(), StandardCharsets.UTF_8).trim();
        } catch (IOException e) {
            return getString(R.string.licence_unreadable, name);
        }
    }
}
