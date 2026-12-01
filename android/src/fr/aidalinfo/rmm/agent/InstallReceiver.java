package fr.aidalinfo.rmm.agent;

import android.app.Notification;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageInstaller;
import android.util.Log;
import java.io.File;

/**
 * Issue d'une installation demandée par {@link Updater}. Confirmation attendue : le dialogue du
 * système est ouvert (et proposé en notification si Android refuse de l'ouvrir depuis l'arrière-plan).
 * Refus de l'utilisateur ou échec : remonté au cœur, qui rapporte {@code rejected} à la console.
 * Réussite : Android remplace l'application ; {@link BootReceiver} relance l'agent.
 */
public class InstallReceiver extends BroadcastReceiver {
    private static final String TAG = "RmmAgent";

    @Override
    public void onReceive(Context context, Intent intent) {
        String version = intent.getStringExtra(Updater.EXTRA_VERSION);
        String path = intent.getStringExtra(Updater.EXTRA_PATH);
        int status = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE);
        String message = intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE);
        switch (status) {
            case PackageInstaller.STATUS_PENDING_USER_ACTION:
                confirm(context, intent, version);
                return;
            case PackageInstaller.STATUS_SUCCESS:
                Log.i(TAG, "mise à jour " + version + " installée");
                break;
            case PackageInstaller.STATUS_FAILURE_ABORTED:
                Log.i(TAG, "mise à jour " + version + " refusée par l'utilisateur");
                Native.installResult(version, Native.INSTALL_REFUSED, "");
                break;
            default:
                Log.w(TAG, "mise à jour " + version + " en échec (" + status + ") : " + message);
                Native.installResult(version, Native.INSTALL_FAILED, message == null ? "" : message);
                break;
        }
        context.getSystemService(NotificationManager.class).cancel(AgentService.NOTIFICATION_UPDATE);
        if (path != null && !new File(path).delete()) {
            Log.d(TAG, "APK non supprimé du cache");
        }
    }

    @SuppressWarnings("deprecation")
    private static void confirm(Context context, Intent intent, String version) {
        Intent dialog = intent.getParcelableExtra(Intent.EXTRA_INTENT);
        if (dialog == null) {
            Native.installResult(version, Native.INSTALL_FAILED, "confirmation indisponible");
            return;
        }
        dialog.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        AgentService.createChannels(context);
        PendingIntent open = PendingIntent.getActivity(context, 3, dialog,
                PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
        Notification notification = new Notification.Builder(context, AgentService.CHANNEL_UPDATE)
                .setSmallIcon(android.R.drawable.stat_sys_download_done)
                .setContentTitle(context.getString(R.string.update_ready, version))
                .setContentText(context.getString(R.string.update_touch))
                .setContentIntent(open)
                .setAutoCancel(true)
                .build();
        context.getSystemService(NotificationManager.class).notify(AgentService.NOTIFICATION_UPDATE, notification);
        Context launcher = ControlService.instance != null ? ControlService.instance : context;
        try {
            launcher.startActivity(dialog);
        } catch (RuntimeException e) {
            Log.i(TAG, "dialogue d'installation non ouvert : reste la notification", e);
        }
    }
}
