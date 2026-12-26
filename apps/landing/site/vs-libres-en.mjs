// Comparatifs « PALMI et X » avec Medulla, NetLock RMM et Breeze (#387), anglais : traduction du français
// (vs-libres-fr.mjs, qui fait foi), textes du 24/12/2026. Les liens et les passages sont ceux de la grille
// française ; une citation en français est marquée `{fr}…{/fr}` (rendue avec son attribut de langue).

const M = 'https://medulla-tech.io'
const D = 'https://docs.medulla-tech.io/books/medulla-guide-dutilisation-pas-a-pas/page'
const N = 'https://netlockrmm.com'
const NG = 'https://github.com/0x101-Cyber-Security/NetLock-RMM'
const B = 'https://docs.breezermm.com'
const BG = 'https://github.com/LanternOps/breeze'

const mention = (name) => `Comparison written by Pulse myIT, the publisher of PALMI, which is in beta. Sources checked on 24 December 2026. We have not tested ${name}. Mentioning it does not imply any partnership.`
const COST = { q: 'How much does the hosted offer cost?', a: 'PALMI Cloud is not on sale yet, so we do not compare hosted costs.' }

export const LIBRES_EN = [
  {
    key: 'palmi-vs-medulla',
    nom: 'Medulla',
    title: 'PALMI and Medulla: features, licenses and hosting',
    description: 'Monitoring, backup, multi-tenancy, AGPL-3.0 and GPLv3 licenses: what PALMI and Medulla document, with dated sources and the limits of both.',
    mention: mention('Medulla'),
    enBref: 'PALMI and Medulla are two open-source fleet management tools, published in France and installable on your own server. **Medulla offers monitoring and alerts**, as well as vulnerability tracking. In its shared hosted plan, backup is not included and system images are announced as coming. Its hosted offer in France is already open. PALMI is in beta and offers no monitoring, alerts or backup. It suits people who want an interactive terminal and a remote desktop in the browser, Windows event logs read from the console, and an AI assistant whose every script is approved by a person.',
    grille: [
      ['Fleet inventory', 'Yes', 'Yes', `[Inventory](${M}/solution-rmm/inventaire/): {fr}recense automatiquement le matériel, les logiciels installés avec leur version et la configuration réseau{/fr}`],
      ['Monitoring and alerts', '**No**', 'Yes', `[Monitoring](${M}/solution-rmm/supervision-informatique/): {fr}24 sondes prêtes à l'emploi{/fr}; {fr}Les alertes partent par courriel{/fr}`],
      ['Remote desktop', 'Yes', 'Yes (VNC, RDP)', `[Documentation](${D}/prise-en-main-a-distance): “CMD VNC RDP”`],
      ['User consent', 'Yes, set per group', 'Yes with VNC, by default', 'Same page: {fr}par défaut une demande d\'autorisation est envoyé a l\'utilisateur{/fr}'],
      ['Remote terminal', 'Yes (PowerShell, cmd, sh, Bash)', 'Yes (CMD on Windows)', `Same page. The [XMPP console](${D}/console-xmpp) is used for {fr}commandes non interactives{/fr}`],
      ['Scripts', 'Yes', 'Yes', `[Quick actions](${D}/action-rapide-personnalisee): {fr}des scripts ou des commandes spécifiques{/fr}`],
      ['Software deployment', 'Yes', 'Yes', `[Deployment](${M}/solution-rmm/deploiement-logiciel/): {fr}distribuer, installer ou désinstaller des applications{/fr}`],
      ['Maintenance windows', 'Yes', 'Yes', 'Same page: {fr}des fenêtres de maintenance ou des déclencheurs d\'événement{/fr}'],
      ['Windows updates', 'Yes', 'Yes', `[Updates](${M}/solution-rmm/gestion-mises-a-jour/): {fr}détecte les KB applicables par poste{/fr}`],
      ['Linux updates', 'Partial (through packages or scripts, [updates page](@correctifs-windows))', 'Mentioned, scope not specified', '[Release notes 5.6.6](https://github.com/medulla-tech/medulla/releases/tag/5.6.6): “Review updates module for Linux updates”'],
      ['Vulnerabilities (CVE)', 'No', 'Yes', `[SaaS offer](${M}/saas/): {fr}scoring CVSS, priorisation{/fr}`],
      ['Device backup', '**No**', 'Yes, except in the shared hosted plan', `[SaaS offer](${M}/saas/): shared {fr}Non disponible{/fr}, dedicated {fr}Inclus (limite de 100 Go){/fr}`],
      ['System images', 'No', 'Yes, announced as coming in the shared hosted plan', `[SaaS offer](${M}/saas/)`],
      ['Android', 'Yes (agent)', 'Yes (MDM)', `[MDM](${M}/solution-rmm/module-mdm/): enrollment, kiosk mode, screen control`],
      ['Separation per customer', 'Yes (organizations)', 'Yes (entities)', `[MSP page](${M}/industrie/services-it-esn-msp/): {fr}multi-entités avec cloisonnement logique{/fr}`],
      ['Audit log', 'Yes', 'Yes; global history announced as coming in the shared hosted plan', `[Audits](${M}/solution-rmm/audits-et-reporting/): {fr}Chaque opération réalisée sur une machine est journalisée{/fr}`],
      ['Windows event logs in the console', 'Yes', 'Not verified', 'Nothing found'],
      ['AI assistant (MCP)', 'Yes, approved by a person', 'Not verified', 'Nothing found on the pages read']
    ],
    conditions: [
      ['License', 'AGPL-3.0, agent included', 'Natsu states in its terms of sale (22 September 2026) that Medulla is distributed under GPLv3'],
      ['On your server', 'Free, no device limit, Docker Compose', `Usable without a subscription ([install script](${M}/script-medulla/)), script for Debian 12; installation and support as extras`],
      ['Hosted in France', 'Planned, not open yet', '**Open**, 30-day free trial'],
      ['Hosted prices', 'PALMI Cloud is not on sale yet', 'Per month excl. VAT: €29 for 10 nodes (shared) or €169 for 100 (dedicated), then €1 per extra node. Whether a node equals a device is not established'],
      ['Maturity', 'Beta, v1.0 planned', 'Version 5.6.6; more than 100,000 workstations according to the publisher']
    ],
    sourcesConditions: [
      ['terms of sale (PDF)', `${M}/CGV.pdf`], ['SaaS offer', `${M}/saas/`], ['install script', `${M}/script-medulla/`], ['release notes 5.6.6', 'https://github.com/medulla-tech/medulla/releases/tag/5.6.6'], ['audits and reporting', `${M}/solution-rmm/audits-et-reporting/`]
    ],
    choix: [
      { titre: 'Documented Medulla features, by need', items: ['You want monitoring and alerts in the same tool, or backup with the dedicated plan.', 'You prepare workstations from system images.', 'You want a service hosted in France now.', 'You already use GLPI: Medulla stores its inventory there.'] },
      { titre: 'Documented PALMI features, by need', items: ['You want an interactive terminal on Windows, Linux and macOS from the browser.', 'You want to connect your own AI assistant, with a person approving each script.', 'You often read Windows event logs remotely.', 'You prefer the AGPL-3.0 license.'] }
    ],
    faq: [
      { q: 'Does PALMI replace Medulla?', a: 'Not if you use monitoring, backup or system images: PALMI offers none of them.' },
      COST,
      { q: 'Can I try both?', a: 'Yes, on a test machine. Do not install both agents on a production fleet without testing first.' }
    ]
  },
  {
    key: 'palmi-vs-netlock-rmm',
    nom: 'NetLock RMM',
    title: 'PALMI and NetLock RMM: features, licenses and hosting',
    description: 'Monitoring, patching, remote control, published code, hosting: what PALMI and NetLock RMM document, with dated sources and the limits of both.',
    mention: mention('NetLock RMM'),
    enBref: 'NetLock RMM is published in Germany, PALMI in France. Both install on your own server. **NetLock offers monitoring with alerts, Linux and macOS patching, and tickets.** Its hosted service is open. PALMI is in beta, with no monitoring, alerts or tickets. Its server, console and agent are published under AGPL-3.0. NetLock states that its core stays under the AGPL and that the source of some features is not published. On your own server, PALMI is free with no device limit.',
    grille: [
      ['Fleet inventory', 'Yes', 'Yes', `[Repository](${NG}): “Software & hardware inventory”`],
      ['Monitoring and alerts', '**No**', 'Yes', `[Monitoring](${N}/features/monitoring): “350+ Sensors”`],
      ['Remote desktop', 'Yes (Windows, Linux, macOS; attended on Android)', 'Yes (Windows, Linux, macOS, Android)', `[Repository](${NG}): “remote control for Windows & Linux”; [release notes](${N}/changelog) 3.3.0.11 (9 November 2026): “Remote Screen Control for macOS and Android is now officially released”; the [mobile devices page](${N}/features/mdm) still states for Android: “Viewing only, with no remote control of the device”`],
      ['User consent', 'Yes, set per group', 'Yes, in attended mode', `[Remote access](${N}/features/remote-access): “either deny or allow”`],
      ['Remote terminal', 'Yes (PowerShell, cmd, sh, Bash)', 'Yes', `[Release notes](${N}/changelog), 3.0.0.0: “Real-Time Remote Shell”`],
      ['File transfer', 'Yes (Windows, Linux, macOS)', 'Yes', 'Remote access: “Download files Upload files”'],
      ['Scripts and scheduled tasks', 'Yes', 'Yes', `[Automation](${N}/features/automation): “Schedule and run scripts with PowerShell, Bash, Zsh, and Python”`],
      ['Software deployment', 'Yes', 'Yes', `[Deployment](${N}/features/software-deployment): “install, uninstall, or update”`],
      ['Maintenance windows', 'Yes', 'Yes', 'Repository: “smart maintenance windows”'],
      ['Windows updates', 'Yes', 'Yes', `[Patching](${N}/features/patch-management): “managed in the same approval queue”`],
      ['Linux updates', 'Partial (through packages or scripts)', 'Yes', 'Repository: “Patch Windows, Linux, macOS & Docker”'],
      ['Vulnerabilities (CVE)', 'No', 'No, announced', 'Patching: “Coming soon CVE cross-reference, on the roadmap”'],
      ['Device backup', '**No**', 'Not verified', 'Nothing found'],
      ['System images', 'No', 'Not verified', 'Nothing found'],
      ['Tickets', 'No', 'Yes', `[Tickets](${N}/features/ticketing): “A ticket moves through five statuses”`],
      ['Android', 'Yes (agent, attended remote control)', 'Yes (management and remote control)', `[Mobile devices](${N}/features/mdm): QR code enrollment; for remote control, see the “Remote desktop” line`],
      ['Separation per customer', 'Yes (organizations)', 'Yes', `[Multi-tenancy](${N}/features/multi-tenancy): “Keep client systems separate and secure”`],
      ['Audit log', 'Yes', 'Yes', `[Auditing](${N}/features/auditing): “append-only record of everything operators do in the console”`],
      ['Windows event logs in the console', 'Yes', 'Yes', 'Repository: “Windows Event Log viewer”'],
      ['AI assistant in the console', 'No', 'Yes', 'Release notes 3.0.0.0: “A pluggable LLM connector now sits inside the web console”'],
      ['Connect your own assistant (MCP)', 'Yes, approved by a person', 'Not verified. Version 3.0.0.0 (5 May 2026) describes a built-in assistant without support for the MCP protocol; current status not verified', 'Same note: “There is no separate Model Context Protocol server process”']
    ],
    conditions: [
      ['License', 'AGPL-3.0, agent included', 'NetLock states that the core stays under the AGPL, that the source of some features is not published and that other parts are available on request'],
      ['On your server', 'Free, no device limit', 'Free up to 25 devices; then €55 per month, unlimited devices'],
      ['Hosted by the publisher', 'Planned in France, not open yet', '**Open**: Germany, North America, Australia; 14-day trial'],
      ['Hosted prices', 'PALMI Cloud is not on sale yet', 'Cloud from €55 per month; Professional plan for 1,000 devices; Enterprise plan from 1,001 to 25,000 devices, €55 plus €0.06 per device above 1,000 per month'],
      ['Taxes', 'Not applicable before launch', 'Prices shown include VAT; businesses in other EU countries with a valid VAT number pay the same amount without VAT'],
      ['Maturity', 'Beta, v1.0 planned', 'Version 3.3.0.12 (November 2026)']
    ],
    sourcesConditions: [
      ['pricing', `${N}/pricing/`], ['repository (license)', NG], ['release notes', `${N}/changelog`]
    ],
    choix: [
      { titre: 'Documented NetLock RMM features, by need', items: ['You want monitoring, alerts or tickets in the same tool.', 'You also manage updates on Linux and macOS computers.', 'You want a console available in nine languages.', 'You want a hosted service now.'] },
      { titre: 'Documented PALMI features, by need', items: ['You want to read, check and modify the code of the server, console and agent you use.', 'You install it on your own server for more than 25 devices without paying a subscription.', 'You want to connect your own AI assistant, with a person approving each script.'] }
    ],
    faq: [
      { q: 'Is NetLock RMM open source?', a: 'NetLock states that the core stays under the AGPL, that the source of some features is not published and that other parts are available on request.' },
      COST,
      { q: 'Does PALMI replace NetLock RMM?', a: 'Not if you use monitoring or tickets: PALMI offers neither.' }
    ]
  },
  {
    key: 'palmi-vs-breeze',
    nom: 'Breeze',
    title: 'PALMI and Breeze RMM: features, licenses and hosting',
    description: 'Monitoring, backup, tickets, AI assistant, hosting: what PALMI and Breeze document, with dated sources and the limits of both.',
    mention: mention('Breeze'),
    enBref: 'PALMI and the community core of Breeze are both under AGPL-3.0 and free to self-host; both accept an external AI assistant through MCP. **Breeze offers monitoring and alerts, backup, vulnerability tracking, Linux patching, tickets and billing.** PALMI offers no monitoring, backup or tickets. It is published in France, plans hosting in France and offers an Android agent. The Breeze console also exists in French, in a machine translation awaiting review according to its documentation. The hosted service of Breeze, published in the United States, is open in public beta, with a region in the EU.',
    grille: [
      ['Fleet inventory', 'Yes', 'Yes', `[Software](${B}/features/software-inventory/)`],
      ['Monitoring and alerts', '**No**', 'Yes', `[Monitors](${B}/features/monitors/): “CPU above 90% for 15 minutes”`],
      ['Remote desktop', 'Yes, in the browser', 'Yes, with the Breeze Viewer application', `[Remote access](${B}/features/remote-access/): “Remote desktop sessions use WebRTC”`],
      ['User consent', 'Yes, set per group', 'Yes, configurable', 'Same page: “Off / Notify / Consent”'],
      ['Remote terminal', 'Yes (PowerShell, cmd, sh, Bash)', 'Yes', 'Same page: “It is a PTY session on the device”'],
      ['File transfer', 'Yes (Windows, Linux, macOS)', 'Yes', 'Same page: “handled by the device Files tab”'],
      ['Scripts and scheduled tasks', 'Yes', 'Yes', `[Scripts](${B}/features/scripts/): “on a schedule via Automations”`],
      ['Software deployment', 'Yes', 'Yes', 'Software: “MSI, EXE, DMG, DEB, PKG”'],
      ['Maintenance windows', 'Yes', 'Yes, different logic: alerts, patching and scripts are suppressed during the window', `[Maintenance](${B}/features/maintenance-windows/): “selectively suppressed”`],
      ['Windows updates', 'Yes', 'Yes', `[Patching](${B}/features/patch-management/)`],
      ['Linux updates', 'Partial (through packages or scripts)', 'Yes', 'Same page: “apt (Debian, Ubuntu) or dnf/yum”'],
      ['Vulnerabilities (CVE)', 'No', 'Yes', `[Vulnerabilities](${B}/features/vulnerability-management/): “finds the known security flaws (CVEs)”`],
      ['Device backup', '**No**', 'Yes', `[Backup](${B}/backup/overview/): “Back up selected directories”`],
      ['System images', 'No', 'Yes; bare metal recovery in beta', 'Same page: “Full system state capture”; “Bare Metal Recovery Beta”'],
      ['Tickets', 'No', 'Yes', `[Repository](${BG}): “one ticket queue”`],
      ['Android', 'Yes (agent)', 'Not verified (the mobile app is for technicians)', `Nothing found about an agent for Android devices; the [mobile app](${B}/features/mobile/) is for technicians`],
      ['Separation per customer', 'Yes (organizations)', 'Yes', `[Partners](${B}/reference/partner-management/): partner, organization, site`],
      ['Audit log', 'Yes', 'Yes', `[Audit logs](${B}/reference/audit-logs/): “record every significant action”`],
      ['Windows event logs in the console', 'Yes', 'Yes', 'Same page: “Collect OS-level event logs from managed devices”'],
      ['AI assistant in the console', 'No', 'Yes', `[AI](${B}/features/ai/)`],
      ['Connect your own assistant (MCP)', 'Yes, approved by a person', 'Yes. Tier 3 actions are blocked by default. An option lets a person approve them, with configurable exceptions for some accounts', `[MCP](${B}/features/mcp-server/): “100+ callable operations”; “By default a Tier 3 tools/call is refused”`]
    ],
    conditions: [
      ['License', 'AGPL-3.0, agent included', `Code outside the \`ee/\` folder is under AGPL-3.0. The \`ee/\` folder is under the [Breeze Commercial License](${BG}/blob/main/ee/LICENSE)`],
      ['On your server', 'Free, no device limit', '“$0 forever”, unlimited devices and technicians; optional support. Only the community core is described here as free to self-host'],
      ['Hosted by the publisher', 'Planned in France, not open yet', '**Open in public beta**, US and EU regions'],
      ['Hosted prices', 'PALMI Cloud is not on sale yet', 'Breeze Cloud, in public beta, bills in USD excl. tax per month: $199 under 50 devices, then $4 per device, $3 from 1,000 and $2.50 from 2,500 for the whole fleet'],
      ['Included in the hosted offer', 'To be specified at launch', 'Tickets, billing and support; backup storage and AI usage are extra'],
      ['Maturity', 'Beta, v1.0 planned', 'Version 0.133.0 (December 2026)']
    ],
    sourcesConditions: [
      ['pricing', 'https://breezermm.com/pricing/'], ['repository', BG], ['published releases', `${BG}/releases`], ['regional settings', `${B}/reference/regional-settings/`]
    ],
    choix: [
      { titre: 'Documented Breeze features, by need', items: ['You want monitoring, backup, tickets and billing in a single tool.', 'You track vulnerabilities on your computers.', 'You want an AI assistant already built into the console.'] },
      { titre: 'Documented PALMI features, by need', items: ['You want a French publisher and, in time, hosting in France.', 'You also manage Android devices.', 'You want to take control from the browser, with no application to install on the technician’s side.', 'You need inventory, remote control, scripts and Windows updates.'] }
    ],
    faq: [
      { q: 'Are both open source?', a: 'PALMI is under AGPL-3.0. In Breeze, code outside the `ee/` folder is under AGPL-3.0 and the `ee/` folder is under a commercial license.' },
      COST,
      { q: 'Does PALMI replace Breeze?', a: 'Not if you use monitoring, backup or tickets: PALMI offers none of them.' }
    ]
  }
]

