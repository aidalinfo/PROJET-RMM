// Contenu des comparatifs « PALMI vs X » (issue #212), français. Texte validé après relecture juridique,
// repris mot pour mot de pages-vs-v2.md : ne pas reformuler ici. Le balisage est du Markdown léger (**gras**,
// adresses nues), rendu par vs.mjs. Source : issue #212 (commentaires).
import { mentionMcp } from './agents.mjs'
import { GEO } from './vs-geo.mjs'
import { prixDans } from './tarifs.mjs'

const BRUT_FR = [
  {
    "key": "palmi-vs-tactical-rmm",
    "nom": "Tactical RMM",
    "slug": "palmi-vs-tactical-rmm",
    "title": "PALMI vs Tactical RMM : deux RMM auto-hébergés comparés",
    "description": "Licence, prix, supervision, multi-clients : ce qui distingue PALMI (AGPL-3.0) et Tactical RMM, avec sources datées et limites des deux.",
    "h1": "PALMI ou Tactical RMM : lequel choisir pour gérer votre parc ?",
    "enBref": "PALMI et Tactical RMM sont deux RMM dont le serveur peut s'installer sur votre propre infrastructure ; l'éditeur de Tactical RMM propose aussi des instances hébergées payantes (offre « Hosted »). PALMI est publié sous AGPL-3.0, une licence open source, et une offre hébergée en France est prévue (liste d'attente SaaS) ; la licence de Tactical RMM indique qu'elle « n'est pas une licence de logiciel open source », et sa page de parrainage (sponsorship) indique le premier palier (55 $/mois) comme palier minimum requis pour les agents Windows signés, les agents Linux et macOS et le SSO. Tactical RMM fait de la supervision avec alertes ; PALMI ne propose pas de supervision ni d'alertes dans la version examinée.",
    "statut": "PALMI est en bêta (version {{VERSION}}).",
    "sections": [
      {
        "title": "En quoi PALMI et Tactical RMM diffèrent-ils ?",
        "blocks": [
          {
            "t": "table",
            "head": [
              "Critère",
              "PALMI",
              "Tactical RMM",
              "Source Tactical RMM (vérifiée le 19/12/2026)"
            ],
            "rows": [
              [
                "Prix",
                "Offre hébergée PALMI (SaaS), pas encore ouverte ; tarifs prévus à l'ouverture : {{P:mensuel}} HT par appareil et par mois dès un appareil, sans minimum ; ou {{P:annuel}} HT par appareil et par mois avec paiement annuel. De 101 à 500 appareils, chaque appareil au-delà du 100e est facturé {{P:palier}} HT par mois, ou {{P:palierAnnuel}} HT par mois avec paiement annuel ; les 100 premiers restent à {{P:mensuel}} HT (ou {{P:annuel}} HT en annuel). Exemple pour 250 appareils : {{P:exemple}} HT par mois en mensuel, {{P:exempleAnnuel}} HT par mois en annuel. Au-delà de 500 : sur devis. Liste d'attente SaaS. Auto-hébergé : disponible dès maintenant, sans frais de licence (AGPL-3.0).",
                "Auto-hébergé : parrainage (« sponsorship ») en 7 paliers, de 55 $/mois (600 $/an, palier suggéré pour moins de 200 agents) à 850 $/mois ; le premier palier est le palier minimum requis pour les agents Windows signés, les agents Linux et macOS et le SSO. Hébergé (offre « Hosted ») : Starter 65 $/mois ou 715 $/an (0 à 100 appareils), Essentials 80 $/mois ou 880 $/an (101 à 250), Professional 150 $/mois ou 1650 $/an (251 à 600), Business 280 $/mois ou 3080 $/an (nombre d'appareils sur demande). Les pages consultées ne précisent pas si les taxes sont incluses",
                "https://docs.tacticalrmm.com/sponsor/ et https://tacticalrmm.com/pricing/ (vérifiée le 19/12/2026)"
              ],
              [
                "Licence",
                "AGPL-3.0 (open source)",
                "Tactical RMM License Version 1.0 : « not an open-source software license » ; la licence autorise l'hébergement et l'usage pour gérer des réseaux internes ou clients, mais exige l'accord écrit préalable d'AmidaWare pour tout usage commercial ou à but lucratif (« all commercial use and/or for-profit service use ») et n'autorise pas son usage dans un autre service commercial ou à but lucratif, notamment le SaaS, l'hébergement géré, les services d'installation ou de configuration et la vente de services ou de produits ; vérifiez ses conditions directement auprès du concédant",
                "https://docs.tacticalrmm.com/license/"
              ],
              [
                "Auto-hébergement",
                "Disponible dès maintenant, sans frais de licence (AGPL-3.0) : serveur et agents PALMI téléchargeables publiquement (Windows, Linux, macOS, Android ; l'agent macOS n'est pas notarisé par Apple).",
                "Oui ; la licence autorise l'hébergement et l'usage pour gérer « in-house networks/systems and/or customer networks/systems »",
                "https://docs.tacticalrmm.com/license/"
              ],
              [
                "Lieu d'hébergement annoncé pour l'offre examinée",
                "Votre serveur (auto-hébergement disponible) ; offre hébergée par Pulse myIT en France prévue, pas encore ouverte (liste d'attente SaaS)",
                "Votre serveur : la licence autorise l'hébergement par l'utilisateur ; ou instance hébergée par l'éditeur (offre « Hosted »), dont le lieu d'hébergement n'est pas indiqué dans les pages consultées",
                "https://docs.tacticalrmm.com/license/ et https://tacticalrmm.com/pricing/ (vérifiée le 19/12/2026)"
              ],
              [
                "Multi-clients",
                "Organisation cloisonnée par client, 4 rôles",
                "Clients et sites ; rôles limitables aux clients ou sites autorisés (« Allowed Clients », « Allowed Sites »)",
                "https://docs.tacticalrmm.com/functions/permissions/"
              ],
              [
                "Bureau à distance",
                "Navigateur, consentement réglable par groupe",
                "« TeamViewer-like remote desktop control », intégration avec MeshCentral",
                "https://docs.tacticalrmm.com/"
              ],
              [
                "Scripts",
                "Bibliothèque par organisation, tâches planifiées avec rattrapage",
                "Scripts bash, batch, PowerShell, Python, Nushell, Deno ; exécuteur de tâches automatisées",
                "https://docs.tacticalrmm.com/"
              ],
              [
                "Déploiement de logiciels",
                "MSI, EXE, winget, .deb, .rpm",
                "Installation à distance via Chocolatey",
                "https://docs.tacticalrmm.com/"
              ],
              [
                "Correctifs Windows",
                "Oui, avec fenêtres de maintenance",
                "Oui (« Windows patch management »)",
                "https://docs.tacticalrmm.com/"
              ],
              [
                "Supervision et alertes",
                "\u2014",
                "Oui : vérifications CPU, disque, mémoire, services, scripts, journaux d'événements ; alertes e-mail, SMS, webhooks",
                "https://docs.tacticalrmm.com/"
              ],
              [
                "Systèmes",
                "Windows, Linux, macOS, Android",
                "Windows 7, 8.1, 10 et 11, Server 2008 R2, 2012 R2, 2016, 2019, 2022 et 2025 ; Linux avec systemd ; macOS Intel et Apple Silicon (agents Linux et macOS : premier palier de parrainage requis)",
                "https://docs.tacticalrmm.com/ et https://docs.tacticalrmm.com/sponsor/"
              ]
            ]
          }
        ]
      },
      {
        "title": "Quand choisir Tactical RMM plutôt que PALMI ?",
        "blocks": [
          {
            "t": "ul",
            "items": [
              "Vous avez besoin de **supervision et d'alertes** dans le même outil (vérifications CPU, disque, services, alertes par e-mail ou SMS). PALMI ne propose pas de supervision ni d'alertes dans la version examinée.",
              "Vous souhaitez consulter la documentation de Tactical RMM avant de choisir.",
              "Vous voulez des scripts en Python, Nushell ou Deno, ou l'installation de logiciels par Chocolatey."
            ]
          }
        ]
      },
      {
        "title": "Quand choisir PALMI ?",
        "blocks": [
          {
            "t": "ul",
            "items": [
              "Vous voulez une **licence open source** (AGPL-3.0), sous réserve du respect de ses conditions.",
              "Vous préférez un **service hébergé en France** plutôt que d'exploiter votre propre serveur : l'offre hébergée par Pulse myIT est prévue en France (le fournisseur et le périmètre des données seront confirmés avant l'ouverture) ; inscrivez-vous sur la liste d'attente SaaS.",
              "Vous voulez brancher **votre propre assistant IA** par le connecteur MCP. Serveur MCP et agents IA inclus, sans supplément par utilisateur ni par connexion d'agent IA. L'abonnement au fournisseur d'IA reste à la charge du client."
            ]
          }
        ]
      },
      {
        "title": "Comment passer de Tactical RMM à PALMI ?",
        "blocks": [
          {
            "t": "ol",
            "items": [
              "Installez le serveur PALMI auto-hébergé (Docker Compose), disponible dès maintenant sans frais de licence (AGPL-3.0) ; l'offre hébergée par Pulse myIT en France n'est pas encore ouverte (liste d'attente SaaS).",
              "Créez une organisation PALMI par client, puis invitez vos techniciens avec le bon rôle.",
              "Recréez vos scripts PowerShell et bash dans la bibliothèque PALMI, puis vos tâches planifiées et vos fenêtres de maintenance.",
              "Gardez ou ajoutez un outil de supervision : PALMI ne remplace pas les vérifications et alertes de Tactical RMM.",
              "Installez la dernière version publiée de l'agent PALMI (Windows, Linux, macOS ou Android, voir « Télécharger les agents PALMI »), de la même version que votre serveur, sur les appareils de chaque organisation, faites tourner les deux outils en parallèle et ne retirez l'ancien agent qu'après avoir vérifié que PALMI couvre les besoins de chaque appareil."
            ]
          }
        ]
      }
    ],
    "faqTitle": "Questions fréquentes",
    "faq": [
      {
        "q": "PALMI fait-il des alertes comme Tactical RMM ?",
        "a": [
          "Non. PALMI ne propose pas de supervision ni d'alertes dans la version examinée. Il couvre l'inventaire, le bureau et le terminal à distance, les scripts, le déploiement et les correctifs Windows. Pour la supervision, gardez un outil dédié."
        ]
      },
      {
        "q": "PALMI est-il vraiment gratuit ?",
        "a": [
          "Le logiciel est publié sous AGPL-3.0 et s'auto-héberge dès maintenant, sans frais de licence. L'offre hébergée (hébergement en France prévu), pas encore ouverte, sera payante ; tarifs prévus à l'ouverture : {{P:mensuel}} HT par appareil et par mois dès un appareil, sans minimum, ou {{P:annuel}} HT avec paiement annuel ; de 101 à 500 appareils, chaque appareil au-delà du 100e est facturé {{P:palier}} HT par mois, ou {{P:palierAnnuel}} HT avec paiement annuel (exemple pour 250 appareils : {{P:exemple}} HT par mois en mensuel, {{P:exempleAnnuel}} HT par mois en annuel). Inscrivez-vous sur la liste d'attente SaaS pour être prévenu de l'ouverture."
        ]
      },
      {
        "q": "Puis-je proposer PALMI hébergé à mes propres clients ?",
        "a": [
          "PALMI est publié sous AGPL-3.0 ; consultez le texte de la licence pour ses conditions (notamment l'article 13 sur l'utilisation à distance par réseau). Pour Tactical RMM (https://docs.tacticalrmm.com/license/, vérifié le 19/12/2026) : la licence autorise l'hébergement et l'usage pour gérer des réseaux internes ou clients, mais exige l'accord écrit préalable d'AmidaWare pour tout usage commercial ou à but lucratif (« all commercial use and/or for-profit service use ») et n'autorise pas son usage dans un autre service commercial ou à but lucratif, notamment le SaaS, l'hébergement géré, les services d'installation ou de configuration et la vente de services ou de produits ; vérifiez ses conditions directement auprès du concédant."
        ]
      }
    ],
    "note": "Comparaison réalisée par Pulse myIT. Versions, offres, périmètres et sources indiqués ci-dessus ; dernière vérification d’ensemble des sources : 19/12/2026 ; seules les lignes datées du 24/12/2026 ont été relues à cette date. Les caractéristiques et tarifs peuvent évoluer. Les noms de produits cités servent à les identifier ; Pulse myIT n'est affilié à aucun des éditeurs cités. Signaler une erreur : hello@pulsemyit.fr."
  },
  {
    "key": "palmi-vs-teamviewer",
    "nom": "TeamViewer",
    "slug": "palmi-vs-teamviewer",
    "title": "PALMI vs TeamViewer : alternative open source comparée",
    "description": "Prise en main à distance ou gestion de parc ? PALMI (AGPL-3.0, auto-hébergeable) face à TeamViewer : prix, fonctions, limites, sources datées.",
    "h1": "PALMI ou TeamViewer : quelle solution pour vos parcs gérés ?",
    "enBref": "TeamViewer est un logiciel propriétaire de prise en main à distance, vendu en licences facturées annuellement (par exemple Premium à 76,90 € HT par mois, 300 appareils gérés), avec la surveillance des appareils et la gestion des ressources en modules complémentaires. PALMI est un logiciel libre (AGPL-3.0) qui ajoute au bureau à distance dans le navigateur les scripts, le déploiement de logiciels et les correctifs Windows, inclus dans l'offre. PALMI fonctionne avec un agent installé sur chaque appareil administré ; aucun module sans installation n'est décrit ; PALMI ne prend pas en charge iOS et ne propose pas de supervision ni d'alertes dans la version examinée.",
    "statut": "PALMI est en bêta (version {{VERSION}}).",
    "sections": [
      {
        "title": "Assistance ponctuelle ou parc géré : quelle différence ?",
        "blocks": [
          {
            "t": "p",
            "text": "TeamViewer propose des solutions d'assistance à distance, dont les fonctions varient selon la licence et le système de l'appareil assisté. Son module QuickSupport, par exemple, fonctionne sans installation ni droits d'administration sous Windows ou macOS (https://www.teamviewer.com/en/global/support/knowledge-base/teamviewer-classic/modules/quicksupport/, vérifié le 19/12/2026). PALMI prend la main sur les appareils où son agent est installé ; il est pensé pour administrer les postes de plusieurs clients depuis un seul endroit."
          }
        ]
      },
      {
        "title": "En quoi PALMI et TeamViewer diffèrent-ils ?",
        "blocks": [
          {
            "t": "table",
            "head": [
              "Critère",
              "PALMI",
              "TeamViewer",
              "Source TeamViewer (vérifiée le 19/12/2026)"
            ],
            "rows": [
              [
                "Prix",
                "Offre hébergée PALMI (SaaS), pas encore ouverte ; tarifs prévus à l'ouverture : {{P:mensuel}} HT par appareil et par mois dès un appareil, sans minimum ; ou {{P:annuel}} HT par appareil et par mois avec paiement annuel. De 101 à 500 appareils, chaque appareil au-delà du 100e est facturé {{P:palier}} HT par mois, ou {{P:palierAnnuel}} HT par mois avec paiement annuel ; les 100 premiers restent à {{P:mensuel}} HT (ou {{P:annuel}} HT en annuel). Exemple pour 250 appareils : {{P:exemple}} HT par mois en mensuel, {{P:exempleAnnuel}} HT par mois en annuel. Au-delà de 500 : sur devis. Liste d'attente SaaS. Auto-hébergé : disponible dès maintenant, sans frais de licence (AGPL-3.0). Serveur MCP et agents IA inclus, sans supplément par utilisateur ni par connexion d'agent IA. L'abonnement au fournisseur d'IA reste à la charge du client.",
                "Prix mensuels HT de la page tarifs France, facturés annuellement, renouvellement automatique tous les 12 mois : Remote Access 15,90 € (1 utilisateur, 3 appareils gérés), Business 35,90 € (1 utilisateur, 200 appareils gérés), Premium 76,90 € (15 utilisateurs, 1 canal, 300 appareils), Corporate 164,90 € (30 utilisateurs, 3 canaux, 500 appareils) ; Tensor : licence personnalisée, prix non affiché (contacter les ventes)",
                "https://www.teamviewer.com/fr/pricing/overview/"
              ],
              [
                "Licence",
                "AGPL-3.0 (open source)",
                "Propriétaire (CLUF)",
                "https://www.teamviewer.com/fr/legal/eula/ (lien « CLUF » de la page tarifs)"
              ],
              [
                "Bureau à distance",
                "Navigateur, sur appareils avec agent, sans port à ouvrir chez le client",
                "Oui ; module QuickSupport sans installation ; enregistrement des sessions (« Enregistrer et restituer des sessions » dans la liste des fonctions de la page tarifs)",
                "https://www.teamviewer.com/fr/pricing/overview/ et https://www.teamviewer.com/en/global/support/knowledge-base/teamviewer-classic/modules/quicksupport/"
              ],
              [
                "Scripts",
                "Inclus : bibliothèque, tâches planifiées",
                "« Exécution de scripts à distance » dans le module complémentaire Surveillance des appareils",
                "https://www.teamviewer.com/fr/pricing/overview/"
              ],
              [
                "Déploiement de logiciels",
                "Inclus : MSI, EXE, winget, .deb, .rpm",
                "« Déploiement en masse » (installer et configurer TeamViewer sur plusieurs appareils), listé pour les licences Premium et Corporate ; la page des tarifs ne décrit pas de déploiement de logiciels tiers. La page « Asset and patch management » de TeamViewer ONE annonce : « Deploy software remotely and at scale »",
                "https://www.teamviewer.com/fr/pricing/overview/ (vérifiée le 19/12/2026) et https://www.teamviewer.com/en/platform/one/features/asset-patch-management/ (vérifiée le 24/12/2026)"
              ],
              [
                "Supervision et alertes",
                "\u2014",
                "Module complémentaire « Surveillance des appareils » (stratégies de surveillance, alertes instantanées), essai gratuit de 30 jours",
                "https://www.teamviewer.com/fr/pricing/overview/"
              ],
              [
                "IA / MCP",
                "Via le serveur MCP, un agent IA peut lire le parc et proposer des scripts, dont l'exécution nécessite une validation humaine dans la console. Il peut aussi demander une session de dépannage visuel de 5 à 30 minutes, suivie en direct, qu'une personne doit accepter dans la console avant qu'elle démarre. Serveur MCP et agents IA inclus, sans supplément par utilisateur ni par connexion d'agent IA. L'abonnement au fournisseur d'IA reste à la charge du client.",
                "TeamViewer IA à crédits : 25 (Business), 50 (Premium), 100 (Corporate), 150 (Tensor) ; TeamViewer IA : crédits indiqués pour Business, Premium, Corporate et Tensor ; aucun crédit indiqué pour Remote Access. Intégration MCP annoncée le 24/09/2026",
                "https://www.teamviewer.com/fr/pricing/overview/ et https://www.teamviewer.com/en/insights/introducing-teamviewer-model-context-protocol-integration/"
              ],
              [
                "Systèmes",
                "Windows, Linux, macOS, Android ; pas d'iOS",
                "Assistance aux appareils mobiles en extension ; sur iPhone et iPad, partage d'écran (« iOS does not allow the remote controlling of any iOS device »)",
                "https://www.teamviewer.com/fr/pricing/overview/ et https://www.teamviewer.com/en/global/support/knowledge-base/teamviewer-classic/mobile/ios/share-the-screen-on-your-ipad-iphone/"
              ]
            ]
          }
        ]
      },
      {
        "title": "Quand choisir TeamViewer plutôt que PALMI ?",
        "blocks": [
          {
            "t": "ul",
            "items": [
              "Vous dépannez **des appareils où rien n'est installé**, ou des particuliers : TeamViewer propose pour cela le module QuickSupport ; PALMI nécessite son agent.",
              "Vous avez besoin d'assistance à distance sur iPhone ou iPad : vérifiez les fonctions disponibles pour votre version iOS et votre licence TeamViewer.",
              "Vous voulez la **surveillance des appareils**, la gestion des ressources ou l'assistance mobile chez le même éditeur, en modules complémentaires."
            ]
          }
        ]
      },
      {
        "title": "Quand choisir PALMI ?",
        "blocks": [
          {
            "t": "ul",
            "items": [
              "Vous gérez **des parcs au quotidien** et voulez scripts, déploiement et correctifs Windows inclus, sans module.",
              "Vous voulez **lire le code** de l'agent et pouvoir auto-héberger le serveur, ou rejoindre la liste d'attente de l'offre hébergée en France.",
              "Vous travaillez pour **plusieurs clients** et voulez une organisation cloisonnée par client avec journal d'audit.",
              "Vous préférez un prix par appareil."
            ]
          }
        ]
      },
      {
        "title": "Comment passer de TeamViewer à PALMI ?",
        "blocks": [
          {
            "t": "ol",
            "items": [
              "Installez le serveur auto-hébergé, disponible dès maintenant sans frais de licence (AGPL-3.0), ou inscrivez-vous sur la liste d'attente de l'offre hébergée en France.",
              "Créez une organisation par client et invitez vos techniciens.",
              "Réglez le consentement par groupe (demander, notifier ou aucun) pour retrouver le comportement attendu par vos utilisateurs.",
              "Gardez TeamViewer pour le dépannage ponctuel sans agent si vous en avez besoin. Vérifiez la date de renouvellement et le préavis applicables à votre contrat TeamViewer.",
              "Installez la dernière version publiée de l'agent PALMI (Windows, Linux, macOS ou Android, voir « Télécharger les agents PALMI »), de la même version que votre serveur, sur les appareils de chaque organisation, faites tourner les deux outils en parallèle et ne retirez l'ancien agent qu'après avoir vérifié que PALMI couvre les besoins de chaque appareil."
            ]
          }
        ]
      }
    ],
    "faqTitle": "Questions fréquentes",
    "faq": [
      {
        "q": "PALMI peut-il dépanner un ordinateur sans rien installer ?",
        "a": [
          "PALMI fonctionne avec un agent installé sur chaque appareil. TeamViewer propose le module QuickSupport pour l'assistance ponctuelle sans installation."
        ]
      },
      {
        "q": "PALMI fonctionne-t-il sur iPhone et iPad ?",
        "a": [
          "Non, il n'y a pas d'agent iOS. PALMI prend en charge Windows, Linux, macOS et Android (sur Android, avec l'accord de l'utilisateur à chaque session)."
        ]
      },
      {
        "q": "PALMI fait-il de la supervision comme le module TeamViewer ?",
        "a": [
          "Non. PALMI ne propose pas de supervision ni d'alertes dans la version examinée, ni de sauvegarde ou d'antivirus managés. Il couvre la prise en main, les scripts, le déploiement de logiciels et les correctifs Windows."
        ]
      }
    ],
    "note": "Comparaison réalisée par Pulse myIT. Versions, offres, périmètres et sources indiqués ci-dessus ; dernière vérification d’ensemble des sources : 19/12/2026 ; seules les lignes datées du 24/12/2026 ont été relues à cette date. Les caractéristiques et tarifs peuvent évoluer. Les noms de produits cités servent à les identifier ; Pulse myIT n'est affilié à aucun des éditeurs cités. Signaler une erreur : hello@pulsemyit.fr."
  },
  {
    "key": "palmi-vs-meshcentral",
    "nom": "MeshCentral",
    "slug": "palmi-vs-meshcentral",
    "title": "PALMI vs MeshCentral : deux outils libres comparés",
    "description": "MeshCentral (Apache-2.0) et PALMI (AGPL-3.0) : prise en main, scripts, déploiement, correctifs, multi-clients. Ce que fait chacun, sources datées.",
    "h1": "PALMI ou MeshCentral : lequel choisir ?",
    "enBref": "MeshCentral et PALMI sont deux logiciels libres qu'on peut installer sur son serveur : MeshCentral sous Apache-2.0, PALMI sous AGPL-3.0. MeshCentral est une console web de prise en main et de gestion à distance, compatible Intel AMT ; PALMI propose, dans une même console, le bureau et le terminal à distance, le déploiement de logiciels (MSI, winget, .deb, .rpm), les correctifs Windows, les scripts planifiés et une organisation cloisonnée par client. PALMI ne propose pas de supervision ni d'alertes dans la version examinée. Pour MeshCentral, la documentation décrit l'envoi de notifications vers des messageries (Telegram, Discord, XMPP, CallMeBot, entre autres) ; vérifiez dans la documentation de la version utilisée si elles couvrent vos besoins d'alerte.",
    "statut": "PALMI est en bêta (version {{VERSION}}).",
    "sections": [
      {
        "title": "En quoi PALMI et MeshCentral diffèrent-ils ?",
        "blocks": [
          {
            "t": "table",
            "head": [
              "Critère",
              "PALMI",
              "MeshCentral",
              "Source MeshCentral (vérifiée le 19/12/2026)"
            ],
            "rows": [
              [
                "Prix",
                "Offre hébergée PALMI (SaaS), pas encore ouverte ; tarifs prévus à l'ouverture : {{P:mensuel}} HT par appareil et par mois dès un appareil, sans minimum ; ou {{P:annuel}} HT par appareil et par mois avec paiement annuel. De 101 à 500 appareils, chaque appareil au-delà du 100e est facturé {{P:palier}} HT par mois, ou {{P:palierAnnuel}} HT par mois avec paiement annuel ; les 100 premiers restent à {{P:mensuel}} HT (ou {{P:annuel}} HT en annuel). Exemple pour 250 appareils : {{P:exemple}} HT par mois en mensuel, {{P:exempleAnnuel}} HT par mois en annuel. Au-delà de 500 : sur devis. Liste d'attente SaaS. Auto-hébergé : disponible dès maintenant, sans frais de licence (AGPL-3.0).",
                "Logiciel libre sous Apache-2.0, sans frais de licence",
                "https://github.com/Ylianst/MeshCentral"
              ],
              [
                "Licence",
                "AGPL-3.0",
                "Apache-2.0",
                "https://github.com/Ylianst/MeshCentral"
              ],
              [
                "Auto-hébergement",
                "Disponible dès maintenant, sans frais de licence (AGPL-3.0) : serveur et agents PALMI téléchargeables publiquement (Windows, Linux, macOS, Android ; l'agent macOS n'est pas notarisé par Apple).",
                "Oui (serveur notamment sous Windows ou Linux)",
                "https://docs.meshcentral.com/meshcentral/"
              ],
              [
                "Lieu d'hébergement annoncé pour l'offre examinée",
                "Votre serveur (auto-hébergement disponible) ; offre hébergée par Pulse myIT en France prévue, pas encore ouverte (liste d'attente SaaS)",
                "Votre serveur",
                "https://docs.meshcentral.com/meshcentral/"
              ],
              [
                "Multi-clients",
                "Organisation cloisonnée par client, 4 rôles, audit par organisation",
                "« Domaines (Domains) » : chaque domaine a ses propres comptes et administrateurs ; groupes d'appareils",
                "https://docs.meshcentral.com/meshcentral/#domains"
              ],
              [
                "Bureau à distance",
                "Navigateur, consentement par groupe, Linux X11 et Wayland (GNOME, KDE Plasma)",
                "Navigateur, via l'agent Mesh, RDP ou Intel AMT ; terminal et fichiers",
                "https://docs.meshcentral.com/meshcentral/"
              ],
              [
                "Scripts",
                "Bibliothèque par organisation, sortie par appareil, tâches planifiées avec rattrapage",
                "Terminal pour « scripting or quick tasks with CLI tools »",
                "https://docs.meshcentral.com/meshcentral/"
              ],
              [
                "Supervision et alertes",
                "\u2014",
                "Notifications par messageries (Telegram, Discord, XMPP, CallMeBot) ; interface avec vues d'événements et de statistiques du serveur",
                "https://docs.meshcentral.com/messaging/ et https://docs.meshcentral.com/meshcentral/"
              ],
              [
                "Systèmes",
                "Windows, Linux, macOS, Android",
                "Agents Windows, Linux, macOS (11 et plus) et Android, Intel AMT sans agent ; le dépôt mentionne aussi un ajout de support de l'agent iOS (commit du 30/11/2026)",
                "https://docs.meshcentral.com/meshcentral/agents/ et https://github.com/Ylianst/MeshCentral"
              ]
            ]
          }
        ]
      },
      {
        "title": "Quand choisir MeshCentral plutôt que PALMI ?",
        "blocks": [
          {
            "t": "ul",
            "items": [
              "Vous utilisez **Intel AMT** (gestion hors bande) : MeshCentral le prend en charge.",
              "Le dépôt MeshCentral affiche environ 7 900 étoiles GitHub au 18/12/2026 ; cet indicateur ne mesure pas le nombre d'utilisateurs.",
              "Vous préférez une **licence permissive** (Apache-2.0) plutôt qu'une licence à réciprocité (AGPL-3.0).",
              "Votre besoin se limite à la prise en main, au terminal et aux fichiers."
            ]
          }
        ]
      },
      {
        "title": "Quand choisir PALMI ?",
        "blocks": [
          {
            "t": "ul",
            "items": [
              "Vous voulez, dans la même console, le **déploiement de logiciels**, les **correctifs Windows** et des **scripts planifiés** avec résultat par appareil.",
              "Vous gérez **plusieurs clients** et voulez une organisation cloisonnée par client, avec rôles et journal d'audit par organisation.",
              "Vous préférez un **service hébergé en France** plutôt que d'exploiter votre serveur : l'offre hébergée de PALMI est prévue en France (l'hébergeur sera annoncé avant l'ouverture), inscrivez-vous sur la liste d'attente SaaS.",
              "Vous voulez brancher **votre propre assistant IA** par le connecteur MCP. Serveur MCP et agents IA inclus, sans supplément par utilisateur ni par connexion d'agent IA. L'abonnement au fournisseur d'IA reste à la charge du client."
            ]
          }
        ]
      },
      {
        "title": "Comment passer de MeshCentral à PALMI ?",
        "blocks": [
          {
            "t": "ol",
            "items": [
              "Installez le serveur auto-hébergé (Docker Compose), disponible dès maintenant sans frais de licence (AGPL-3.0), ou inscrivez-vous sur la liste d'attente de l'offre hébergée en France.",
              "Créez une organisation par client (ou par domaine MeshCentral), puis invitez vos techniciens.",
              "Recréez vos scripts habituels dans la bibliothèque PALMI et planifiez-les.",
              "Gardez MeshCentral pour les machines gérées par Intel AMT si vous en avez.",
              "Installez la dernière version publiée de l'agent PALMI (Windows, Linux, macOS ou Android, voir « Télécharger les agents PALMI »), de la même version que votre serveur, sur les appareils de chaque organisation ; faites tourner les deux outils en parallèle et ne retirez l'ancien agent qu'après avoir vérifié que PALMI couvre les besoins de chaque appareil."
            ]
          }
        ]
      }
    ],
    "faqTitle": "Questions fréquentes",
    "faq": [
      {
        "q": "Les deux sont-ils gratuits ?",
        "a": [
          "Les deux logiciels s'auto-hébergent sans frais de licence. PALMI prévoit en plus une offre hébergée payante en France, pas encore ouverte (liste d'attente SaaS) ; tarifs prévus à l'ouverture : à partir de {{P:mensuel}} HT par appareil et par mois ({{P:annuel}} HT avec paiement annuel ; de 101 à 500 appareils, chaque appareil au-delà du 100e est facturé {{P:palier}} HT par mois, ou {{P:palierAnnuel}} HT en annuel ; exemple pour 250 appareils : {{P:exemple}} HT par mois en mensuel, {{P:exempleAnnuel}} HT par mois en annuel)."
        ]
      }
    ],
    "note": "Comparaison réalisée par Pulse myIT. Versions, offres, périmètres et sources indiqués ci-dessus ; dernière vérification d’ensemble des sources : 19/12/2026 ; seules les lignes datées du 24/12/2026 ont été relues à cette date. Les caractéristiques et tarifs peuvent évoluer. Les noms de produits cités servent à les identifier ; Pulse myIT n'est affilié à aucun des éditeurs cités. Signaler une erreur : hello@pulsemyit.fr."
  },
  {
    "key": "palmi-vs-rustdesk",
    "nom": "RustDesk",
    "slug": "palmi-vs-rustdesk",
    "title": "PALMI vs RustDesk : bureau à distance ou RMM ?",
    "description": "RustDesk (client et serveur libre) et PALMI sont sous AGPL-3.0. L'un est un logiciel de bureau à distance, l'autre un RMM multi-clients. Sources datées.",
    "h1": "PALMI ou RustDesk : lequel choisir ?",
    "enBref": "Le client et le serveur libre de RustDesk sont publiés sous AGPL-3.0, comme PALMI, et les deux s'auto-hébergent. RustDesk est d'abord un logiciel de bureau à distance, avec un serveur libre sans frais de licence et une offre Server Pro payante (à partir de 11,88 $/mois, facturée à l'année) ; PALMI est une console de gestion de parc multi-clients qui ajoute au bureau à distance les scripts, le déploiement de logiciels, les correctifs Windows et un journal d'audit par organisation. RustDesk propose une application iOS (App Store) ; sa documentation indique que l'iOS ne peut pas être contrôlé à distance. PALMI ne propose pas de supervision ni d'alertes dans la version examinée.",
    "statut": "PALMI est en bêta (version {{VERSION}}).",
    "sections": [
      {
        "title": "En quoi PALMI et RustDesk diffèrent-ils ?",
        "blocks": [
          {
            "t": "table",
            "head": [
              "Critère",
              "PALMI",
              "RustDesk",
              "Source RustDesk (vérifiée le 19/12/2026)"
            ],
            "rows": [
              [
                "Prix",
                "Offre hébergée PALMI (SaaS), pas encore ouverte ; tarifs prévus à l'ouverture : {{P:mensuel}} HT par appareil et par mois dès un appareil, sans minimum ; ou {{P:annuel}} HT par appareil et par mois avec paiement annuel. De 101 à 500 appareils, chaque appareil au-delà du 100e est facturé {{P:palier}} HT par mois, ou {{P:palierAnnuel}} HT par mois avec paiement annuel ; les 100 premiers restent à {{P:mensuel}} HT (ou {{P:annuel}} HT en annuel). Exemple pour 250 appareils : {{P:exemple}} HT par mois en mensuel, {{P:exempleAnnuel}} HT par mois en annuel. Au-delà de 500 : sur devis. Liste d'attente SaaS. Auto-hébergé : disponible dès maintenant, sans frais de licence (AGPL-3.0).",
                "Serveur libre : 0 $. Server Pro (auto-hébergé, « NOT a SaaS subscription ») : Individual 11,88 $/mois (1 utilisateur, 20 appareils), Basic 23,88 $/mois (10 utilisateurs, 100 appareils) ; offres « Customized » : +1,20 $ par utilisateur et +0,12 $ par appareil ; facturation annuelle",
                "https://rustdesk.com/pricing"
              ],
              [
                "Licence",
                "AGPL-3.0",
                "Client et serveur OSS sous AGPL-3.0 ; Server Pro : offre payante",
                "https://github.com/rustdesk/rustdesk, https://github.com/rustdesk/rustdesk-server et https://rustdesk.com/pricing"
              ],
              [
                "Auto-hébergement",
                "Disponible dès maintenant, sans frais de licence (AGPL-3.0) : serveur et agents PALMI téléchargeables publiquement (Windows, Linux, macOS, Android ; l'agent macOS n'est pas notarisé par Apple).",
                "Oui (OSS ou Pro ; script d'installation, Docker Compose ou paquet deb)",
                "https://rustdesk.com/docs/en/self-host/"
              ],
              [
                "Lieu d'hébergement annoncé pour l'offre examinée",
                "Votre serveur (auto-hébergement disponible) ; offre hébergée par Pulse myIT en France prévue, pas encore ouverte (liste d'attente SaaS)",
                "Votre serveur (« NOT a SaaS subscription »)",
                "https://rustdesk.com/pricing"
              ],
              [
                "Multi-clients",
                "Organisation cloisonnée par client, 4 rôles, audit par organisation",
                "Server Pro : console web, carnet d'adresses, contrôle d'accès ; accès entre groupes, OIDC et LDAP dans l'offre Basic",
                "https://rustdesk.com/pricing"
              ],
              [
                "Bureau à distance",
                "Navigateur, sur appareils avec agent",
                "Oui, application client ; client web Server Pro sous condition de volume (utilisateurs × 10 + appareils ≥ 400)",
                "https://rustdesk.com/pricing"
              ],
              [
                "Systèmes",
                "Windows, Linux (X11, Wayland GNOME et KDE Plasma), macOS, Android ; pas d'iOS",
                "Windows, macOS, Linux, Android, Web ; iOS en contrôleur (« iOS (cannot be controlled remotely) »)",
                "https://rustdesk.com/docs/en/client/"
              ]
            ]
          }
        ]
      },
      {
        "title": "Quand choisir RustDesk plutôt que PALMI ?",
        "blocks": [
          {
            "t": "ul",
            "items": [
              "Votre besoin est **uniquement le bureau à distance**, avec un serveur léger que vous hébergez.",
              "Vous voulez **piloter depuis un iPhone ou un iPad** avec le client iOS de RustDesk, ou utiliser une application de bureau côté technicien.",
              "Le dépôt du client RustDesk affichait environ 136 000 étoiles GitHub le 18/12/2026 (https://github.com/rustdesk/rustdesk) ; cet indicateur ne mesure pas le nombre d'utilisateurs.",
              "Un petit volume vous suffit : Server Pro Individual couvre 20 appareils pour 11,88 $/mois facturés à l'année."
            ]
          }
        ]
      },
      {
        "title": "Quand choisir PALMI ?",
        "blocks": [
          {
            "t": "ul",
            "items": [
              "Vous voulez, en plus de la prise en main, **les scripts, le déploiement de logiciels et les correctifs Windows**.",
              "Vous gérez **plusieurs clients**, avec une organisation cloisonnée et un journal d'audit chacune.",
              "Vous voulez un **inventaire** matériel et logiciel par appareil et les **journaux d'événements Windows** sans ouvrir de session.",
              "Vous préférez un service hébergé en France : l'offre hébergée de PALMI est prévue en France (liste d'attente SaaS) ; le fournisseur et le périmètre des données seront confirmés avant l'ouverture."
            ]
          },
          {
            "t": "p",
            "text": "Selon votre besoin, vous pouvez utiliser RustDesk pour le dépannage et PALMI pour la gestion du parc (avis éditorial de Pulse myIT)."
          }
        ]
      },
      {
        "title": "Comment passer de RustDesk à PALMI ?",
        "blocks": [
          {
            "t": "ol",
            "items": [
              "Installez le serveur auto-hébergé (Docker Compose), disponible dès maintenant sans frais de licence (AGPL-3.0), ou inscrivez-vous sur la liste d'attente de l'offre hébergée en France.",
              "Créez une organisation par client et invitez vos techniciens.",
              "Réglez le consentement par groupe pour la prise en main.",
              "Gardez RustDesk si vous avez besoin de son application iOS (iPhone, iPad) ou d'un dépannage ponctuel sur un appareil où l'agent PALMI n'est pas installé.",
              "Installez la dernière version publiée de l'agent PALMI (Windows, Linux, macOS ou Android, voir « Télécharger les agents PALMI »), de la même version que votre serveur, sur les appareils de chaque organisation, faites tourner les deux outils en parallèle et ne retirez l'ancien agent qu'après avoir vérifié que PALMI couvre les besoins de chaque appareil."
            ]
          }
        ]
      }
    ],
    "faqTitle": "Questions fréquentes",
    "faq": [
      {
        "q": "PALMI et RustDesk ont-ils la même licence ?",
        "a": [
          "Oui pour le client et le serveur libre de RustDesk : AGPL-3.0, comme PALMI. RustDesk Server Pro est en revanche une offre payante."
        ]
      },
      {
        "q": "PALMI permet-il de piloter depuis un iPhone ?",
        "a": [
          "PALMI n'a pas d'agent iOS (iOS et iPadOS ne sont pas pris en charge) et pas d'application dédiée au technicien : tout se fait dans la console web."
        ]
      },
      {
        "q": "PALMI fait-il de la supervision ?",
        "a": [
          "Non, PALMI ne propose pas de supervision ni d'alertes dans la version examinée."
        ]
      }
    ],
    "note": "Comparaison réalisée par Pulse myIT. Versions, offres, périmètres et sources indiqués ci-dessus ; dernière vérification d’ensemble des sources : 19/12/2026 ; seules les lignes datées du 24/12/2026 ont été relues à cette date. Les caractéristiques et tarifs peuvent évoluer. Les noms de produits cités servent à les identifier ; Pulse myIT n'est affilié à aucun des éditeurs cités. Signaler une erreur : hello@pulsemyit.fr."
  },
  {
    "key": "palmi-vs-ninjaone",
    "nom": "NinjaOne",
    "slug": "palmi-vs-ninjaone",
    "title": "PALMI vs NinjaOne : RMM libre et auto-hébergeable",
    "description": "Prix par appareil, code ouvert, hébergement : ce qui distingue PALMI (AGPL-3.0) de NinjaOne, et ce que NinjaOne fait de plus. Sources datées.",
    "h1": "PALMI ou NinjaOne : lequel choisir pour vos clients ?",
    "enBref": "NinjaOne est une plateforme commerciale de gestion IT en SaaS (RMM, correctifs, sauvegarde, MDM, accès à distance), qui ne publie pas sa grille complète : sa page tarifs indique de 1,50 $ par appareil et par mois à 10 000 appareils jusqu'à 3,75 $ à 50 appareils ou moins, avec des prix variables selon la région et les produits, pour l'instance commerciale hors FedRAMP. PALMI est un RMM libre (AGPL-3.0), auto-hébergeable dès maintenant sans frais de licence, avec une offre hébergée en France prévue (liste d'attente SaaS), qui couvre certaines fonctions de prise en main, scripts, déploiement et correctifs Windows pour plusieurs clients. PALMI ne propose pas de supervision ni d'alertes dans la version examinée, ni de sauvegarde managée des appareils, ni de ticketing : NinjaOne couvre un périmètre plus large.",
    "statut": "PALMI est en bêta (version {{VERSION}}).",
    "sections": [
      {
        "title": "En quoi PALMI et NinjaOne diffèrent-ils ?",
        "blocks": [
          {
            "t": "table",
            "head": [
              "Critère",
              "PALMI",
              "NinjaOne",
              "Source NinjaOne (vérifiée le 19/12/2026)"
            ],
            "rows": [
              [
                "Prix",
                "Offre hébergée PALMI (SaaS), pas encore ouverte ; tarifs prévus à l'ouverture : {{P:mensuel}} HT par appareil et par mois dès un appareil, sans minimum ; ou {{P:annuel}} HT par appareil et par mois avec paiement annuel. De 101 à 500 appareils, chaque appareil au-delà du 100e est facturé {{P:palier}} HT par mois, ou {{P:palierAnnuel}} HT par mois avec paiement annuel ; les 100 premiers restent à {{P:mensuel}} HT (ou {{P:annuel}} HT en annuel). Exemple pour 250 appareils : {{P:exemple}} HT par mois en mensuel, {{P:exempleAnnuel}} HT par mois en annuel. Au-delà de 500 : sur devis. Liste d'attente SaaS. Auto-hébergé : disponible dès maintenant, sans frais de licence (AGPL-3.0). Serveur MCP et agents IA inclus, sans supplément par utilisateur ni par connexion d'agent IA. L'abonnement au fournisseur d'IA reste à la charge du client.",
                "Grille complète non publiée (« we don't publicly list our full pricing »). « As low as » 1,50 $ par appareil et par mois à 10 000 appareils, 3,75 $ à 50 appareils ou moins ; varie selon la région et les produits ; instance commerciale hors FedRAMP. Essai gratuit de 14 jours",
                "https://www.ninjaone.com/pricing/"
              ],
              [
                "Mode de fourniture",
                "Disponible dès maintenant, sans frais de licence (AGPL-3.0) : serveur et agents PALMI téléchargeables publiquement (Windows, Linux, macOS, Android ; l'agent macOS n'est pas notarisé par Apple). Offre hébergée par Pulse myIT en France prévue, pas encore ouverte (liste d'attente SaaS).",
                "Plateforme SaaS (« SaaS-native platform »)",
                "https://www.ninjaone.com/msp/ (vérifiée le 24/12/2026)"
              ],
              [
                "Multi-clients",
                "Organisation cloisonnée par client, 4 rôles",
                "Offre dédiée aux MSP (« 100,000+ endpoints per tenant »)",
                "https://www.ninjaone.com/msp/"
              ],
              [
                "Bureau à distance",
                "Navigateur, consentement par groupe",
                "« Remote Access » proposé parmi les produits",
                "https://www.ninjaone.com/pricing/"
              ],
              [
                "Scripts",
                "Bibliothèque, tâches planifiées",
                "Oui (« Script deployment tool », « condition-based script deployments »)",
                "https://www.ninjaone.com/rmm/"
              ],
              [
                "Déploiement de logiciels",
                "MSI, EXE, winget, .deb, .rpm",
                "Oui, sur Windows, macOS et Linux",
                "https://www.ninjaone.com/software-deployment/"
              ],
              [
                "Correctifs",
                "Windows seulement",
                "Windows, macOS, Linux et applications tierces",
                "https://www.ninjaone.com/rmm/"
              ],
              [
                "Supervision et alertes",
                "\u2014",
                "Oui (surveillance en temps réel, notification automatique des techniciens)",
                "https://www.ninjaone.com/rmm/"
              ],
              [
                "IA / MCP",
                "Via le serveur MCP, un agent IA peut lire le parc et proposer des scripts, dont l'exécution nécessite une validation humaine dans la console. Il peut aussi demander une session de dépannage visuel de 5 à 30 minutes, suivie en direct, qu'une personne doit accepter dans la console avant qu'elle démarre. Serveur MCP et agents IA inclus, sans supplément par utilisateur ni par connexion d'agent IA. L'abonnement au fournisseur d'IA reste à la charge du client.",
                "Serveur MCP en accès anticipé : lecture, scripts, redémarrage, tickets",
                "https://www.ninjaone.com/docs/ticketing/katana-ai-getting-started-with-the-model-context-protocol/ (vérifiée le 24/12/2026)"
              ],
              [
                "Systèmes",
                "Windows, Linux, macOS, Android ; pas d'iOS",
                "Windows, macOS, Linux ; appareils mobiles Android et Apple via MDM",
                "https://www.ninjaone.com/rmm/ et https://www.ninjaone.com/mdm/"
              ]
            ]
          },
          {
            "t": "p",
            "text": "Hors tableau : NinjaOne propose aussi sauvegarde, MDM et ticketing (https://www.ninjaone.com/pricing/ et menu produits du site, vérifiés le 19/12/2026). PALMI ne propose ni sauvegarde managée ni ticketing, et ne prend pas en charge iOS/iPadOS."
          }
        ]
      },
      {
        "title": "Quand choisir NinjaOne plutôt que PALMI ?",
        "blocks": [
          {
            "t": "ul",
            "items": [
              "Vous voulez **une seule plateforme** pour la supervision, les alertes, la sauvegarde, le MDM et le ticketing.",
              "Vous avez besoin de **correctifs macOS ou Linux**, ou de la gestion d'appareils mobiles Android et Apple via MDM : PALMI ne gère les correctifs que sous Windows.",
              "Vous gérez un **très grand parc** : NinjaOne annonce plus de 100 000 appareils par tenant.",
              "Vous préférez un service SaaS, et le modèle sur devis vous convient."
            ]
          }
        ]
      },
      {
        "title": "Quand choisir PALMI ?",
        "blocks": [
          {
            "t": "ul",
            "items": [
              "Vous voulez un tarif par appareil publié (tarifs prévus à l'ouverture de l'offre hébergée) ; modalités de souscription indiquées dans l'offre PALMI.",
              "Vous voulez **lire le code** et auto-héberger dès maintenant, sans frais de licence (AGPL-3.0).",
              "Vous voulez **un éditeur français et une offre hébergée en France** (offre hébergée prévue, hébergeur annoncé avant l'ouverture ; liste d'attente SaaS).",
              "Votre besoin porte sur la prise en main, les scripts, le déploiement et les correctifs Windows, et vous avez déjà un outil de supervision."
            ]
          }
        ]
      },
      {
        "title": "Comment passer de NinjaOne à PALMI ?",
        "blocks": [
          {
            "t": "ol",
            "items": [
              "Faites l'inventaire de ce que vous utilisez dans NinjaOne : ce qui relève de la supervision, de la sauvegarde ou du ticketing devra rester dans un autre outil.",
              "Installez le serveur auto-hébergé, disponible dès maintenant sans frais de licence (AGPL-3.0), ou inscrivez-vous sur la liste d'attente de l'offre hébergée en France.",
              "Créez une organisation par client et invitez vos techniciens.",
              "Recréez vos scripts, tâches planifiées et fenêtres de maintenance.",
              "Installez la dernière version publiée de l'agent PALMI (Windows, Linux, macOS ou Android, voir « Télécharger les agents PALMI »), de la même version que votre serveur, sur les appareils de chaque organisation, faites tourner les deux outils en parallèle et ne retirez l'ancien agent qu'après avoir vérifié que PALMI couvre les besoins de chaque appareil."
            ]
          }
        ]
      }
    ],
    "faqTitle": "Questions fréquentes",
    "faq": [
      {
        "q": "PALMI remplace-t-il entièrement NinjaOne ?",
        "a": [
          "Non. PALMI ne propose pas de supervision ni d'alertes dans la version examinée, ni de sauvegarde managée des appareils, ni de ticketing, ni MDM iOS. PALMI couvre certaines fonctions de prise en main, scripts, déploiement et correctifs Windows ; vérifiez leur adéquation à vos usages avant migration."
        ]
      },
      {
        "q": "Combien coûte PALMI pour 100 appareils ?",
        "a": [
          "Aux tarifs prévus à l'ouverture de l'offre hébergée (pas encore ouvert, liste d'attente SaaS), à titre d'exemple, 100 appareils à {{P:mensuel}} HT par appareil et par mois représentent {{P:cent}} HT par mois ; à {{P:annuel}} HT par appareil et par mois en paiement annuel, {{P:centParAn}} HT par an, hors éventuels frais explicités dans l'offre. Au-delà, de 101 à 500 appareils, chaque appareil au-delà du 100e est facturé {{P:palier}} HT par mois, ou {{P:palierAnnuel}} HT en paiement annuel : 250 appareils représentent ainsi {{P:exemple}} HT par mois en mensuel, ou {{P:exempleAnnuel}} HT par mois en annuel. L'auto-hébergement est disponible dès maintenant, sans frais de licence (AGPL-3.0). Pour 100 appareils, demandez un devis NinjaOne correspondant au pays et aux modules souhaités."
        ]
      },
      {
        "q": "Où sont hébergées les données PALMI ?",
        "a": [
          "En auto-hébergement, disponible dès maintenant, sur le serveur de votre choix. L'offre hébergée par Pulse myIT, pas encore ouverte (liste d'attente SaaS), est prévue en France."
        ]
      }
    ],
    "note": "Comparaison réalisée par Pulse myIT. Versions, offres, périmètres et sources indiqués ci-dessus ; dernière vérification d’ensemble des sources : 19/12/2026 ; seules les lignes datées du 24/12/2026 ont été relues à cette date. Les caractéristiques et tarifs peuvent évoluer. Les noms de produits cités servent à les identifier ; Pulse myIT n'est affilié à aucun des éditeurs cités. Signaler une erreur : hello@pulsemyit.fr."
  },
  {
    "key": "palmi-vs-atera",
    "nom": "Atera",
    "slug": "palmi-vs-atera",
    "title": "PALMI vs Atera : prix par appareil ou par technicien ?",
    "description": "Atera facture par technicien ; une tarification PALMI Cloud par appareil est prévue à l'ouverture. Licence, hébergement, ticketing, supervision, IA : le comparatif sourcé et daté, limites incluses.",
    "h1": "PALMI ou Atera : lequel choisir pour votre activité de MSP ?",
    "enBref": "Atera est une plateforme commerciale RMM et ticketing en SaaS, facturée par technicien avec appareils illimités (offre MSP Pro à 129 € par technicien et par mois en facturation annuelle ; la page ne précise pas le traitement de la TVA). PALMI est un RMM libre (AGPL-3.0), auto-hébergeable dès maintenant sans frais de licence, avec une offre hébergée en France prévue (liste d'attente SaaS), facturé par appareil. Selon l'offre MSP retenue, Atera propose notamment du ticketing et des fonctions de gestion, ainsi que la supervision et des alertes ; PALMI ne propose pas de supervision ni d'alertes dans la version examinée, et un MSP qui a besoin d'un PSA intégré garde un outil séparé avec PALMI.",
    "statut": "PALMI est en accès anticipé (version {{VERSION}}).",
    "sections": [
      {
        "title": "En quoi PALMI et Atera diffèrent-ils ?",
        "blocks": [
          {
            "t": "table",
            "head": [
              "Critère",
              "PALMI",
              "Atera",
              "Source Atera (vérifiée le 19/12/2026)"
            ],
            "rows": [
              [
                "Prix",
                "Offre hébergée PALMI (SaaS), pas encore ouverte ; tarifs prévus à l'ouverture : {{P:mensuel}} HT par appareil et par mois dès un appareil, sans minimum ; ou {{P:annuel}} HT par appareil et par mois avec paiement annuel. De 101 à 500 appareils, chaque appareil au-delà du 100e est facturé {{P:palier}} HT par mois, ou {{P:palierAnnuel}} HT par mois avec paiement annuel ; les 100 premiers restent à {{P:mensuel}} HT (ou {{P:annuel}} HT en annuel). Exemple pour 250 appareils : {{P:exemple}} HT par mois en mensuel, {{P:exempleAnnuel}} HT par mois en annuel. Au-delà de 500 : sur devis. Liste d'attente SaaS. Auto-hébergé : disponible dès maintenant, sans frais de licence (AGPL-3.0). Serveur MCP et agents IA inclus, sans supplément par utilisateur ni par connexion d'agent IA. L'abonnement au fournisseur d'IA reste à la charge du client.",
                "Par technicien, appareils illimités (« Pay-per-technician for unlimited endpoints »). MSP : Pro 129 €/mois en annuel (139 € en mensuel), Growth 159 € (189 €), Power 209 € (249 €), Superpower : contact commercial. TVA non précisée sur la page. Essai gratuit de 30 jours sans carte bancaire",
                "https://www.atera.com/msp-pricing/"
              ],
              [
                "Multi-clients",
                "Organisation cloisonnée par client, 4 rôles, audit par organisation",
                "Offre MSP ; journal d'audit conservé 1 mois (Pro), 6 mois (Growth), 12 mois (Power), 7 ans (Superpower)",
                "https://www.atera.com/msp-pricing/"
              ],
              [
                "Bureau à distance",
                "Dans le navigateur, depuis la console PALMI",
                "Par outils de tiers intégrés : Splashtop (2 sessions simultanées en Pro, illimitées à partir de Growth), AnyDesk (à partir de Growth) ; ScreenConnect ou TeamViewer avec votre propre licence",
                "https://www.atera.com/msp-pricing/"
              ],
              [
                "Scripts",
                "Bibliothèque, tâches planifiées",
                "Automatisations IT, générateur de scripts par IA",
                "https://www.atera.com/msp-pricing/"
              ],
              [
                "Déploiement de logiciels",
                "MSI, EXE, winget, .deb, .rpm",
                "Gestion des logiciels (Homebrew, Chocolatey, WinGet) ; dépôt privé de logiciels dans Superpower",
                "https://www.atera.com/msp-pricing/"
              ],
              [
                "Correctifs Windows",
                "Oui, avec fenêtres de maintenance",
                "Oui (« Patch management »)",
                "https://www.atera.com/msp-pricing/"
              ],
              [
                "Supervision et alertes",
                "\u2014",
                "Oui : surveillance en temps réel, profils d'alertes personnalisés ; module Network Discovery (supervision SNMP) à 29 € par technicien et par mois",
                "https://www.atera.com/msp-pricing/"
              ],
              [
                "IA / MCP",
                "Via le serveur MCP, un agent IA peut lire le parc et proposer des scripts, dont l'exécution nécessite une validation humaine dans la console. Il peut aussi demander une session de dépannage visuel de 5 à 30 minutes, suivie en direct, qu'une personne doit accepter dans la console avant qu'elle démarre. Serveur MCP et agents IA inclus, sans supplément par utilisateur ni par connexion d'agent IA. L'abonnement au fournisseur d'IA reste à la charge du client.",
                "AI Copilot inclus dans toutes les offres ; « AI MCP integration » listée dans la grille ; l'aide d'Atera indique que les intégrations MCP fonctionnent pour l'instant avec Robin, son agent IA.",
                "https://www.atera.com/msp-pricing/ et https://support.atera.com/hc/en-us/articles/24164010860700-AI-Center-Model-Context-Protocol-MCP-integrations (consultées le 18/12/2026)"
              ],
              [
                "Systèmes",
                "Windows, Linux, macOS, Android ; pas d'iOS",
                "Pro : Windows ; Growth et au-delà : Windows, Mac et Linux. Application mobile de technicien iOS et Android",
                "https://www.atera.com/msp-pricing/"
              ]
            ]
          },
          {
            "t": "p",
            "text": "Hors tableau : Selon l'offre MSP retenue, Atera propose notamment du ticketing et des fonctions de gestion ; vérifier les fonctions incluses et les options dans l'offre comparée. Au 18/12/2026, la page tarifs MSP coche « Ticketing & helpdesk », portail client, suivi du temps et facturation dans les quatre offres (https://www.atera.com/msp-pricing/). PALMI n'en propose pas."
          }
        ]
      },
      {
        "title": "Quand choisir Atera plutôt que PALMI ?",
        "blocks": [
          {
            "t": "ul",
            "items": [
              "Vous voulez **RMM et ticketing dans le même outil**, avec portail client, suivi du temps et facturation.",
              "Vous avez besoin de **supervision et d'alertes**, y compris la supervision réseau SNMP en module complémentaire.",
              "Vous êtes **un ou deux techniciens avec un très grand parc** : le prix par technicien, indépendant du nombre d'appareils, peut alors être plus bas.",
              "Vous voulez une **application mobile de technicien** (iOS et Android)."
            ]
          }
        ]
      },
      {
        "title": "Quand choisir PALMI ?",
        "blocks": [
          {
            "t": "ul",
            "items": [
              "Votre équipe compte **plusieurs techniciens** : les tarifs prévus à l'ouverture de l'offre hébergée sont indiqués par appareil.",
              "Vous voulez **lire le code** et auto-héberger dès maintenant, sans frais de licence (AGPL-3.0), ou attendre l'offre hébergée en France (liste d'attente SaaS).",
              "Vous souhaitez une prise en main depuis la console PALMI."
            ]
          }
        ]
      },
      {
        "title": "Comment passer d'Atera à PALMI ?",
        "blocks": [
          {
            "t": "ol",
            "items": [
              "Gardez ou choisissez un outil de ticketing (par exemple GLPI) : PALMI n'en a pas.",
              "Installez le serveur auto-hébergé, disponible dès maintenant sans frais de licence (AGPL-3.0), ou inscrivez-vous sur la liste d'attente de l'offre hébergée en France.",
              "Créez une organisation par client Atera et invitez vos techniciens.",
              "Recréez vos scripts, déploiements et fenêtres de maintenance.",
              "Installez la dernière version publiée de l'agent PALMI (Windows, Linux, macOS ou Android, voir « Télécharger les agents PALMI »), de la même version que votre serveur, sur les appareils de chaque organisation, faites tourner les deux outils en parallèle et ne retirez l'ancien agent qu'après avoir vérifié que PALMI couvre les besoins de chaque appareil."
            ]
          }
        ]
      }
    ],
    "faqTitle": "Questions fréquentes",
    "faq": [
      {
        "q": "PALMI a-t-il un ticketing comme Atera ?",
        "a": [
          "Non. PALMI ne fait ni ticketing, ni PSA, et ne propose pas de supervision ni d'alertes dans la version examinée. Il s'utilise à côté de votre outil de ticketing."
        ]
      },
      {
        "q": "PALMI facture-t-il les techniciens ou les agents IA ?",
        "a": [
          "Non. Les tarifs prévus à l'ouverture de l'offre hébergée sont indiqués par appareil et par mois. Serveur MCP et agents IA inclus, sans supplément par utilisateur ni par connexion d'agent IA. L'abonnement au fournisseur d'IA reste à la charge du client."
        ]
      }
    ],
    "note": "Comparaison réalisée par Pulse myIT. Versions, offres, périmètres et sources indiqués ci-dessus ; dernière vérification des sources : 19/12/2026. Les caractéristiques et tarifs peuvent évoluer. Les noms de produits cités servent à les identifier ; Pulse myIT n'est affilié à aucun des éditeurs cités. Signaler une erreur : hello@pulsemyit.fr."
  }
]

const TOUS_FR = prixDans(mentionMcp(BRUT_FR, 'fr'), 'fr')

// Aucun comparatif reporté (Atera remis le 18/12/2026 : relevé manuel de ses sources). Liste prévue pour un report futur.
// Atera reporté (décision de Killian, 18/12/2026) : texte conservé, non publié.
export const VS_REPORTES = ['palmi-vs-atera']
export const VS_FR_REPORTES = TOUS_FR.filter((d) => VS_REPORTES.includes(d.key))
// Ouverture GEO et titre de page par besoin (#267), voir vs-geo.mjs.
export const VS_FR = TOUS_FR.filter((d) => !VS_REPORTES.includes(d.key)).map((d) => ({ ...d, title: GEO[d.key].fr.title, geo: GEO[d.key].fr }))
