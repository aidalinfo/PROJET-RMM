// Préparation des tests de composants (environnement Nuxt, happy-dom).
//
// Icônes : @nuxt/icon (fournisseur `server`, nuxt.config.ts) les demande à la route du serveur Nitro
// `/api/_nuxt_icon/<collection>.json?icons=…`, absente ici. Chaque demande échouait, et Iconify
// signalait l'échec par un `console.warn` différé (ses demandes sont groupées puis envoyées par une
// minuterie), parfois après la fin du dernier test du fichier : Vitest fermait alors le canal du
// processus de test pendant l'envoi de ce journal (« Closing rpc while onUserConsoleLog was pending »,
// EnvironmentTeardownError). Servir la route par une doublure ne suffit pas : une demande partie après
// le démontage de l'environnement échoue à son tour. Aucun test ne lit le dessin d'une icône : le
// composant d'icône de Nuxt UI (`UIcon`, nom `Icon`) et celui de @nuxt/icon (`NuxtIcon`) sont donc
// remplacés par des doublures vides, et aucune icône n'est jamais demandée.
import { config } from '@vue/test-utils'

config.global.stubs = { ...config.global.stubs, Icon: true, UIcon: true, NuxtIcon: true }
