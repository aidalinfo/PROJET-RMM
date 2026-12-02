package fr.pulsemyit.rmm.spike;

import android.app.Activity;
import android.app.KeyguardManager;
import android.content.Intent;
import android.graphics.Color;
import android.graphics.drawable.GradientDrawable;
import android.media.projection.MediaProjectionConfig;
import android.media.projection.MediaProjectionManager;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;
import android.view.Gravity;
import android.view.View;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.TextView;
import java.util.Locale;

/**
 * Demande de prise en main (maquette 3c) : plein écran façon appel entrant, affichée même sur
 * l'écran verrouillé. Autoriser ou Voir seulement ouvrent le dialogue système de capture (3d).
 */
public class RequestActivity extends Activity {
    private static final String TAG = "RmmSpike";
    private static final int REQUEST_CAPTURE = 1;

    private final Handler main = new Handler(Looper.getMainLooper());
    private View progress;
    private TextView countdown;
    private boolean answered;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setShowWhenLocked(true);
        setTurnScreenOn(true);
        getWindow().setStatusBarColor(Ui.DARK);
        getWindow().setNavigationBarColor(Ui.DARK);
        if (SessionState.mode != SessionState.Mode.PENDING) {
            finish();
            return;
        }
        setContentView(build());
        tick();
    }

    private int dp(float v) {
        return Ui.dp(this, v);
    }

    private View build() {
        boolean viewOnly = SessionState.viewOnlyRequested;
        String who = SessionState.technician;

        LinearLayout root = Ui.column(this, 16);
        root.setBackgroundColor(Ui.DARK);
        root.setGravity(Gravity.CENTER_HORIZONTAL);
        root.setPadding(dp(22), dp(72), dp(22), dp(24));

        TextView avatar = Ui.text(this, SessionState.initials(who), 26, Ui.PRIMARY, true);
        avatar.setGravity(Gravity.CENTER);
        GradientDrawable ring = Ui.circle(Ui.PRIMARY_SOFT);
        ring.setStroke(dp(3), Ui.PRIMARY_BRIGHT);
        avatar.setBackground(ring);
        root.addView(avatar, new LinearLayout.LayoutParams(dp(84), dp(84)));

        TextView title = Ui.text(this, who + (viewOnly ? " souhaite voir votre écran"
                : " souhaite prendre la main"), 22, Color.WHITE, true);
        title.setGravity(Gravity.CENTER);
        root.addView(title, Ui.fill(this, 0));
        TextView sub = Ui.text(this, "Demande reçue par le visualiseur du prototype", 13,
                Ui.DARK_MUTED, false);
        sub.setGravity(Gravity.CENTER);
        root.addView(sub, Ui.fill(this, 0));

        LinearLayout rights = Ui.column(this, 0);
        rights.setBackground(Ui.round(this, Ui.DARK_CARD, 14));
        rights.setPadding(dp(14), dp(6), dp(14), dp(6));
        rights.addView(right("◉   Voir votre écran"));
        if (!viewOnly) {
            rights.addView(right("☝   Toucher et saisir à votre place"));
        }
        root.addView(rights, Ui.fill(this, 0));

        root.addView(Ui.grow(this));

        TextView allow = Ui.pill(this, "Autoriser", Ui.PRIMARY_BRIGHT, Color.WHITE, 0, 50);
        allow.setOnClickListener(v -> accept(viewOnly));
        root.addView(allow, Ui.fill(this, 50));

        LinearLayout pair = Ui.row(this, 8);
        if (!viewOnly) {
            TextView view = Ui.pill(this, "Voir seulement", Color.TRANSPARENT, Color.WHITE,
                    Ui.DARK_LINE, 46);
            view.setTextSize(14);
            view.setOnClickListener(v -> accept(true));
            pair.addView(view, Ui.weight(this, 46));
        }
        TextView refuse = Ui.pill(this, "Refuser", Color.TRANSPARENT, Ui.DANGER_TEXT,
                Ui.DARK_LINE, 46);
        refuse.setTextSize(14);
        refuse.setOnClickListener(v -> refuse(SessionState.EndReason.REFUSED));
        pair.addView(refuse, Ui.weight(this, 46));
        root.addView(pair, Ui.fill(this, 0));

        LinearLayout timer = Ui.row(this, 10);
        FrameLayout track = new FrameLayout(this);
        track.setBackground(Ui.round(this, Ui.TRACK, 2));
        progress = new View(this);
        progress.setBackground(Ui.round(this, Ui.PRIMARY_BRIGHT, 2));
        track.addView(progress, new FrameLayout.LayoutParams(0, -1));
        timer.addView(track, new LinearLayout.LayoutParams(0, dp(3), 1f));
        countdown = Ui.mono(this, "", 11, Ui.DARK_MUTED);
        timer.addView(countdown);
        root.addView(timer, Ui.fill(this, 0));
        return root;
    }

    private TextView right(String label) {
        TextView t = Ui.text(this, label, 14, Color.WHITE, false);
        t.setPadding(0, dp(9), 0, dp(9));
        return t;
    }

    /** Compte à rebours du refus automatique ; ferme l'écran si la demande a disparu. */
    private void tick() {
        if (answered) {
            return;
        }
        if (SessionState.mode != SessionState.Mode.PENDING) {
            finish();
            return;
        }
        long left = SessionState.REQUEST_TIMEOUT_MS
                - (System.currentTimeMillis() - SessionState.requestedAt);
        if (left <= 0) {
            refuse(SessionState.EndReason.TIMEOUT);
            return;
        }
        countdown.setText(String.format(Locale.FRANCE, "Refus auto %d s", (left + 999) / 1000));
        View track = (View) progress.getParent();
        FrameLayout.LayoutParams p = (FrameLayout.LayoutParams) progress.getLayoutParams();
        p.width = (int) (track.getWidth() * left / (double) SessionState.REQUEST_TIMEOUT_MS);
        progress.setLayoutParams(p);
        main.postDelayed(this::tick, 250);
    }

    private void refuse(SessionState.EndReason reason) {
        answered = true;
        ControlService service = ControlService.instance;
        if (service != null) {
            service.refuse(reason);
        } else {
            SessionState.mode = SessionState.Mode.IDLE;
        }
        finish();
    }

    @Override
    public void onBackPressed() {
        refuse(SessionState.EndReason.REFUSED);
    }

    private void accept(boolean viewOnly) {
        answered = true;
        KeyguardManager keyguard = getSystemService(KeyguardManager.class);
        if (keyguard.isKeyguardLocked()) {
            // Le dialogue de capture ne s'affiche pas par-dessus l'écran verrouillé : déverrouiller d'abord.
            keyguard.requestDismissKeyguard(this, new KeyguardManager.KeyguardDismissCallback() {
                @Override
                public void onDismissSucceeded() {
                    startCapture(viewOnly);
                }

                @Override
                public void onDismissCancelled() {
                    answered = false;
                    tick();
                }
            });
            return;
        }
        startCapture(viewOnly);
    }

    private void startCapture(boolean viewOnly) {
        ControlService service = ControlService.instance;
        if (service == null) {
            finish();
            return;
        }
        service.onAccepted(viewOnly);
        MediaProjectionManager manager = getSystemService(MediaProjectionManager.class);
        Intent consent = Build.VERSION.SDK_INT >= 34
                // Android 14+ : impose l'écran entier, le choix « Une seule appli » disparaît.
                ? manager.createScreenCaptureIntent(MediaProjectionConfig.createConfigForDefaultDisplay())
                : manager.createScreenCaptureIntent();
        startActivityForResult(consent, REQUEST_CAPTURE);
    }

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        if (requestCode != REQUEST_CAPTURE) {
            return;
        }
        ControlService service = ControlService.instance;
        if (resultCode != RESULT_OK || data == null) {
            Log.i(TAG, "dialogue de capture annulé");
            if (service != null) {
                service.refuse(SessionState.EndReason.REFUSED);
            }
            finish();
            return;
        }
        // Android 14+ : le service de premier plan démarre avant getMediaProjection().
        startForegroundService(new Intent(this, CaptureService.class)
                .putExtra(CaptureService.EXTRA_RESULT_CODE, resultCode)
                .putExtra(CaptureService.EXTRA_RESULT_DATA, data));
        finish();
    }
}
