package fr.aidalinfo.rmm.agent;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.util.Log;

/**
 * Relance l'agent au démarrage du téléphone et **après une mise à jour** de l'application
 * ({@code MY_PACKAGE_REPLACED}) : la reconnexion avec la nouvelle version clôt la mise à jour côté
 * serveur. Ces deux diffusions sont exemptées des limites de lancement d'un service de premier plan.
 * Rien n'est lancé si le téléphone n'est pas enrôlé.
 */
public class BootReceiver extends BroadcastReceiver {
    @Override
    public void onReceive(Context context, Intent intent) {
        String action = intent.getAction();
        if (Intent.ACTION_BOOT_COMPLETED.equals(action) || Intent.ACTION_MY_PACKAGE_REPLACED.equals(action)) {
            try {
                AgentService.start(context);
            } catch (RuntimeException e) {
                Log.w("RmmAgent", "agent non relancé", e);
            }
        }
    }
}
