package fr.aidalinfo.rmm.agent;

import android.content.Context;

/**
 * Demande d'aide de l'utilisateur (lot 13) : envoyée au technicien par le cœur Rust
 * ({@link Native#requestHelp}), qui la refuse hors connexion au lieu de la garder en file.
 */
final class Help {
    /**
     * Texte libre : au plus 500 octets UTF-8 côté protocole. Un {@code char} Java (unité UTF-16) en
     * donne 3 au plus : 160 tiennent toujours.
     */
    static final int MAX_CHARS = 160;

    private Help() {}

    /** Envoie la demande ; rend {@code null} si elle est partie, sinon le message d'échec à afficher. */
    static String send(Context context, int origin, String text) {
        String code = Native.requestHelp(origin, text == null ? "" : text);
        if (code == null || code.isEmpty()) {
            return null;
        }
        switch (code) {
            case "offline":
                return context.getString(R.string.help_offline);
            case "invalid":
                return context.getString(R.string.help_invalid);
            default:
                return context.getString(R.string.help_not_running);
        }
    }
}
