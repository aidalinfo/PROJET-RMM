// Clé IndexNow du site (issue #226). Une clé IndexNow est publique par construction : le moteur la relit à
// `<site>/<clé>.txt` pour vérifier que l'envoyeur contrôle le domaine. Ce n'est pas un secret.
// Pour la changer : nouvelle valeur (8 à 128 caractères hexadécimaux ou tirets), puis `pnpm --filter @rmm/landing pages`
// et la ligne COPY correspondante de build/landing/Dockerfile.
export const INDEXNOW_KEY = '77d8d71246d20ced54e13e8bf8b89043'
