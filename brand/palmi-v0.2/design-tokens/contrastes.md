# Contrastes calculés (WCAG 2.x)

Calcul : luminance relative sRGB, rapport (L1 + 0,05) / (L2 + 0,05). Généré par `_work/scripts/jetons.py`.
Seuils : 4,5:1 pour le texte courant, 3:1 pour le grand texte, les éléments graphiques et les anneaux de focus. Les lignes « déconseillé » documentent des paires à éviter.

| Paire | Avant-plan | Fond | Rapport | Seuil | Résultat |
|---|---|---|---|---|---|
| clair · texte / fond | `#2B0E34` | `#F8F7FD` | 16.22:1 | 4.5:1 | conforme |
| clair · texte-2 / fond | `#574E68` | `#F8F7FD` | 7.32:1 | 4.5:1 | conforme |
| clair · texte-3 / fond | `#685F78` | `#F8F7FD` | 5.64:1 | 4.5:1 | conforme |
| clair · primaire (lien) / fond | `#3B4FE0` | `#F8F7FD` | 5.83:1 | 4.5:1 | conforme |
| clair · texte / surface | `#2B0E34` | `#FFFFFF` | 17.28:1 | 4.5:1 | conforme |
| clair · texte-2 / surface | `#574E68` | `#FFFFFF` | 7.79:1 | 4.5:1 | conforme |
| clair · texte-3 / surface | `#685F78` | `#FFFFFF` | 6.01:1 | 4.5:1 | conforme |
| clair · primaire (lien) / surface | `#3B4FE0` | `#FFFFFF` | 6.21:1 | 4.5:1 | conforme |
| clair · texte / surface-2 | `#2B0E34` | `#F0EFF8` | 15.15:1 | 4.5:1 | conforme |
| clair · texte-2 / surface-2 | `#574E68` | `#F0EFF8` | 6.83:1 | 4.5:1 | conforme |
| clair · texte-3 / surface-2 | `#685F78` | `#F0EFF8` | 5.26:1 | 4.5:1 | conforme |
| clair · primaire (lien) / surface-2 | `#3B4FE0` | `#F0EFF8` | 5.44:1 | 4.5:1 | conforme |
| clair · sur-primaire / primaire (bouton) | `#FFFFFF` | `#3B4FE0` | 6.21:1 | 4.5:1 | conforme |
| clair · sur-primaire / primaire-fort (survol) | `#FFFFFF` | `#2F3FC0` | 8.10:1 | 4.5:1 | conforme |
| clair · focus / fond (anneau, graphique) | `#3B4FE0` | `#F8F7FD` | 5.83:1 | 3:1 | conforme |
| clair · lateral-texte / lateral-fond | `#ECEBFF` | `#2B0E34` | 14.73:1 | 4.5:1 | conforme |
| clair · lateral-texte-2 / lateral-fond | `#BDB3CC` | `#2B0E34` | 8.63:1 | 4.5:1 | conforme |
| clair · lateral-texte / lateral-actif | `#ECEBFF` | `#45265A` | 10.66:1 | 4.5:1 | conforme |
| clair · lateral-repere / lateral-fond | `#8C97FF` | `#2B0E34` | 6.57:1 | 3:1 | conforme |
| clair · statut succes / surface | `#1E7547` | `#FFFFFF` | 5.69:1 | 4.5:1 | conforme |
| clair · statut succes / son fond doux | `#1E7547` | `#E2F0E6` | 4.83:1 | 4.5:1 | conforme |
| clair · statut attention / surface | `#8F5300` | `#FFFFFF` | 6.17:1 | 4.5:1 | conforme |
| clair · statut attention / son fond doux | `#8F5300` | `#FAEDD5` | 5.33:1 | 4.5:1 | conforme |
| clair · statut erreur / surface | `#B0331D` | `#FFFFFF` | 6.29:1 | 4.5:1 | conforme |
| clair · statut erreur / son fond doux | `#B0331D` | `#FBE5DF` | 5.21:1 | 4.5:1 | conforme |
| clair · statut info / surface | `#3B4FE0` | `#FFFFFF` | 6.21:1 | 4.5:1 | conforme |
| clair · statut info / son fond doux | `#3B4FE0` | `#E4E6FC` | 5.04:1 | 4.5:1 | conforme |
| clair · statut neutre / surface | `#625A70` | `#FFFFFF` | 6.53:1 | 4.5:1 | conforme |
| clair · statut neutre / son fond doux | `#625A70` | `#EEEDF3` | 5.61:1 | 4.5:1 | conforme |
| sombre · texte / fond | `#F1EFF8` | `#1A0820` | 16.77:1 | 4.5:1 | conforme |
| sombre · texte-2 / fond | `#C3BCD2` | `#1A0820` | 10.41:1 | 4.5:1 | conforme |
| sombre · texte-3 / fond | `#A59DB6` | `#1A0820` | 7.37:1 | 4.5:1 | conforme |
| sombre · primaire (lien) / fond | `#8C97FF` | `#1A0820` | 7.26:1 | 4.5:1 | conforme |
| sombre · texte / surface | `#F1EFF8` | `#241030` | 15.47:1 | 4.5:1 | conforme |
| sombre · texte-2 / surface | `#C3BCD2` | `#241030` | 9.60:1 | 4.5:1 | conforme |
| sombre · texte-3 / surface | `#A59DB6` | `#241030` | 6.79:1 | 4.5:1 | conforme |
| sombre · primaire (lien) / surface | `#8C97FF` | `#241030` | 6.70:1 | 4.5:1 | conforme |
| sombre · texte / surface-2 | `#F1EFF8` | `#2E1A3B` | 13.90:1 | 4.5:1 | conforme |
| sombre · texte-2 / surface-2 | `#C3BCD2` | `#2E1A3B` | 8.62:1 | 4.5:1 | conforme |
| sombre · texte-3 / surface-2 | `#A59DB6` | `#2E1A3B` | 6.10:1 | 4.5:1 | conforme |
| sombre · primaire (lien) / surface-2 | `#8C97FF` | `#2E1A3B` | 6.02:1 | 4.5:1 | conforme |
| sombre · sur-primaire / primaire (bouton) | `#2B0E34` | `#8C97FF` | 6.57:1 | 4.5:1 | conforme |
| sombre · sur-primaire / primaire-fort (survol) | `#2B0E34` | `#A9B1FF` | 8.58:1 | 4.5:1 | conforme |
| sombre · focus / fond (anneau, graphique) | `#8C97FF` | `#1A0820` | 7.26:1 | 3:1 | conforme |
| sombre · lateral-texte / lateral-fond | `#ECEBFF` | `#13061A` | 16.74:1 | 4.5:1 | conforme |
| sombre · lateral-texte-2 / lateral-fond | `#A59DB6` | `#13061A` | 7.58:1 | 4.5:1 | conforme |
| sombre · lateral-texte / lateral-actif | `#ECEBFF` | `#2C1D45` | 13.07:1 | 4.5:1 | conforme |
| sombre · lateral-repere / lateral-fond | `#8C97FF` | `#13061A` | 7.47:1 | 3:1 | conforme |
| sombre · statut succes / surface | `#6BD39A` | `#241030` | 9.57:1 | 4.5:1 | conforme |
| sombre · statut succes / son fond doux | `#6BD39A` | `#173A2C` | 6.80:1 | 4.5:1 | conforme |
| sombre · statut attention / surface | `#F2BC5A` | `#241030` | 10.17:1 | 4.5:1 | conforme |
| sombre · statut attention / son fond doux | `#F2BC5A` | `#3A2E14` | 7.66:1 | 4.5:1 | conforme |
| sombre · statut erreur / surface | `#FF8F7A` | `#241030` | 7.94:1 | 4.5:1 | conforme |
| sombre · statut erreur / son fond doux | `#FF8F7A` | `#43211C` | 6.42:1 | 4.5:1 | conforme |
| sombre · statut info / surface | `#A9B1FF` | `#241030` | 8.74:1 | 4.5:1 | conforme |
| sombre · statut info / son fond doux | `#A9B1FF` | `#262A5C` | 6.64:1 | 4.5:1 | conforme |
| sombre · statut neutre / surface | `#B3ACC2` | `#241030` | 8.05:1 | 4.5:1 | conforme |
| sombre · statut neutre / son fond doux | `#B3ACC2` | `#2E2238` | 6.84:1 | 4.5:1 | conforme |
| marque · aubergine / lavande | `#2B0E34` | `#ECEBFF` | 14.73:1 | 4.5:1 | conforme |
| marque · aubergine / blanc | `#2B0E34` | `#FFFFFF` | 17.28:1 | 4.5:1 | conforme |
| marque · viseur / lavande | `#3B4FE0` | `#ECEBFF` | 5.29:1 | 4.5:1 | conforme |
| marque · viseur / blanc | `#3B4FE0` | `#FFFFFF` | 6.21:1 | 4.5:1 | conforme |
| marque · blanc / viseur (bouton) | `#FFFFFF` | `#3B4FE0` | 6.21:1 | 4.5:1 | conforme |
| marque · lavande / aubergine | `#ECEBFF` | `#2B0E34` | 14.73:1 | 4.5:1 | conforme |
| marque · viseur clair / aubergine | `#8C97FF` | `#2B0E34` | 6.57:1 | 4.5:1 | conforme |
| marque · aubergine / viseur clair (bouton sur sombre) | `#2B0E34` | `#8C97FF` | 6.57:1 | 4.5:1 | conforme |
| marque · viseur / brume (coins sur brume) | `#3B4FE0` | `#D6D3EA` | 4.25:1 | 3:1 | conforme |
| marque · aubergine / brume | `#2B0E34` | `#D6D3EA` | 11.82:1 | 4.5:1 | conforme |
| marque · viseur / aubergine (déconseillé) | `#3B4FE0` | `#2B0E34` | 2.78:1 | 3:1 | paire interdite (échec attendu) |
| marque · viseur clair / lavande (déconseillé) | `#8C97FF` | `#ECEBFF` | 2.24:1 | 3:1 | paire interdite (échec attendu) |
