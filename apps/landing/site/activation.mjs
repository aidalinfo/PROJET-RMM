// Activation des formulaires du site (issues #205, #217) : SEUL drapeau, lu par les pages juridiques générées
// (site/juridique.mjs). Il règle trois passages que les textes juridiques réservent à l'activation des
// formulaires (« après activation seulement ») : la ligne « Liste d'attente et formulaires » du tableau de
// confidentialité, la puce Brevo de « Destinataires et transferts » et le paragraphe de la rubrique cookies
// sur ALTCHA et Brevo. Les formulaires `form[data-lead]` sont rendus par le composant `formulaire` ; le
// service les relaie à Brevo selon `CONSOLE_URL` (serve.mjs), réglage d'exécution que des pages statiques ne
// peuvent pas lire : ce drapeau est donc la seule condition de construction.
//
// À passer à `true` dans la release qui active les formulaires, après test effectif du chemin et du
// sous-traitant (docs/exploitation/formulaires-site.md), puis `pnpm --filter @rmm/landing pages`.
export const FORMULAIRES_ACTIFS = false
