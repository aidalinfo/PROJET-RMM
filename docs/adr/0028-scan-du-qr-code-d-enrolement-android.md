# ADR 0028 — Scan du QR code d'enrôlement dans l'application Android

- **Statut :** acceptée
- **Date :** 2 décembre 2026
- **Tâche Sève :** `t_mx66u45c0uav`
- **Complète :** ADR 0020 (prise en main des smartphones), point « Reste ouvert : lecture du QR par la
  caméra de l'application »
- **Points du CDC :** §4.2 (aucun code repris de MeshCentral ni de RustDesk), S5 et S11 (jeton
  d'enrôlement), S12 (audit des dépendances)

## Contexte

La console affiche le QR code d'enrôlement `rmm-enroll:v1?url=…&fp=…&token=…` (ADR 0020). L'agent ne
savait que l'ouvrir par intent, en comptant sur l'appareil photo du système. **Test réel** (Samsung
Galaxy Tab A8, Android 14, 2 décembre 2026) : l'appareil photo reconnaît le QR code mais ne propose
rien, car il n'ouvre que les liens web ; l'utilisateur ne peut pas s'enrôler en scannant, seulement en
collant ou en saisissant. Décision de l'humain : le QR code se scanne **dans l'application**.

## Options pour le décodage

1. **Google ML Kit / Play Services.** Écarté : dépendance Google, absente des appareils sans Play
   Services, et Gradle, que la chaîne `android/build.sh` n'a pas.
2. **`zxing-core` (Java, Apache-2.0) dans `build.sh`.** Possible, mais un jar téléchargé et vérifié à
   la main, hors de l'audit des dépendances (`cargo-audit` ne voit que `Cargo.lock`), sans test dans
   `seve test` (Java n'y est pas compilé).
3. **Décodage dans le cœur Rust, crate `rqrr` (retenu).** Rust pur, MIT OR Apache-2.0, sans le crate
   `image` (`default-features = false` ; dépendances `g2p`, `lru`). Inscrit dans `Cargo.lock`, donc
   audité par le job `audit`, et testé sous Linux comme le reste du cœur.

## Décision

- **Java capte, Rust décode.** `ScanActivity` ouvre la caméra arrière par **Camera2** (pas CameraX :
  pas de Gradle), aperçu plein écran sur une `SurfaceView` et, en parallèle, un `ImageReader`
  `YUV_420_888` vers 1280 × 720. Le plan Y (luminance) de la dernière image part au cœur par JNI
  (`Native.scanQr`, tampon direct, une image à la fois, les autres sont jetées).
- **Le cœur valide.** `qr::scan_luma` cherche les QR codes (`rqrr`) et ne retient que celui que
  `enroll::parse_link` accepte (seule fonction qui connaît le format). Réponse à Java : rien, `link:…`
  ou `error:…` (QR code lu mais refusé : lien https, version inconnue, champs invalides ; l'écran le
  dit).
- **Aucun enrôlement automatique.** Le lien lu revient à `MainActivity` et pré-remplit le champ,
  exactement comme un lien ouvert par intent ; l'utilisateur touche « Relier ». Le lien ouvert par un
  lecteur tiers reste accepté.
- **Caméra** : permission `CAMERA` demandée au moment du scan seulement ; refus → l'écran rappelle
  « Coller ». `uses-feature android.hardware.camera required="false"` : l'APK reste installable sans
  caméra, le bouton est alors masqué. Les images ne sont **ni enregistrées ni envoyées** ; elles ne
  passent pas par la chaîne de capture de la prise en main. Le lien décodé (qui porte le jeton) n'est
  pas journalisé.
- **Pas de code repris** : implémentation propre ; `rqrr` est une dépendance déclarée, pas du code
  transposé (rien à ajouter à `NOTICE`, comme pour les autres crates).

## Test réel et preuve

- `seve test` : tests de `qr` sur des QR codes générés dans le test (crate `qrcode`, dépendance de
  test) : lien valide, lien encodé en pourcentage sur un plan Y à lignes rembourrées (comme Android),
  lien https et version `v2` refusés, image vide, plans incohérents refusés avant décodage.
- À jouer sur la Galaxy Tab A8 avec l'APK de la release suivante : scan accepté puis « Relier »,
  permission refusée, QR code de téléchargement (https) refusé.

## Conséquences

- Le profil de livraison est en `panic = "abort"` : une panique de `rqrr` sur une image hostile
  fermerait l'application pendant le scan. Risque accepté (crate largement utilisée, tailles bornées
  et tampon vérifié avant l'appel) ; il ne touche ni le service de l'agent enrôlé ni la prise en main.
- L'aperçu est calé sur l'orientation de l'écran (une rotation recrée l'activité) ; la lecture ne
  dépend pas de l'orientation.
