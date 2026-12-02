package fr.aidalinfo.rmm.agent;

import android.app.AppOpsManager;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.net.Uri;
import android.os.Build;
import android.os.Process;
import android.provider.Settings;
import android.util.Log;

/**
 * Service d'accessibilité ({@link ControlService}) : sans lui, le technicien voit l'écran mais ne
 * peut ni toucher, ni appuyer sur Retour, Accueil ou Récents.
 *
 * <p>Une application ne peut ni s'accorder l'accessibilité ni lever les « paramètres restreints »
 * d'Android : elle ne peut qu'ouvrir le bon écran et guider l'utilisateur. D'où :
 * <ul>
 *   <li>l'état est remis au cœur ({@link Native#setControlAvailable}), qui le signale à la console
 *       pendant une session ;</li>
 *   <li>une notification persistante « Activer le contrôle à distance » tant qu'il manque ;</li>
 *   <li>l'écran {@link AccessibilityActivity}, ouvert au lancement, après l'accord d'une prise en
 *       main, ou à la demande du technicien.</li>
 * </ul>
 *
 * <p>Paramètres restreints (Android 13+, application installée hors d'un magasin) : lus par l'opération
 * d'AppOps {@code android:access_restricted_settings}, non publique mais lisible pour son propre UID.
 * {@code MODE_ERRORED} : bloqué, l'utilisateur n'a encore rien tenté (le menu ⋮ de la fiche de
 * l'application n'a pas l'entrée « Autoriser les paramètres restreints ») ; {@code MODE_IGNORED} :
 * bloqué, l'utilisateur a vu le refus d'Android, l'entrée du menu est là ; autre mode : autorisé. Si
 * l'opération est illisible (constructeur, version), l'état est {@link Restriction#UNKNOWN} et
 * l'écran procède par essais (voir {@link AccessibilityActivity}).
 */
final class Accessibility {
    private static final String TAG = "RmmAgent";
    private static final String OP_RESTRICTED_SETTINGS = "android:access_restricted_settings";
    /** Pas de constante publique dans le SDK 34 : action des paramètres d'Android 11 et plus. */
    private static final String ACTION_DETAILS = "android.settings.ACCESSIBILITY_DETAILS_SETTINGS";

    static final String CHANNEL = "accessibility";
    static final int NOTIFICATION_MISSING = 4;
    static final int NOTIFICATION_REQUESTED = 5;

    enum Restriction {
        /** Rien ne bloque (Android 12 et avant, application d'un magasin, ou déjà autorisé). */
        NONE,
        /** Bloqué, l'utilisateur doit d'abord essayer d'activer le service (refus d'Android). */
        UNTRIED,
        /** Bloqué, à lever depuis la fiche de l'application (⋮). */
        BLOCKED,
        /** État illisible sur ce téléphone. */
        UNKNOWN
    }

    private Accessibility() {}

    /** Le service est relié : gestes, actions système et saisie possibles. */
    static boolean active() {
        return ControlService.instance != null;
    }

    static Restriction restriction(Context context) {
        if (Build.VERSION.SDK_INT < 33) {
            return Restriction.NONE;
        }
        try {
            AppOpsManager ops = context.getSystemService(AppOpsManager.class);
            int mode = ops.unsafeCheckOpNoThrow(OP_RESTRICTED_SETTINGS, Process.myUid(),
                    context.getPackageName());
            return restrictionOf(mode);
        } catch (RuntimeException e) {
            // Opération inconnue de ce système (nom non résolu) : on ne sait pas.
            Log.i(TAG, "paramètres restreints : état illisible");
            return Restriction.UNKNOWN;
        }
    }

    /** Lecture du mode d'AppOps (isolée pour être lisible). */
    static Restriction restrictionOf(int mode) {
        switch (mode) {
            case AppOpsManager.MODE_ERRORED:
                return Restriction.UNTRIED;
            case AppOpsManager.MODE_IGNORED:
                return Restriction.BLOCKED;
            default:
                return Restriction.NONE;
        }
    }

