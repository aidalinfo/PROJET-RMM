# Valider une action d’un agent IA

Un agent IA branché sur la console (Claude, ChatGPT…) peut proposer d’exécuter un script sur des appareils. Rien ne s’exécute tant que vous ne l’avez pas validé sur cet écran.

## D’où vient la demande

L’agent vous donne un lien vers **Actions des agents IA**. La même demande apparaît dans le menu, avec le nombre de demandes qui attendent votre validation dans l’organisation active. Si le lien porte une autre organisation dont vous êtes membre, la console bascule sur elle et le dit.

Seule la personne pour qui l’agent agit peut valider ou refuser sa demande. Les autres membres la voient, sans pouvoir la trancher. Chaque demande se lit et se tranche sur sa propre page : il n’y a pas de validation groupée.

La demande expire 15 minutes après la proposition. Le temps restant est affiché en haut de l’écran.

## Lire l’écran avant de valider

Lisez tout, dans cet ordre :

1. **Le contexte d’exécution**, en tête : `SYSTEM` donne tous les droits sur l’appareil (root sous Linux et macOS) ; l’utilisateur connecté n’a que les droits de sa session.
2. **Le script intégral**, numéroté ligne par ligne. C’est exactement ce qui sera exécuté. Son empreinte SHA-256 est recalculée par votre navigateur : un écart est signalé en rouge. Les caractères invisibles sont rendus visibles et signalés.
3. **Les appareils**, avec leur système et leur état. Au-delà de 20, la liste se déplie.
4. **L’interpréteur et le délai**.
5. **La justification**, encadrée et étiquetée comme écrite par l’agent.

> [!WARNING]
> La justification est un texte de l’agent, pas une vérification. Un agent peut se tromper, ou avoir été manipulé par une consigne cachée dans un journal ou une sortie qu’il a lus. Fiez-vous au script, au contexte et aux appareils.

Si la demande cite un script de la bibliothèque, le texte affiché en est une copie figée au moment de la proposition : une modification ultérieure de la bibliothèque ne change pas ce qui sera exécuté.

Les **paramètres** du script (variables d’environnement qu’il lit) sont figés eux aussi et affichés sous le script, avec leurs valeurs : vérifiez-les autant que le script. Un agent IA ne passe jamais de valeur secrète : un script qui déclare un paramètre secret (clé Wi-Fi, jeton) se lance depuis la console.

## Valider ou refuser

- **Valider et exécuter** lance l’exécution, comme depuis **Scripts**. Un lien mène ensuite à son suivi ; l’agent lit le résultat de son côté.
- **Refuser** clôt la demande. Le motif est facultatif et rendu à l’agent.

Si aucun appareil n’est en ligne, la validation est impossible : rien ne serait exécuté, rien n’est mis en file d’attente. Si certains sont hors ligne, la console dit combien ne recevront pas l’ordre.

## Confirmer son identité pour valider

Pour valider, votre connexion doit dater de moins de 15 minutes : un onglet resté ouvert ne suffit pas. Sinon :

- **double authentification active** : la console vous demande le code à 6 chiffres de votre application d'authentification, puis valide la demande, sans vous reconnecter. Votre confirmation vaut 15 minutes. Après 5 codes faux, vous êtes déconnecté ;
- **sans double authentification** : la console propose **Se reconnecter pour valider** : vous vous reconnectez avec votre mot de passe, puis vous revenez sur la demande. Activez la double authentification dans **Paramètres › Sécurité** pour ne plus avoir à vous reconnecter.

## Activer les actions des agents IA

Les propositions d’actions sont désactivées par défaut. Un propriétaire ou un administrateur les active dans **Paramètres › Politiques de sécurité**, après l’accès des agents IA en lecture. L’agent doit aussi avoir reçu votre consentement pour proposer des actions.

Tout est consigné dans **Événements** : le filtre **Agents IA** montre chaque appel de l’agent, chaque proposition avec son script intégral, et chaque décision.

## Session de dépannage visuel

Un agent peut aussi proposer une **session de dépannage visuel** sur un appareil : il verra l’écran et utilisera la souris et le clavier pendant une durée bornée (5 à 30 minutes, 15 par défaut). L’écran de la demande le dit en clair, avec l’appareil et la durée.

- **Valider et ouvrir la session** exige, en plus, le droit de prise en main à distance. La validation est impossible tant que l’appareil est hors ligne ou qu’une session de bureau y est déjà ouverte : la demande reste alors en attente.
- Selon le mode de consentement du groupe, l’utilisateur de l’appareil voit une demande de prise en main au nom de « Agent IA (votre adresse) ». S’il refuse, la session se ferme.
- Une fois la session ouverte, la page de la demande montre la visionneuse : vous voyez en direct ce que fait l’agent, sur la même session. **Arrêter la session de l’agent** la coupe aussitôt, depuis la page ou depuis la liste.
- La session se ferme aussi à l’échéance, quand l’agent la termine, ou si le dépannage visuel est désactivé pour l’organisation.

> [!WARNING]
> Tout ce que l’agent tape est consigné en clair dans **Événements**. S’il faut un mot de passe, tapez-le vous-même dans la visionneuse : l’agent ne doit jamais le taper.

L’agent ne peut ni envoyer Ctrl+Alt+Suppr ni utiliser le presse-papiers. Chaque capture d’écran remise à l’agent est consignée par son empreinte (l’image n’est pas conservée), chaque clic et chaque frappe avec ses coordonnées ou son texte.

Le dépannage visuel s’active dans **Paramètres › Politiques de sécurité**, après les propositions d’actions.
