package fr.pulsemyit.rmm.spike;

import android.content.Context;
import android.content.SharedPreferences;
import java.text.SimpleDateFormat;
import java.util.Date;
import java.util.Locale;

/**
 * État de la session du prototype, partagé entre le visualiseur, les services et les écrans. Dans le
 * produit, le téléphone enrôlé est relié au relais : la demande arrive par lui, sans code à saisir.
 */
final class SessionState {
    enum Mode { IDLE, PENDING, STARTING, CONTROL, VIEW, PAUSED }

    /** Qui a mis fin à la session : affiché dans le récapitulatif (3f). */
    enum EndReason { USER, TECHNICIAN, SYSTEM, REFUSED, TIMEOUT }

    static final long REQUEST_TIMEOUT_MS = 30_000L;

    private static final String PREFS = "sessions";

    static volatile Mode mode = Mode.IDLE;
    static volatile String technician = "";
    static volatile boolean viewOnlyRequested;
    static volatile long requestedAt;
    static volatile long startedAt;
    static volatile String message;
    static volatile boolean helpRequested;
    static volatile int gestures;
    static volatile int texts;
    static volatile int globals;

    private SessionState() {}

    /** Demande du technicien : refusée si une session est déjà ouverte. */
    static synchronized String request(String name, boolean viewOnly) {
        if (mode != Mode.IDLE) {
            return "busy";
        }
        technician = name == null || name.trim().isEmpty() ? "Technicien" : name.trim();
        viewOnlyRequested = viewOnly;
        requestedAt = System.currentTimeMillis();
        message = null;
        gestures = 0;
        texts = 0;
        globals = 0;
        mode = Mode.PENDING;
        return "ok";
    }

    static boolean active() {
        Mode m = mode;
        return m == Mode.CONTROL || m == Mode.VIEW || m == Mode.PAUSED;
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

    static String stateJson() {
        return String.format(Locale.ROOT,
                "{\"mode\":\"%s\",\"technician\":\"%s\",\"help_requested\":%b,\"started_at\":%d,"
                        + "\"gestures\":%d,\"texts\":%d}",
                mode.name().toLowerCase(Locale.ROOT), technician.replace("\"", ""), helpRequested,
                startedAt, gestures, texts);
    }

    /** Une ligne de l'historique local (« Dernières sessions »), la plus récente en tête. */
    static void remember(Context context, String kind, long durationMs) {
        String date = new SimpleDateFormat("d MMM HH:mm", Locale.FRANCE).format(new Date());
        String line = technician + " · " + kind + "\t" + date + " · "
                + Math.max(1, Math.round(durationMs / 60_000.0)) + " min";
        SharedPreferences prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE);
        String previous = prefs.getString("history", "");
        String[] lines = previous.isEmpty() ? new String[0] : previous.split("\n");
        StringBuilder next = new StringBuilder(line);
        for (int i = 0; i < Math.min(lines.length, 4); i++) {
            next.append('\n').append(lines[i]);
        }
        prefs.edit().putString("history", next.toString()).apply();
    }

    static String[] history(Context context) {
        String raw = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getString("history", "");
        return raw.isEmpty() ? new String[0] : raw.split("\n");
    }
}