    /**
     * Réglages du service, dans l'ordre d'essai : sa propre page (Android 12+), puis la liste des
     * services d'accessibilité. L'appelant tente chacun et passe au suivant si le système ne le
     * connaît pas ({@code ActivityNotFoundException}) : {@code resolveActivity} ne suffit pas,
     * l'application des Paramètres pouvant être hors de la visibilité des paquets (Android 11+).
     */
    static Intent[] serviceSettings(Context context) {
        Intent list = new Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS);
        if (Build.VERSION.SDK_INT < 31) {
            return new Intent[] {list};
        }
        Intent details = new Intent(ACTION_DETAILS).putExtra(Intent.EXTRA_COMPONENT_NAME,
                new ComponentName(context, ControlService.class).flattenToString());
        return new Intent[] {details, list};
    }

    /** Fiche de l'application (menu ⋮ › « Autoriser les paramètres restreints »). */
    static Intent appDetails(Context context) {
        return new Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                Uri.parse("package:" + context.getPackageName()));
    }

    static void createChannel(Context context) {
        context.getSystemService(NotificationManager.class).createNotificationChannel(new NotificationChannel(
                CHANNEL, context.getString(R.string.a11y_channel), NotificationManager.IMPORTANCE_DEFAULT));
    }

    private static PendingIntent openScreen(Context context, int code) {
        return PendingIntent.getActivity(context, code, new Intent(context, AccessibilityActivity.class)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK), PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
    }

    /**
     * Remet l'état au cœur et tient la notification « Activer le contrôle à distance » : présente
     * tant que le téléphone est relié et le service absent. Appelé à chaque changement possible
     * (service relié ou perdu, démarrage, retour dans l'application).
     */
    static void publish(Context context) {
        boolean active = active();
        Native.setControlAvailable(active);
        NotificationManager nm = context.getSystemService(NotificationManager.class);
        if (active || !Native.isConfigured(context.getFilesDir().getPath())) {
            nm.cancel(NOTIFICATION_MISSING);
            nm.cancel(NOTIFICATION_REQUESTED);
            return;
        }
        createChannel(context);
        nm.notify(NOTIFICATION_MISSING, new Notification.Builder(context, CHANNEL)
                .setSmallIcon(android.R.drawable.ic_menu_manage)
                .setContentTitle(context.getString(R.string.a11y_notif_title))
                .setContentText(context.getString(R.string.a11y_notif_text))
                .setStyle(new Notification.BigTextStyle().bigText(context.getString(R.string.a11y_notif_text)))
                .setOngoing(true)
                .setOnlyAlertOnce(true)
                .setContentIntent(openScreen(context, 4))
                .build());
    }

    /**
     * Le technicien demande l'activation pendant une session : l'écran est ouvert directement si
     * Android le permet, sinon par une notification urgente (plein écran sur un téléphone verrouillé,
     * bandeau sinon) : sans service d'accessibilité, l'application n'a pas l'exemption de lancement
     * en arrière-plan dont profite l'écran de demande.
     */
    static void requested(Context context) {
        if (active()) {
            return;
        }
        NotificationManager nm = context.getSystemService(NotificationManager.class);
        PendingIntent open = openScreen(context, 5);
        Notification.Builder builder = new Notification.Builder(context, AgentService.CHANNEL_REQUEST)
                .setSmallIcon(android.R.drawable.ic_menu_manage)
                .setContentTitle(context.getString(R.string.a11y_requested_title))
                .setContentText(context.getString(R.string.a11y_requested_text))
                .setCategory(Notification.CATEGORY_CALL)
                .setAutoCancel(true)
                .setContentIntent(open);
        if (Build.VERSION.SDK_INT < 34 || nm.canUseFullScreenIntent()) {
            builder.setFullScreenIntent(open, true);
        }
        nm.notify(NOTIFICATION_REQUESTED, builder.build());
        try {
            context.startActivity(new Intent(context, AccessibilityActivity.class)
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
        } catch (RuntimeException e) {
            Log.w(TAG, "accessibilité : lancement direct refusé, reste la notification", e);
        }
    }
}
