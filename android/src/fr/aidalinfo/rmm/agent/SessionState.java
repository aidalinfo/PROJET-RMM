package fr.aidalinfo.rmm.agent;

import android.content.Context;
import android.content.SharedPreferences;
import java.text.DateFormat;
import java.util.Date;

/**
 * État affiché par l'application : liaison avec la passerelle et session de prise en main en cours.
 * La vérité est dans le cœur Rust (machine à états de la session) ; ceci n'en est que le reflet,
 * mis à jour sur le fil principal par {@link AgentService} à chaque événement reçu.
 */
final class SessionState {
    enum Mode { IDLE, PENDING, STARTING, CONTROL, VIEW, PAUSED }

    /** Qui a mis fin à la session (récapitulatif 3f). */
    enum EndReason { USER, TECHNICIAN, CAPTURE }

    private static final String PREFS = "sessions";
    private static final int HISTORY = 5;

    // Liaison : connecting, online, offline, enrolled, failed, stopped.
    static volatile String link = "stopped";
    static volatile String linkDetail;

    static volatile Mode mode = Mode.IDLE;
    static volatile long request;
    static volatile String technician = "";
    static volatile boolean viewOnlyRequested;
    static volatile long requestedAt;
    static volatile long timeoutMs = 30_000L;
    static volatile long startedAt;
    static volatile String message;
    static volatile boolean helpRequested;
    static volatile int gestures;
    static volatile int texts;

    /** Écran à rafraîchir quand l'état change (accueil). */
    static volatile Runnable listener;

    private SessionState() {}

    static void changed() {
        Runnable r = listener;
        if (r != null) {
            r.run();
        }
    }

    /** Nouvelle demande reçue du cœur. */
    static void requested(long id, String operator, boolean viewOnly, long timeoutSecs) {
        request = id;
        technician = operator;
        viewOnlyRequested = viewOnly;
        requestedAt = System.currentTimeMillis();
        timeoutMs = Math.max(5, timeoutSecs) * 1000L;
        message = null;
        gestures = 0;
        texts = 0;
        mode = Mode.PENDING;
        changed();
    }

    static boolean active() {
        Mode m = mode;
        return m == Mode.CONTROL || m == Mode.VIEW || m == Mode.PAUSED;
    }

    static void idle() {
        mode = Mode.IDLE;
        changed();
    }

    static String initials(String name) {
        String[] parts = name.trim().split("\\s+");
        StringBuilder out = new StringBuilder();
        for (String part : parts) {
            if (!part.isEmpty() && out.length() < 2) {
                out.append(Character.toUpperCase(part.charAt(0)));
            }
        }
        if (out.length() == 1 && parts[0].length() > 1) {
            out.append(Character.toUpperCase(parts[0].charAt(1)));
        }
        return out.length() == 0 ? "?" : out.toString();
    }

    /** Une ligne de l'historique local (« Dernières sessions »), la plus récente en tête. */
    static void remember(Context context, boolean viewOnly, long durationMs) {
        String kind = context.getString(viewOnly ? R.string.history_view : R.string.history_control);
        String date = DateFormat.getDateTimeInstance(DateFormat.SHORT, DateFormat.SHORT)
                .format(new Date());
        long minutes = Math.max(1, Math.round(durationMs / 60_000.0));
        String line = technician.replace('\t', ' ').replace('\n', ' ') + " · " + kind + "\t"
                + context.getString(R.string.history_when, date, minutes);
        SharedPreferences prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE);
        String previous = prefs.getString("history", "");
        String[] lines = previous.isEmpty() ? new String[0] : previous.split("\n");
        StringBuilder next = new StringBuilder(line);
        for (int i = 0; i < Math.min(lines.length, HISTORY - 1); i++) {
            next.append('\n').append(lines[i]);
        }
        prefs.edit().putString("history", next.toString()).apply();
    }

    static String[] history(Context context) {
        String raw = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getString("history", "");
        return raw.isEmpty() ? new String[0] : raw.split("\n");
    }

    static void clearHistory(Context context) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().clear().apply();
    }
}
