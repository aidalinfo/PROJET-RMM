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

## Valider ou refuser

- **Valider et exécuter** lance l’exécution, comme depuis **Scripts**. Un lien mène ensuite à son suivi ; l’agent lit le résultat de son côté.
- **Refuser** clôt la demande. Le motif est facultatif et rendu à l’agent.

Si aucun appareil n’est en ligne, la validation est impossible : rien ne serait exécuté, rien n’est mis en file d’attente. Si certains sont hors ligne, la console dit combien ne recevront pas l’ordre.

## Se reconnecter pour valider

Pour valider, votre connexion doit dater de moins de 15 minutes : un onglet resté ouvert ne suffit pas. Sinon, la console propose **Se reconnecter pour valider** : vous vous reconnectez avec votre mot de passe et votre second facteur, puis vous revenez sur la demande.

## Activer les actions des agents IA

Les propositions d’actions sont désactivées par défaut. Un propriétaire ou un administrateur les active dans **Paramètres › Politiques de sécurité**, après l’accès des agents IA en lecture. L’agent doit aussi avoir reçu votre consentement pour proposer des actions.

Tout est consigné dans **Événements** : le filtre **Agents IA** montre chaque appel de l’agent, chaque proposition avec son script intégral, et chaque décision.
