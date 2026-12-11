# Règles d'interface pour ajouter un écran à la console PALMI

> Brandbook PALMI v0.2 « le mot cadré », 11 décembre 2026. **Proposition de travail, non appliquée au produit.**
> Les jetons cités sont ceux de `palmi.css` / `palmi.tokens.json` (kit v0.2). Tant que la console n'a pas adopté
> ces jetons, appliquer les mêmes règles avec ses variables actuelles.

---

## 1. Avant de coder : la mini-spec (5 lignes, dans la description de la tâche)

```
Écran de référence : connexion | parc | fiche d'un appareil | déploiements | confirmation | états | absent
Gabarit : liste | fiche | formulaire | réglages | authentification | aide
Action principale : <verbe + objet> (une seule, bouton primaire)
États : chargement · vide · aucun résultat · erreur · hors ligne (appareil) · accès refusé
Cible des actions : l'appareil, le groupe ou l'organisation, avec le nombre exact
```

## 2. Jetons : jamais de valeur en dur

- Couleurs : uniquement les rôles `--palmi-fond`, `--palmi-surface`, `--palmi-surface-2`, `--palmi-bordure`,
  `--palmi-texte`, `--palmi-texte-2`, `--palmi-texte-3`, `--palmi-primaire` (+ `-fort`, `-doux`),
  `--palmi-statut-*` (+ `-doux`), `--palmi-lateral-*`. Aucune couleur hex dans un composant.
- Tailles de texte : 28 (titre de page), 20 (section), 16 (lecture), 14 (corps), 13 (interface), 12 (petit),
  11 (légende). Rien d'autre, rien sous 11 px.
- Graisses : 400 pour lire, 500 pour les libellés, 600 pour les titres.
- Espacements en base 4 : 8 entre éléments liés, 16 entre groupes, 24 entre blocs, 48 entre sections.
- Rayons : 4 et 6 (badges), 8 (boutons, champs, cartes), 12 (panneaux, dialogues), 20 (tuiles), pilule (statuts).
- Hauteurs : bouton et champ 36 px, 44 px au doigt ; ligne de tableau 48 px, 40 px en mode dense.
- Durées : 120 ms (survol, focus), 200 ms (menus, onglets), 320 ms (panneaux, dialogues), courbe
  `cubic-bezier(.2, 0, 0, 1)`, à 0 si « réduire les animations ».

## 3. Règles d'usage

- **Une action primaire par zone**, à droite du titre ; le reste en secondaire.
- **Un statut = couleur + icône + mot** (« En ligne », « Échec », « Hors ligne »). Jamais la couleur seule.
- Toute action sur **plusieurs appareils** passe par un dialogue qui nomme la cible :
  titre « Exécuter un script sur 2 appareils ? », bouton « Exécuter sur 2 appareils » (jamais « OK » ni
  « Confirmer » seul), mention du journal d'audit.
- Danger : le libellé nomme l'action et la cible (« Supprimer l'appareil »).
- Un appareil hors ligne est signalé, jamais mis en file d'attente en silence.
- Pas de bouton pour une fonction non livrée (supervision, alertes, ticketing, SSO d'entreprise, vidéo des
  sessions de bureau).
- Noms de poste, versions, commandes, journaux : **Geist Mono**.
- Icônes : Material Symbols Rounded seulement ; 20 px dans la console, 24 px dans les en-têtes, 16 px dans
  les badges.
- Focus : anneau de 2 px, viseur en clair, viseur clair en sombre, toujours visible.

## 4. Mots

- Vouvoiement, présent, un verbe et un objet : « Relancer les échecs », pas « Cliquez ici pour relancer… ».
- Un avertissement à la mesure du risque : « Espace faible sur le disque D: », pas « ALERTE CRITIQUE ! ».
- On n'écrit pas : « inviolable », « zéro risque », « souverain », « certifié », « 100 % sécurisé », « en un clic »,
  « PALMI by Pulse myIT ».
- Dans une phrase : « PALMI » en capitales ; jamais « Palmi » ni « palmi » (le logo seul est en minuscules).
- Typographie : espace insécable avant « : ; ? ! », guillemets « », apostrophe ’, points de suspension « … ».

## 5. Avant de livrer

- [ ] Captures 1 280 × 800 en clair et en sombre, données fictives (`palmi.example`), jointes à la tâche.
- [ ] États vide, chargement, erreur et accès refusé visibles.
- [ ] Contraste ≥ 4,5:1 pour le texte, ≥ 3:1 pour les éléments graphiques et le focus, dans les deux thèmes
      (paires de référence : `contrastes.md`).
- [ ] Aucune couleur ni taille écrite en dur.
