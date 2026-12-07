package fr.pulsemyit.rmm;

import android.os.Handler;
import android.os.Looper;
import java.nio.ByteBuffer;

/**
 * Pont avec le cœur Rust ({@code librmm_agent_android.so}, crate {@code crates/agent-android},
 * module {@code bridge}). Les méthodes natives ne lèvent pas d'exception : une erreur est rendue en
 * texte (vide = réussite) ou journalisée dans logcat sous l'étiquette {@code RmmAgent}.
 */
final class Native {
    static {
        System.loadLibrary("rmm_agent_android");
    }

    /** Réponses à la demande de prise en main. */
    static final int ANSWER_REFUSE = 0;
    static final int ANSWER_ALLOW = 1;
    static final int ANSWER_VIEW_ONLY = 2;

    /** Issues d'une installation de mise à jour. */
    static final int INSTALL_REFUSED = 1;
    static final int INSTALL_FAILED = 2;

    /** Origines d'une demande d'aide : accueil (3b), « Pas encore » en fin de session (3f). */
    static final int HELP_FROM_HOME = 0;
    static final int HELP_FROM_SESSION_END = 1;

    private static final Handler MAIN = new Handler(Looper.getMainLooper());

    private Native() {}

    /** {@code selfUpdate} : faux dans la voie Google Play (le Play Store met l'application à jour). */
    static native String start(String filesDir, String cacheDir, boolean selfUpdate);

    static native void stop();

    /** {@code url} peut contenir le lien complet du QR code ({@code rmm-enroll:v1?…}). */
    static native String enroll(String filesDir, String url, String fingerprint, String token);

    /**
     * Cherche le lien d'enrôlement dans le plan Y d'une image de la caméra (tampon direct). Rend
     * {@code ""} (aucun QR code), {@code link:<lien>} ou {@code error:<motif>} (QR code qui n'est pas
     * un lien d'enrôlement). L'image n'est ni gardée ni envoyée.
     */
    static native String scanQr(ByteBuffer luma, int width, int height, int rowStride);

    static native boolean isConfigured(String filesDir);

    static native boolean isEnrolled(String filesDir);

    static native String forget(String filesDir);

    static native String version();

    static native void setDeviceInfo(String json);

    static native void answer(long request, int answer);

    static native void captureStarted(int width, int height);

    static native void captureRefused();

    static native void captureStopped();

    /** Téléphone verrouillé (ou écran éteint) pendant la capture : le cœur coupe la session. */
    static native void screenLocked();

    /** {@code rgba} : tampon direct du plan 0 d'une {@code Image} RGBA_8888. */
    static native void pushFrame(ByteBuffer rgba, int width, int height, int rowStride);

    static native void setPaused(boolean paused);

    /** Service d'accessibilité actif ou non (le cœur le signale à la console pendant une session). */
    static native void setControlAvailable(boolean available);

    static native void endSession();

    static native void installResult(String version, int status, String message);

    /**
     * Demande d'aide de l'utilisateur ({@code text} facultatif). Rend {@code ""} si elle est partie,
     * sinon {@code not_running}, {@code offline} ou {@code invalid}. Rien n'est mis en file hors
     * connexion.
     */
    static native String requestHelp(int origin, String text);

    /** Appelé par le cœur Rust (n'importe quel fil) : l'événement est traité sur le fil principal. */
    static void onEvent(final String json) {
        MAIN.post(() -> {
            AgentService service = AgentService.instance;
            if (service != null) {
                service.dispatch(json);
            }
        });
    }
}