export const COMMUN_EN = {
  nonVerifie: '"Not verified" means that the sources we checked do not allow us to conclude whether the feature exists or not.',
  critere: 'Item',
  fonction: 'Feature',
  conditions: 'Terms',
  sourceDe: (name) => `${name} source (passage)`,
  sourcesConditions: 'Sources for the terms, checked on 24 December 2026:',
  faqTitre: 'FAQ',
  sourcesPalmi: {
    titre: 'Sources for the PALMI column',
    intro: 'Pages of the PALMI site copied on 24 December 2026. They state what PALMI documents; they are not tests.',
    head: ['Feature', 'PALMI page', 'Note'],
    rows: [
      ['Fleet inventory', '[inventory](@inventaire)', 'See the page'],
      ['Monitoring and alerts', '[open source](@open-source)', 'Not provided'],
      ['Remote desktop and user consent', '[remote desktop](@bureau-a-distance)', 'See the page'],
      ['Remote terminal', '[remote terminal](@terminal-a-distance)', 'See the page'],
      ['File transfer', '[file transfer](@transfert-de-fichiers)', 'See the page'],
      ['Scripts', '[scripts](@scripts)', 'See the page'],
      ['Scheduled tasks', '[scheduled tasks](@taches-planifiees)', 'See the page'],
      ['Software deployment', '[software deployment](@deploiement-logiciels)', 'Windows and Linux'],
      ['Maintenance windows', '[maintenance windows](@fenetres-de-maintenance)', 'See the page'],
      ['Windows updates', '[Windows updates](@correctifs-windows)', 'See the page'],
      ['Linux updates', '[software deployment](@deploiement-logiciels) and [scripts](@scripts)', 'No list of pending Linux updates; .deb and .rpm packages, or scripts'],
      ['Vulnerabilities (CVE), system images', 'no page', 'Search of the repository code on 24 December, nothing found'],
      ['Device backup, tickets', '[open source](@open-source)', 'Not provided'],
      ['Separation per customer', '[MSP](@msp)', 'See the page'],
      ['Audit log', '[audit log](@journal-d-audit)', 'See the page'],
      ['Windows event logs', '[event logs](@journaux-windows)', 'See the page'],
      ['AI assistant', '[AI agents](@agents-ia)', 'PALMI exposes an MCP server; the assistant is the customer’s'],
      ['Free on your server, hosted offer', '[pricing](@tarifs)', 'See the page'],
      ['License', '[repository](https://github.com/pulsemyit/Palmi)', 'AGPL-3.0']
    ]
  }
}
