package fr.pulsemyit.rmm;

import android.app.PendingIntent;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageInfo;
import android.content.pm.PackageInstaller;
import android.content.pm.PackageManager;
import android.content.pm.Signature;
import android.os.Build;
import android.util.Log;
import java.io.File;
import java.io.FileInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.Arrays;

/**
 * Installation d'une mise à jour poussée par la console (ADR 0020). Le cœur Rust a déjà téléchargé
 * l'APK avec le certificat épinglé et vérifié sa taille et son SHA-256 ; ici :
 *
 * <ol>
 *   <li>vérification du paquet lui-même : même nom, <b>même signataire</b> que l'application
 *       installée, version supérieure (un APK de débogage ou d'un autre signataire est refusé avant
 *       que l'utilisateur ne voie un dialogue voué à l'échec) ;</li>
 *   <li>installation par {@link PackageInstaller}, <b>avec la confirmation de l'utilisateur</b>
 *       (décision du commanditaire) ; l'issue arrive à {@link InstallReceiver}.</li>
 * </ol>
 */
final class Updater {
    static final String EXTRA_VERSION = "version";
    static final String EXTRA_PATH = "path";

    private static final String TAG = "RmmAgent";

    private Updater() {}

    /**
     * Mises à jour par la console : seulement dans la voie « serveur ». Distribuée par Google Play,
     * l'application est mise à jour par le Play Store (politique « Device and Network Abuse ») : le
     * cœur n'annonce pas l'auto-mise à jour et refuse l'ordre (ADR 0020, 03/12/2026).
     */
    static boolean enabled(Context context) {
        return "server".equals(context.getString(R.string.build_distribution));
    }

    static void install(Context context, String version, String path) {
        File apk = new File(path);
        String problem = enabled(context) ? verify(context, apk)
                : "mise à jour par Google Play, pas par la console";
        if (problem != null) {
            Log.w(TAG, "mise à jour " + version + " refusée : " + problem);
            Native.installResult(version, Native.INSTALL_FAILED, problem);
            if (!apk.delete()) {
                Log.d(TAG, "APK refusé non supprimé");
            }
            return;
        }
        PackageInstaller installer = context.getPackageManager().getPackageInstaller();
        PackageInstaller.SessionParams params =
                new PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL);
        params.setAppPackageName(context.getPackageName());
        if (Build.VERSION.SDK_INT >= 31) {
            // Décision du commanditaire : l'utilisateur confirme chaque mise à jour.
            params.setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_REQUIRED);
        }
        try {
            int sessionId = installer.createSession(params);
            try (PackageInstaller.Session session = installer.openSession(sessionId)) {
                try (InputStream in = new FileInputStream(apk);
                        OutputStream out = session.openWrite("base.apk", 0, apk.length())) {
                    byte[] buffer = new byte[64 * 1024];
                    int read;
                    while ((read = in.read(buffer)) > 0) {
                        out.write(buffer, 0, read);
                    }
                    session.fsync(out);
                }
                Intent result = new Intent(context, InstallReceiver.class)
                        .putExtra(EXTRA_VERSION, version)
                        .putExtra(EXTRA_PATH, path);
                int flags = PendingIntent.FLAG_UPDATE_CURRENT
                        | (Build.VERSION.SDK_INT >= 31 ? PendingIntent.FLAG_MUTABLE : 0);
                PendingIntent callback = PendingIntent.getBroadcast(context, sessionId, result, flags);
                session.commit(callback.getIntentSender());
                Log.i(TAG, "mise à jour " + version + " : installation demandée");
            }
        } catch (IOException | RuntimeException e) {
            Log.w(TAG, "mise à jour " + version + " : installation impossible", e);
            Native.installResult(version, Native.INSTALL_FAILED, e.getClass().getSimpleName());
        }
    }

    /** Motif du refus, ou {@code null} si le paquet peut remplacer l'application. */
    @SuppressWarnings("deprecation")
    static String verify(Context context, File apk) {
        PackageManager pm = context.getPackageManager();
        PackageInfo archive = pm.getPackageArchiveInfo(apk.getPath(), PackageManager.GET_SIGNING_CERTIFICATES);
        if (archive == null) {
            return "paquet illisible";
        }
        if (!context.getPackageName().equals(archive.packageName)) {
            return "paquet d'une autre application (" + archive.packageName + ")";
        }
        PackageInfo installed;
        try {
            installed = pm.getPackageInfo(context.getPackageName(), PackageManager.GET_SIGNING_CERTIFICATES);
        } catch (PackageManager.NameNotFoundException e) {
            return "application installée introuvable";
        }
        if (archive.signingInfo == null || installed.signingInfo == null) {
            return "signature absente";
        }
        Signature[] expected = installed.signingInfo.getApkContentsSigners();
        Signature[] actual = archive.signingInfo.getApkContentsSigners();
        if (!Arrays.equals(expected, actual)) {
            return "signataire différent de celui de l'application installée";
        }
        if (archive.getLongVersionCode() <= installed.getLongVersionCode()) {
            return "version " + archive.versionName + " non plus récente que " + installed.versionName;
        }
        return null;
    }
}
