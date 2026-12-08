// Signe de la marque dans les courriels : l'icône « hub » de la console (AppLogo.vue), en blanc, posée
// sur le carré accent #156cdd dessiné par EmailShell.vue. Ni SVG ni `data:` (Gmail et Outlook les
// ignorent), ni pièce jointe (#138), ni image servie par la console (son filtre d'IP la refuserait aux
// proxys d'images) : un PNG public hébergé par la landing (apps/landing/email/rmm-hub.png, image
// rmm-landing, rmm.pulsemyit.fr). PNG 60×60 (affiché en 20×20) rendu depuis le tracé `hub-outline` de
// Material Symbols (Apache-2.0, voir NOTICE). Images bloquées : le carré bleu, le texte alternatif et le
// nom restent.

export const BRAND_MARK_URL = 'https://rmm.pulsemyit.fr/email/rmm-hub.png'
