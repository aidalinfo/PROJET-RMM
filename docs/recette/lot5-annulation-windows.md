# Recette — annulation d'un déploiement sur un vrai Windows (#339)

**Statut : à jouer.** La CI vérifie la compilation Windows et le déroulé contre un faux système ; elle ne
lance aucun processus Windows. Machine : Windows 10, 11 ou Server x86_64, agent et serveur de cette version.

Installeur bloqué : n'importe quel EXE qui ouvre un assistant (par exemple l'agent OCS Inventory) déposé avec
l'argument `/s` si cet installeur ne le reconnaît pas. Suivre les processus avec
`Get-CimInstance Win32_Process | Select ProcessId,ParentProcessId,Name`.

| # | Geste | Attendu |
|---|---|---|
| 1 | Déployer l'EXE bloqué, attendre « Installation », annuler | En moins de 15 s, l'installeur **et ses enfants** ont disparu ; la cible est « Annulé », le motif cite les processus terminés et la limite de Windows Installer |
| 2 | Déployer deux EXE bloqués sur le même poste, annuler le premier | Le second installeur tourne toujours, sa cible reste « En cours » |
| 3 | Lancer le même EXE à la main sur le poste, déployer, annuler | L'exemplaire lancé à la main n'est pas touché |
| 4 | Annuler pendant le téléchargement d'un gros fichier | Rien n'est lancé, motif « annulée avant son lancement », `C:\ProgramData\rmm\packages` nettoyé |
| 5 | Annuler un MSI long, puis un paquet winget | Cible « Annulé », motif citant le service du système. **Relever** si le produit finit installé, défait ou partiel |
| 5 bis | Déployer un EXE qui embarque un MSI, annuler pendant l'écriture | Motif citant Windows Installer. **Relever** si `msiexec` continue et l'état final du produit |
| 5 ter | Couper le serveur de fichiers pendant le téléchargement (connexion figée), annuler | Annulé en quelques secondes, sans attendre 60 s. L'attente annulable est essayée en CI sous Linux, pas son branchement dans le service Windows |
| 6 | Pendant l'EXE bloqué : `Restart-Service` de l'agent | À la reconnexion, la cible passe en échec « interrompue par l'arrêt ou le redémarrage de l'agent » ; plus aucun installeur |
| 7 | Même chose en tuant le processus de l'agent, puis en redémarrant le poste | Idem |
| 8 | Couper le réseau du poste, annuler, rétablir | L'arrêt part à la reconnexion |
| 8 bis | Couper le réseau, laisser une installation réussir, redémarrer l'agent, rétablir | La cible est « Réussi », sans nouvelle installation |
| 8 ter | Couper le réseau, laisser une installation réussir, annuler, rétablir **sans** redémarrer l'agent | La cible est « Réussi », pas « Annulé » |
| 9 | Annuler avec un agent d'une version précédente | Journal : « Agent trop ancien… » ; l'installation se poursuit |
| 10 | Annuler une installation de correctifs Windows | Journal : l'installation ne s'interrompt pas ; le résultat est enregistré |
| 11 | Saisir `setup.exe /S` dans les arguments d'un paquet EXE | Avertissement affiché, enregistrement possible |
