// Contenu des comparatifs « PALMI vs X » (issue #212), anglais. Texte validé après relecture juridique,
// repris mot pour mot de pages-vs-v2.md : ne pas reformuler ici. Le balisage est du Markdown léger (**gras**,
// adresses nues), rendu par vs.mjs. Source : issue #212 (commentaires).
import { mentionMcp } from './agents.mjs'
import { GEO } from './vs-geo.mjs'
import { prixDans } from './tarifs.mjs'

const BRUT_EN = [
  {
    "key": "palmi-vs-tactical-rmm",
    "nom": "Tactical RMM",
    "slug": "palmi-vs-tactical-rmm",
    "title": "PALMI vs Tactical RMM: two self-hosted RMMs compared",
    "description": "License, pricing, monitoring, multi-tenancy: how PALMI (AGPL-3.0) and Tactical RMM differ, with dated sources and the limits of both.",
    "h1": "PALMI or Tactical RMM: which one should manage your fleet?",
    "enBref": "PALMI and Tactical RMM are both RMM tools whose server you can install on your own infrastructure; Tactical RMM's publisher also sells hosted instances (\"Hosted\" plans). PALMI is released under AGPL-3.0, an open-source license, and a service hosted in France is planned (SaaS waiting list); Tactical RMM's license states it \"is not an open-source software license\", and its sponsorship page lists the first tier ($55/month) as the minimum tier required for code-signed Windows agents, Linux and macOS agents and SSO. Tactical RMM includes monitoring with alerts; PALMI does not provide monitoring or alerts in the version reviewed.",
    "statut": "PALMI is in beta (version {{VERSION}}).",
    "sections": [
      {
        "title": "How do PALMI and Tactical RMM differ?",
        "blocks": [
          {
            "t": "table",
            "head": [
              "Criterion",
              "PALMI",
              "Tactical RMM",
              "Tactical RMM source (checked 19/12/2026)"
            ],
            "rows": [
              [
                "Price",
                "PALMI hosted offer (SaaS), not yet open; prices planned at launch: {{P:mensuel}} excl. VAT per device per month from one device, with no minimum; or {{P:annuel}} excl. VAT per device per month when billed annually. From 101 to 500 devices, each device beyond the 100th is billed {{P:palier}} excl. VAT per month, or {{P:palierAnnuel}} excl. VAT per month when billed annually; the first 100 stay at {{P:mensuel}} excl. VAT (or {{P:annuel}} excl. VAT billed annually). Example for 250 devices: {{P:exemple}} excl. VAT per month billed monthly, {{P:exempleAnnuel}} excl. VAT per month billed annually. Above 500: on quote. SaaS waiting list. Self-hosted: available now, with no license fee (AGPL-3.0).",
                "Self-hosted: sponsorship in 7 tiers, from $55/month ($600/year, suggested for fewer than 200 agents) to $850/month; the first tier is the minimum tier required for code-signed Windows agents, Linux and macOS agents and SSO. Hosted (\"Hosted\" plans): Starter $65/month or $715/year (0 to 100 endpoints), Essentials $80/month or $880/year (101 to 250), Professional $150/month or $1650/year (251 to 600), Business $280/month or $3080/year (number of endpoints on request). The pages consulted do not state whether taxes are included",
                "https://docs.tacticalrmm.com/sponsor/ and https://tacticalrmm.com/pricing/ (checked 19/12/2026)"
              ],
              [
                "License",
                "AGPL-3.0 (open source)",
                "Tactical RMM License Version 1.0: \"not an open-source software license\"; the license permits hosting and use to manage in-house or customer networks, but requires AmidaWare's prior written approval for \"all commercial use and/or for-profit service use\" and does not allow its use as part of any other commercial or for-profit service, including SaaS, managed hosting, installation or configuration services and the sale of services or products; check its terms directly with the licensor",
                "https://docs.tacticalrmm.com/license/"
              ],
              [
                "Self-hosting",
                "Available now, with no license fee (AGPL-3.0): PALMI server and agents publicly downloadable (Windows, Linux, macOS, Android; the macOS agent is not notarized by Apple).",
                "Yes; the license permits hosting and use to manage \"in-house networks/systems and/or customer networks/systems\"",
                "https://docs.tacticalrmm.com/license/"
              ],
              [
                "Hosting location stated for the plan reviewed",
                "Your own server (self-hosting available); service hosted by Pulse myIT in France planned, not yet open (SaaS waiting list)",
                "Your own server: the license permits hosting by the user; or an instance hosted by the publisher (\"Hosted\" plans), whose hosting location is not stated in the pages consulted",
                "https://docs.tacticalrmm.com/license/ and https://tacticalrmm.com/pricing/ (checked 19/12/2026)"
              ],
              [
                "Multi-tenant",
                "One isolated organization per customer, 4 roles",
                "Clients and sites; roles can be limited to allowed clients or sites (\"Allowed Clients\", \"Allowed Sites\")",
                "https://docs.tacticalrmm.com/functions/permissions/"
              ],
              [
                "Remote desktop",
                "In the browser, consent set per group",
                "\"TeamViewer-like remote desktop control\", integrates with MeshCentral",
                "https://docs.tacticalrmm.com/"
              ],
              [
                "Scripts",
                "Per-organization library, scheduled tasks with catch-up",
                "bash, batch, PowerShell, Python, Nushell, Deno scripts; automated task runner",
                "https://docs.tacticalrmm.com/"
              ],
              [
                "Software deployment",
                "MSI, EXE, winget, .deb, .rpm",
                "Remote install via Chocolatey",
                "https://docs.tacticalrmm.com/"
              ],
              [
                "Windows patches",
                "Yes, with maintenance windows",
                "Yes (\"Windows patch management\")",
                "https://docs.tacticalrmm.com/"
              ],
              [
                "Monitoring and alerts",
                "\u2014",
                "Yes: CPU, disk, memory, services, scripts, event log checks; email, SMS, webhook alerts",
                "https://docs.tacticalrmm.com/"
              ],
              [
                "Operating systems",
                "Windows, Linux, macOS, Android",
                "Windows 7, 8.1, 10 and 11, Server 2008 R2, 2012 R2, 2016, 2019, 2022 and 2025; Linux with systemd; macOS Intel and Apple Silicon (Linux and macOS agents: first sponsorship tier required)",
                "https://docs.tacticalrmm.com/ and https://docs.tacticalrmm.com/sponsor/"
              ]
            ]
          }
        ]
      },
      {
        "title": "When to choose Tactical RMM over PALMI",
        "blocks": [
          {
            "t": "ul",
            "items": [
              "You need **monitoring and alerts** in the same tool (CPU, disk and service checks, email or SMS alerts). PALMI does not provide monitoring or alerts in the version reviewed.",
              "You want to review the Tactical RMM documentation before choosing.",
              "You want Python, Nushell or Deno scripts, or software installs through Chocolatey."
            ]
          }
        ]
      },
      {
        "title": "When to choose PALMI",
        "blocks": [
          {
            "t": "ul",
            "items": [
              "You want an **open-source license** (AGPL-3.0), subject to its terms.",
              "You prefer a **service hosted in France** to running your own server: the offer hosted by Pulse myIT is planned in France (the provider and data scope will be confirmed before launch); join the SaaS waiting list.",
              "You want to plug in **your own AI assistant** through the MCP connector. MCP server and AI agents included, with no additional charge per user or per AI-agent connection. The AI provider subscription remains the customer's responsibility."
            ]
          }
        ]
      },
      {
        "title": "How to move from Tactical RMM to PALMI",
        "blocks": [
          {
            "t": "ol",
            "items": [
              "Install the self-hosted PALMI server (Docker Compose), available now with no license fee (AGPL-3.0); the service hosted by Pulse myIT in France is not open yet (SaaS waiting list).",
              "Create one PALMI organization per customer and invite technicians with the right role.",
              "Recreate your PowerShell and bash scripts in the PALMI library, then your scheduled tasks and maintenance windows.",
              "Keep or add a monitoring tool: PALMI does not replace Tactical RMM's checks and alerts.",
              "Install the latest published PALMI agent (Windows, Linux, macOS or Android, see \"Download the PALMI agents\"), matching your server version, on each organization's devices, run both tools side by side and remove the old agent only after verifying that PALMI meets each device's needs."
            ]
          }
        ]
      }
    ],
    "faqTitle": "FAQ",
    "faq": [
      {
        "q": "Does PALMI send alerts like Tactical RMM?",
        "a": [
          "No. PALMI does not provide monitoring or alerts in the version reviewed. It covers inventory, remote desktop and terminal, scripts, deployment and Windows patches. Keep a dedicated tool for monitoring."
        ]
      },
      {
        "q": "Is PALMI really free?",
        "a": [
          "The software is released under AGPL-3.0 and can be self-hosted now, with no license fee. The hosted offer (hosting in France planned), not yet open, will be paid; prices planned at launch: {{P:mensuel}} excl. VAT per device per month from one device, with no minimum, or {{P:annuel}} excl. VAT when billed annually; from 101 to 500 devices, each device beyond the 100th is billed {{P:palier}} excl. VAT per month, or {{P:palierAnnuel}} excl. VAT when billed annually (example for 250 devices: {{P:exemple}} excl. VAT per month billed monthly, {{P:exempleAnnuel}} excl. VAT per month billed annually). Join the SaaS waiting list to be told when it opens."
        ]
      },
      {
        "q": "Can I offer hosted PALMI to my own customers?",
        "a": [
          "PALMI is published under AGPL-3.0; read the license text for its terms (notably section 13 on remote network interaction). For Tactical RMM (https://docs.tacticalrmm.com/license/, checked 19/12/2026): the license permits hosting and use to manage in-house or customer networks, but requires AmidaWare's prior written approval for \"all commercial use and/or for-profit service use\" and does not allow its use as part of any other commercial or for-profit service, including SaaS, managed hosting, installation or configuration services and the sale of services or products; check its terms directly with the licensor."
        ]
      }
    ],
    "note": "Comparison prepared by Pulse myIT. Versions, plans, scope and sources are identified above; all sources last checked together on 19 December 2026; only the lines dated 24/12/2026 were rechecked on that date. Features and prices may change. Product names are used for identification; Pulse myIT is not affiliated with any of the vendors named. Report an error: hello@pulsemyit.fr."
  },
  {
    "key": "palmi-vs-teamviewer",
    "nom": "TeamViewer",
    "slug": "palmi-vs-teamviewer",
    "title": "PALMI vs TeamViewer: open-source alternative compared",
    "description": "Remote support or fleet management? PALMI (AGPL-3.0, self-hostable) vs TeamViewer: pricing, features, limits, with dated sources.",
    "h1": "PALMI or TeamViewer: which fits your managed fleets?",
    "enBref": "TeamViewer is proprietary remote access software sold as licenses billed annually (for example Premium at €76.90 excl. VAT per month, 300 managed devices), with device monitoring and asset management as add-ons. PALMI is open-source software (AGPL-3.0) that adds scripts, software deployment and Windows patches to browser-based remote desktop, included in the offer. PALMI works with an agent installed on each managed device; no no-install module is described; PALMI does not support iOS and does not provide monitoring or alerts in the version reviewed.",
    "statut": "PALMI is in beta (version {{VERSION}}).",
    "sections": [
      {
        "title": "One-off support or managed fleet: what is the difference?",
        "blocks": [
          {
            "t": "p",
            "text": "TeamViewer offers remote-support solutions; the features available depend on the license and on the operating system of the supported device. Its QuickSupport module, for example, runs without installation or administrative rights on Windows or macOS (https://www.teamviewer.com/en/global/support/knowledge-base/teamviewer-classic/modules/quicksupport/, checked 19/12/2026). PALMI controls devices where its agent is installed; it is built to manage the computers of several customers from one place."
          }
        ]
      },
      {
        "title": "How do PALMI and TeamViewer differ?",
        "blocks": [
          {
            "t": "table",
            "head": [
              "Criterion",
              "PALMI",
              "TeamViewer",
              "TeamViewer source (checked 19/12/2026)"
            ],
            "rows": [
              [
                "Price",
                "PALMI hosted offer (SaaS), not yet open; prices planned at launch: {{P:mensuel}} excl. VAT per device per month from one device, with no minimum; or {{P:annuel}} excl. VAT per device per month when billed annually. From 101 to 500 devices, each device beyond the 100th is billed {{P:palier}} excl. VAT per month, or {{P:palierAnnuel}} excl. VAT per month when billed annually; the first 100 stay at {{P:mensuel}} excl. VAT (or {{P:annuel}} excl. VAT billed annually). Example for 250 devices: {{P:exemple}} excl. VAT per month billed monthly, {{P:exempleAnnuel}} excl. VAT per month billed annually. Above 500: on quote. SaaS waiting list. Self-hosted: available now, with no license fee (AGPL-3.0). MCP server and AI agents included, with no additional charge per user or per AI-agent connection. The AI provider subscription remains the customer's responsibility.",
                "Monthly prices excl. VAT billed annually, auto-renewed every 12 months: Remote Access €15.90 (1 user, 3 managed devices), Business €35.90 (1 user, 200 managed devices), Premium €76.90 (15 users, 1 channel, 300 devices), Corporate €164.90 (30 users, 3 channels, 500 devices); Tensor: custom license, price not shown (contact sales) (French price page)",
                "https://www.teamviewer.com/fr/pricing/overview/"
              ],
              [
                "License",
                "AGPL-3.0 (open source)",
                "Proprietary (EULA)",
                "https://www.teamviewer.com/fr/legal/eula/ (\"CLUF\" link on the price page)"
              ],
              [
                "Remote desktop",
                "In the browser, on devices with an agent, with no port to open at the customer site",
                "Yes; QuickSupport module with no installation; session recording (listed as a feature, in French, on the price page)",
                "https://www.teamviewer.com/fr/pricing/overview/ and https://www.teamviewer.com/en/global/support/knowledge-base/teamviewer-classic/modules/quicksupport/"
              ],
              [
                "Scripts",
                "Included: library, scheduled tasks",
                "\"Remote script execution\" in the Device Monitoring add-on",
                "https://www.teamviewer.com/fr/pricing/overview/"
              ],
              [
                "Software deployment",
                "Included: MSI, EXE, winget, .deb, .rpm",
                "\"Mass deployment\" (installing and configuring TeamViewer on several devices at once), listed for Premium and Corporate; the pricing page does not describe deploying third-party software. The TeamViewer ONE \"Asset and patch management\" page states: \"Deploy software remotely and at scale\"",
                "https://www.teamviewer.com/fr/pricing/overview/ (checked 19/12/2026) and https://www.teamviewer.com/en/platform/one/features/asset-patch-management/ (checked 24/12/2026)"
              ],
              [
                "Monitoring and alerts",
                "\u2014",
                "\"Device Monitoring\" add-on (monitoring policies, instant alerts), 30-day free trial",
                "https://www.teamviewer.com/fr/pricing/overview/"
              ],
              [
                "AI / MCP",
                "Through the MCP server, an AI agent can read fleet information and propose scripts, whose execution requires human approval in the console. It can also request a visual troubleshooting session lasting 5 to 30 minutes, followed live, which a person must accept in the console before it starts. MCP server and AI agents included, with no additional charge per user or per AI-agent connection. The AI provider subscription remains the customer's responsibility.",
                "TeamViewer AI with credits: 25 (Business), 50 (Premium), 100 (Corporate), 150 (Tensor); TeamViewer AI: credits shown for Business, Premium, Corporate and Tensor; no credits shown for Remote Access. MCP integration announced 24 September 2026",
                "https://www.teamviewer.com/fr/pricing/overview/ and https://www.teamviewer.com/en/insights/introducing-teamviewer-model-context-protocol-integration/"
              ],
              [
                "Operating systems",
                "Windows, Linux, macOS, Android; no iOS",
                "Mobile device support as an extension; on iPhone and iPad, screen sharing (\"iOS does not allow the remote controlling of any iOS device\")",
                "https://www.teamviewer.com/fr/pricing/overview/ and https://www.teamviewer.com/en/global/support/knowledge-base/teamviewer-classic/mobile/ios/share-the-screen-on-your-ipad-iphone/"
              ]
            ]
          }
        ]
      },
      {
        "title": "When to choose TeamViewer over PALMI",
        "blocks": [
          {
            "t": "ul",
            "items": [
              "You support **devices with nothing installed**, or private individuals: TeamViewer offers the QuickSupport module for this; PALMI requires its agent.",
              "You need remote support for iPhone or iPad: check which features are available for your iOS version and TeamViewer license.",
              "You want **device monitoring**, asset management or mobile support from the same vendor, as add-ons."
            ]
          }
        ]
      },
      {
        "title": "When to choose PALMI",
        "blocks": [
          {
            "t": "ul",
            "items": [
              "You manage **fleets day to day** and want scripts, deployment and Windows patches included, with no add-on.",
              "You want to **read the agent's code** and be able to self-host the server, or join the waiting list for the service hosted in France.",
              "You work for **several customers** and want one isolated organization per customer, with an audit log.",
              "You prefer per-device pricing."
            ]
          }
        ]
      },
      {
        "title": "How to move from TeamViewer to PALMI",
        "blocks": [
          {
            "t": "ol",
            "items": [
              "Install the self-hosted server, available now with no license fee (AGPL-3.0), or join the waiting list for the service hosted in France.",
              "Create one organization per customer and invite your technicians.",
              "Set consent per group (ask, notify or none) to match what your users expect.",
              "Keep TeamViewer for agentless one-off support if you need it. Check the renewal date and notice period in your TeamViewer contract.",
              "Install the latest published PALMI agent (Windows, Linux, macOS or Android, see \"Download the PALMI agents\"), matching your server version, on each organization's devices, run both tools side by side and remove the old agent only after verifying that PALMI meets each device's needs."
            ]
          }
        ]
      }
    ],
    "faqTitle": "FAQ",
    "faq": [
      {
        "q": "Can PALMI help a computer without installing anything?",
        "a": [
          "PALMI works with an agent installed on each device. TeamViewer offers the QuickSupport module for one-off support without installation."
        ]
      },
      {
        "q": "Does PALMI work on iPhone and iPad?",
        "a": [
          "No, there is no iOS agent. PALMI supports Windows, Linux, macOS and Android (on Android, with user approval for each session)."
        ]
      },
      {
        "q": "Does PALMI do monitoring like TeamViewer's add-on?",
        "a": [
          "No. PALMI does not provide monitoring or alerts in the version reviewed, nor managed backup or antivirus. It covers remote access, scripts, software deployment and Windows patches."
        ]
      }
    ],
    "note": "Comparison prepared by Pulse myIT. Versions, plans, scope and sources are identified above; all sources last checked together on 19 December 2026; only the lines dated 24/12/2026 were rechecked on that date. Features and prices may change. Product names are used for identification; Pulse myIT is not affiliated with any of the vendors named. Report an error: hello@pulsemyit.fr."
  },
  {
    "key": "palmi-vs-meshcentral",
    "nom": "MeshCentral",
    "slug": "palmi-vs-meshcentral",
    "title": "PALMI vs MeshCentral: two open-source tools compared",
    "description": "MeshCentral (Apache-2.0) and PALMI (AGPL-3.0): remote access, scripts, deployment, patches, multi-tenancy. What each does, with dated sources.",
    "h1": "PALMI or MeshCentral: which one should you choose?",
    "enBref": "MeshCentral and PALMI are both open-source tools you can install on your own server: MeshCentral under Apache-2.0, PALMI under AGPL-3.0. MeshCentral is a web console for remote access and management that supports Intel AMT; PALMI provides, in one console, remote desktop and terminal, software deployment (MSI, winget, .deb, .rpm), Windows updates, scheduled scripts and one isolated organization per customer. PALMI does not provide monitoring or alerts in the version reviewed. For MeshCentral, the documentation describes notifications sent to messaging platforms (Telegram, Discord, XMPP, CallMeBot, among others); check the documentation for your version to see whether they meet your alerting needs.",
    "statut": "PALMI is in beta (version {{VERSION}}).",
    "sections": [
      {
        "title": "How do PALMI and MeshCentral differ?",
        "blocks": [
          {
            "t": "table",
            "head": [
              "Criterion",
              "PALMI",
              "MeshCentral",
              "MeshCentral source (checked 19/12/2026)"
            ],
            "rows": [
              [
                "Price",
                "PALMI hosted offer (SaaS), not yet open; prices planned at launch: {{P:mensuel}} excl. VAT per device per month from one device, with no minimum; or {{P:annuel}} excl. VAT per device per month when billed annually. From 101 to 500 devices, each device beyond the 100th is billed {{P:palier}} excl. VAT per month, or {{P:palierAnnuel}} excl. VAT per month when billed annually; the first 100 stay at {{P:mensuel}} excl. VAT (or {{P:annuel}} excl. VAT billed annually). Example for 250 devices: {{P:exemple}} excl. VAT per month billed monthly, {{P:exempleAnnuel}} excl. VAT per month billed annually. Above 500: on quote. SaaS waiting list. Self-hosted: available now, with no license fee (AGPL-3.0).",
                "Open-source software under Apache-2.0, no license fee",
                "https://github.com/Ylianst/MeshCentral"
              ],
              [
                "License",
                "AGPL-3.0",
                "Apache-2.0",
                "https://github.com/Ylianst/MeshCentral"
              ],
              [
                "Self-hosting",
                "Available now, with no license fee (AGPL-3.0): PALMI server and agents publicly downloadable (Windows, Linux, macOS, Android; the macOS agent is not notarized by Apple).",
                "Yes (server on Windows or Linux, among others)",
                "https://docs.meshcentral.com/meshcentral/"
              ],
              [
                "Hosting location stated for the plan reviewed",
                "Your own server (self-hosting available); service hosted by Pulse myIT in France planned, not yet open (SaaS waiting list)",
                "Your own server",
                "https://docs.meshcentral.com/meshcentral/"
              ],
              [
                "Multi-tenant",
                "One isolated organization per customer, 4 roles, per-organization audit",
                "\"Domains\": each domain has separate user accounts and administrators; device groups",
                "https://docs.meshcentral.com/meshcentral/#domains"
              ],
              [
                "Remote desktop",
                "Browser, consent per group, Linux X11 and Wayland (GNOME, KDE Plasma)",
                "Browser, via the Mesh agent, RDP or Intel AMT; terminal and files",
                "https://docs.meshcentral.com/meshcentral/"
              ],
              [
                "Scripts",
                "Per-organization library, per-device output, scheduled tasks with catch-up",
                "Terminal for \"scripting or quick tasks with CLI tools\"",
                "https://docs.meshcentral.com/meshcentral/"
              ],
              [
                "Monitoring and alerts",
                "\u2014",
                "Notifications through messaging platforms (Telegram, Discord, XMPP, CallMeBot); web interface with event and server-statistics views",
                "https://docs.meshcentral.com/messaging/ and https://docs.meshcentral.com/meshcentral/"
              ],
              [
                "Operating systems",
                "Windows, Linux, macOS, Android",
                "Windows, Linux, macOS (11 and later) and Android agents, agentless Intel AMT; the repository also mentions added iOS agent support (commit of 30 November 2026)",
                "https://docs.meshcentral.com/meshcentral/agents/ and https://github.com/Ylianst/MeshCentral"
              ]
            ]
          }
        ]
      },
      {
        "title": "When to choose MeshCentral over PALMI",
        "blocks": [
          {
            "t": "ul",
            "items": [
              "You use **Intel AMT** (out-of-band management): MeshCentral supports it.",
              "The MeshCentral repository shows about 7,900 GitHub stars as of 18 December 2026; this is not a user count.",
              "You prefer a **permissive license** (Apache-2.0) to a reciprocal one (AGPL-3.0).",
              "You only need remote desktop, terminal and file access."
            ]
          }
        ]
      },
      {
        "title": "When to choose PALMI",
        "blocks": [
          {
            "t": "ul",
            "items": [
              "You want **software deployment**, **Windows patches** and **scheduled scripts** with per-device results in the same console.",
              "You manage **several customers** and want one isolated organization per customer, with roles and an audit log per organization.",
              "You prefer a **service hosted in France** to running your own server: PALMI's hosted offer is planned in France (the provider will be announced before launch); join the SaaS waiting list.",
              "You want to plug in **your own AI assistant** through the MCP connector. MCP server and AI agents included, with no additional charge per user or per AI-agent connection. The AI provider subscription remains the customer's responsibility."
            ]
          }
        ]
      },
      {
        "title": "How to move from MeshCentral to PALMI",
        "blocks": [
          {
            "t": "ol",
            "items": [
              "Install the self-hosted server (Docker Compose), available now with no license fee (AGPL-3.0), or join the waiting list for the service hosted in France.",
              "Create one organization per customer (or per MeshCentral domain) and invite your technicians.",
              "Recreate your usual scripts in the PALMI library and schedule them.",
              "Keep MeshCentral for machines managed through Intel AMT, if any.",
              "Install the latest published PALMI agent (Windows, Linux, macOS or Android, see \"Download the PALMI agents\"), matching your server version, on each organization's devices; run both tools side by side and remove the old agent only after verifying that PALMI meets each device's needs."
            ]
          }
        ]
      }
    ],
    "faqTitle": "FAQ",
    "faq": [
      {
        "q": "Are both free?",
        "a": [
          "Both can be self-hosted with no license fee. PALMI also plans a paid hosted service in France, not yet open (SaaS waiting list); prices planned at launch: from {{P:mensuel}} excl. VAT per device per month ({{P:annuel}} excl. VAT billed annually; from 101 to 500 devices, each device beyond the 100th is billed {{P:palier}} excl. VAT per month, or {{P:palierAnnuel}} excl. VAT billed annually; example for 250 devices: {{P:exemple}} excl. VAT per month billed monthly, {{P:exempleAnnuel}} excl. VAT per month billed annually)."
        ]
      }
    ],
    "note": "Comparison prepared by Pulse myIT. Versions, plans, scope and sources are identified above; all sources last checked together on 19 December 2026; only the lines dated 24/12/2026 were rechecked on that date. Features and prices may change. Product names are used for identification; Pulse myIT is not affiliated with any of the vendors named. Report an error: hello@pulsemyit.fr."
  },
  {
    "key": "palmi-vs-rustdesk",
    "nom": "RustDesk",
    "slug": "palmi-vs-rustdesk",
    "title": "PALMI vs RustDesk: remote desktop or remote management?",
    "description": "RustDesk (client and OSS server) and PALMI are AGPL-3.0. One is remote desktop software, the other a multi-tenant RMM. Dated sources inside.",
    "h1": "PALMI or RustDesk: which one should you choose?",
    "enBref": "RustDesk's client and open-source server are released under AGPL-3.0, like PALMI, and both can be self-hosted. RustDesk is first of all remote desktop software, with an open-source server and no license fee, plus a paid Server Pro offer (from $11.88/month, billed annually); PALMI is a multi-tenant fleet management console that adds scripts, software deployment, Windows patches and a per-organization audit log to remote desktop. RustDesk offers an iOS app (App Store); its documentation states that iOS cannot be controlled remotely. PALMI does not provide monitoring or alerts in the version reviewed.",
    "statut": "PALMI is in beta (version {{VERSION}}).",
    "sections": [
      {
        "title": "How do PALMI and RustDesk differ?",
        "blocks": [
          {
            "t": "table",
            "head": [
              "Criterion",
              "PALMI",
              "RustDesk",
              "RustDesk source (checked 19/12/2026)"
            ],
            "rows": [
              [
                "Price",
                "PALMI hosted offer (SaaS), not yet open; prices planned at launch: {{P:mensuel}} excl. VAT per device per month from one device, with no minimum; or {{P:annuel}} excl. VAT per device per month when billed annually. From 101 to 500 devices, each device beyond the 100th is billed {{P:palier}} excl. VAT per month, or {{P:palierAnnuel}} excl. VAT per month when billed annually; the first 100 stay at {{P:mensuel}} excl. VAT (or {{P:annuel}} excl. VAT billed annually). Example for 250 devices: {{P:exemple}} excl. VAT per month billed monthly, {{P:exempleAnnuel}} excl. VAT per month billed annually. Above 500: on quote. SaaS waiting list. Self-hosted: available now, with no license fee (AGPL-3.0).",
                "OSS server: $0. Server Pro (self-hosted, \"NOT a SaaS subscription\"): Individual $11.88/month (1 user, 20 devices), Basic $23.88/month (10 users, 100 devices); \"Customized\" plans: +$1.20 per user and +$0.12 per device; annual billing",
                "https://rustdesk.com/pricing"
              ],
              [
                "License",
                "AGPL-3.0",
                "Client and OSS server under AGPL-3.0; Server Pro: paid offer",
                "https://github.com/rustdesk/rustdesk, https://github.com/rustdesk/rustdesk-server and https://rustdesk.com/pricing"
              ],
              [
                "Self-hosting",
                "Available now, with no license fee (AGPL-3.0): PALMI server and agents publicly downloadable (Windows, Linux, macOS, Android; the macOS agent is not notarized by Apple).",
                "Yes (OSS or Pro; install script, Docker Compose or deb package)",
                "https://rustdesk.com/docs/en/self-host/"
              ],
              [
                "Hosting location stated for the plan reviewed",
                "Your own server (self-hosting available); service hosted by Pulse myIT in France planned, not yet open (SaaS waiting list)",
                "Your own server (\"NOT a SaaS subscription\")",
                "https://rustdesk.com/pricing"
              ],
              [
                "Multi-tenant",
                "One isolated organization per customer, 4 roles, per-organization audit",
                "Server Pro: web console, address book, access control; cross-group access, OIDC and LDAP in the Basic plan",
                "https://rustdesk.com/pricing"
              ],
              [
                "Remote desktop",
                "Browser, on devices with an agent",
                "Yes, client app; Server Pro web client subject to a volume condition (users × 10 + devices ≥ 400)",
                "https://rustdesk.com/pricing"
              ],
              [
                "Operating systems",
                "Windows, Linux (X11, Wayland GNOME and KDE Plasma), macOS, Android; no iOS",
                "Windows, macOS, Linux, Android, Web; iOS as controller (\"iOS (cannot be controlled remotely)\")",
                "https://rustdesk.com/docs/en/client/"
              ]
            ]
          }
        ]
      },
      {
        "title": "When to choose RustDesk over PALMI",
        "blocks": [
          {
            "t": "ul",
            "items": [
              "You **only need remote desktop**, with a lightweight server you host yourself.",
              "You want to **control devices from an iPhone or iPad** with RustDesk's iOS client, or use a desktop app on the technician side.",
              "The RustDesk client repository showed about 136,000 GitHub stars on 18 December 2026 (https://github.com/rustdesk/rustdesk); this is not a user count.",
              "A small volume is enough: Server Pro Individual covers 20 devices for $11.88/month billed annually."
            ]
          }
        ]
      },
      {
        "title": "When to choose PALMI",
        "blocks": [
          {
            "t": "ul",
            "items": [
              "Beyond remote access, you want **scripts, software deployment and Windows patches**.",
              "You manage **several customers**, each with an isolated organization and its own audit log.",
              "You want a per-device hardware and software **inventory** and **Windows event logs** without opening a session.",
              "You prefer a service hosted in France: PALMI's hosted offer is planned in France (SaaS waiting list); the provider and data scope will be confirmed before launch."
            ]
          },
          {
            "t": "p",
            "text": "Depending on your needs, you can use RustDesk for support and PALMI for fleet management (editorial opinion by Pulse myIT)."
          }
        ]
      },
      {
        "title": "How to move from RustDesk to PALMI",
        "blocks": [
          {
            "t": "ol",
            "items": [
              "Install the self-hosted server (Docker Compose), available now with no license fee (AGPL-3.0), or join the waiting list for the service hosted in France.",
              "Create one organization per customer and invite your technicians.",
              "Set consent per group for remote control.",
              "Keep RustDesk if you need its iOS app (iPhone, iPad) or occasional support on a device where the PALMI agent is not installed.",
              "Install the latest published PALMI agent (Windows, Linux, macOS or Android, see \"Download the PALMI agents\"), matching your server version, on each organization's devices, run both tools side by side and remove the old agent only after verifying that PALMI meets each device's needs."
            ]
          }
        ]
      }
    ],
    "faqTitle": "FAQ",
    "faq": [
      {
        "q": "Do PALMI and RustDesk have the same license?",
        "a": [
          "Yes for RustDesk's client and open-source server: AGPL-3.0, like PALMI. RustDesk Server Pro, however, is a paid offer."
        ]
      },
      {
        "q": "Can I control devices from an iPhone with PALMI?",
        "a": [
          "PALMI has no iOS agent (iOS and iPadOS are not supported) and no dedicated technician app: everything happens in the web console."
        ]
      },
      {
        "q": "Does PALMI do monitoring?",
        "a": [
          "No. PALMI does not provide monitoring or alerts in the version reviewed."
        ]
      }
    ],
    "note": "Comparison prepared by Pulse myIT. Versions, plans, scope and sources are identified above; all sources last checked together on 19 December 2026; only the lines dated 24/12/2026 were rechecked on that date. Features and prices may change. Product names are used for identification; Pulse myIT is not affiliated with any of the vendors named. Report an error: hello@pulsemyit.fr."
  },
  {
    "key": "palmi-vs-ninjaone",
    "nom": "NinjaOne",
    "slug": "palmi-vs-ninjaone",
    "title": "PALMI vs NinjaOne: open-source, self-hostable RMM",
    "description": "Per-device pricing, open code, hosting: how PALMI (AGPL-3.0) differs from NinjaOne, and what NinjaOne does that PALMI does not. Dated sources.",
    "h1": "PALMI or NinjaOne: which one for your customers?",
    "enBref": "NinjaOne is a commercial SaaS IT management platform (RMM, patching, backup, MDM, remote access) that does not publish its full price list: its pricing page states from $1.50 per device per month at 10,000 endpoints up to $3.75 at 50 or fewer, varying by region and products, for the commercial non-FedRAMP instance. PALMI is an open-source RMM (AGPL-3.0), self-hostable now with no license fee, with a service hosted in France planned (SaaS waiting list), that covers some remote access, scripting, deployment and Windows patching functions across several customers. PALMI does not provide monitoring or alerts in the version reviewed, nor managed device backup or ticketing: NinjaOne covers a wider scope.",
    "statut": "PALMI is in beta (version {{VERSION}}).",
    "sections": [
      {
        "title": "How do PALMI and NinjaOne differ?",
        "blocks": [
          {
            "t": "table",
            "head": [
              "Criterion",
              "PALMI",
              "NinjaOne",
              "NinjaOne source (checked 19/12/2026)"
            ],
            "rows": [
              [
                "Price",
                "PALMI hosted offer (SaaS), not yet open; prices planned at launch: {{P:mensuel}} excl. VAT per device per month from one device, with no minimum; or {{P:annuel}} excl. VAT per device per month when billed annually. From 101 to 500 devices, each device beyond the 100th is billed {{P:palier}} excl. VAT per month, or {{P:palierAnnuel}} excl. VAT per month when billed annually; the first 100 stay at {{P:mensuel}} excl. VAT (or {{P:annuel}} excl. VAT billed annually). Example for 250 devices: {{P:exemple}} excl. VAT per month billed monthly, {{P:exempleAnnuel}} excl. VAT per month billed annually. Above 500: on quote. SaaS waiting list. Self-hosted: available now, with no license fee (AGPL-3.0). MCP server and AI agents included, with no additional charge per user or per AI-agent connection. The AI provider subscription remains the customer's responsibility.",
                "Full price list not published (\"we don't publicly list our full pricing\"). \"As low as\" $1.50 per device per month at 10,000 endpoints, $3.75 at 50 or fewer; varies by region and products; commercial non-FedRAMP instance. 14-day free trial",
                "https://www.ninjaone.com/pricing/"
              ],
              [
                "Delivery model",
                "Available now, with no license fee (AGPL-3.0): PALMI server and agents publicly downloadable (Windows, Linux, macOS, Android; the macOS agent is not notarized by Apple). Service hosted by Pulse myIT in France planned, not yet open (SaaS waiting list).",
                "SaaS platform (\"SaaS-native platform\")",
                "https://www.ninjaone.com/msp/ (checked 24/12/2026)"
              ],
              [
                "Multi-tenant",
                "One isolated organization per customer, 4 roles",
                "Dedicated MSP offer (\"100,000+ endpoints per tenant\")",
                "https://www.ninjaone.com/msp/"
              ],
              [
                "Remote desktop",
                "Browser, consent per group",
                "\"Remote Access\" offered among products",
                "https://www.ninjaone.com/pricing/"
              ],
              [
                "Scripts",
                "Library, scheduled tasks",
                "Yes (\"Script deployment tool\", \"condition-based script deployments\")",
                "https://www.ninjaone.com/rmm/"
              ],
              [
                "Software deployment",
                "MSI, EXE, winget, .deb, .rpm",
                "Yes, on Windows, macOS and Linux",
                "https://www.ninjaone.com/software-deployment/"
              ],
              [
                "Patches",
                "Windows only",
                "Windows, macOS, Linux and third-party applications",
                "https://www.ninjaone.com/rmm/"
              ],
              [
                "Monitoring and alerts",
                "\u2014",
                "Yes (real-time monitoring, automatic technician notification)",
                "https://www.ninjaone.com/rmm/"
              ],
              [
                "AI / MCP",
                "Through the MCP server, an AI agent can read fleet information and propose scripts, whose execution requires human approval in the console. It can also request a visual troubleshooting session lasting 5 to 30 minutes, followed live, which a person must accept in the console before it starts. MCP server and AI agents included, with no additional charge per user or per AI-agent connection. The AI provider subscription remains the customer's responsibility.",
                "MCP server in early access: read access, scripts, reboots, tickets",
                "https://www.ninjaone.com/docs/ticketing/katana-ai-getting-started-with-the-model-context-protocol/ (checked 24/12/2026)"
              ],
              [
                "Operating systems",
                "Windows, Linux, macOS, Android; no iOS",
                "Windows, macOS, Linux; Android and Apple mobile devices via MDM",
                "https://www.ninjaone.com/rmm/ and https://www.ninjaone.com/mdm/"
              ]
            ]
          },
          {
            "t": "p",
            "text": "Outside the table: NinjaOne also offers backup, MDM and ticketing (https://www.ninjaone.com/pricing/ and the site's product menu, checked 19/12/2026). PALMI offers neither managed backup nor ticketing, and does not support iOS/iPadOS."
          }
        ]
      },
      {
        "title": "When to choose NinjaOne over PALMI",
        "blocks": [
          {
            "t": "ul",
            "items": [
              "You want **one platform** for monitoring, alerting, backup, MDM and ticketing.",
              "You need **macOS or Linux patching**, or Android and Apple mobile device management through MDM: PALMI only patches Windows.",
              "You manage a **very large fleet**: NinjaOne states 100,000+ endpoints per tenant.",
              "You prefer SaaS, and quote-based pricing suits you."
            ]
          }
        ]
      },
      {
        "title": "When to choose PALMI",
        "blocks": [
          {
            "t": "ul",
            "items": [
              "You want published per-device pricing (prices planned for the launch of the hosted offer); subscription terms are set out in the PALMI offer.",
              "You want to **read the code** and self-host now, with no license fee (AGPL-3.0).",
              "You want **a French vendor and a service hosted in France** (hosted offer planned, provider announced before launch; SaaS waiting list).",
              "You need remote access, scripts, deployment and Windows patches, and you already have a monitoring tool."
            ]
          }
        ]
      },
      {
        "title": "How to move from NinjaOne to PALMI",
        "blocks": [
          {
            "t": "ol",
            "items": [
              "List what you use in NinjaOne: monitoring, backup and ticketing will have to stay in another tool.",
              "Install the self-hosted server, available now with no license fee (AGPL-3.0), or join the waiting list for the service hosted in France.",
              "Create one organization per customer and invite your technicians.",
              "Recreate your scripts, scheduled tasks and maintenance windows.",
              "Install the latest published PALMI agent (Windows, Linux, macOS or Android, see \"Download the PALMI agents\"), matching your server version, on each organization's devices, run both tools side by side and remove the old agent only after verifying that PALMI meets each device's needs."
            ]
          }
        ]
      }
    ],
    "faqTitle": "FAQ",
    "faq": [
      {
        "q": "Does PALMI fully replace NinjaOne?",
        "a": [
          "No. PALMI does not provide monitoring or alerts in the version reviewed, nor managed device backup or ticketing, and does not support iOS/iPadOS. PALMI covers some remote access, scripting, deployment and Windows patching functions; verify that they meet your needs before migrating."
        ]
      },
      {
        "q": "How much does PALMI cost for 100 devices?",
        "a": [
          "At the prices planned for the launch of the hosted offer (not yet open, SaaS waiting list), for example, 100 devices at {{P:mensuel}} excl. VAT per device per month total {{P:cent}} excl. VAT per month; at {{P:annuel}} excl. VAT per device per month on annual billing, {{P:centParAn}} excl. VAT per year, excluding any fees stated in the offer. From 101 to 500 devices, each device beyond the 100th is billed {{P:palier}} excl. VAT per month, or {{P:palierAnnuel}} excl. VAT on annual billing, so 250 devices total {{P:exemple}} excl. VAT per month billed monthly, or {{P:exempleAnnuel}} excl. VAT per month billed annually. Self-hosting is available now, with no license fee (AGPL-3.0). For 100 devices, request a NinjaOne quote for the relevant country and modules."
        ]
      },
      {
        "q": "Where is PALMI data hosted?",
        "a": [
          "When self-hosted, available now, on the server of your choice. The service hosted by Pulse myIT, not yet open (SaaS waiting list), is planned in France."
        ]
      }
    ],
    "note": "Comparison prepared by Pulse myIT. Versions, plans, scope and sources are identified above; all sources last checked together on 19 December 2026; only the lines dated 24/12/2026 were rechecked on that date. Features and prices may change. Product names are used for identification; Pulse myIT is not affiliated with any of the vendors named. Report an error: hello@pulsemyit.fr."
  },
  {
    "key": "palmi-vs-atera",
    "nom": "Atera",
    "slug": "palmi-vs-atera",
    "title": "PALMI vs Atera: per-device or per-technician pricing?",
    "description": "Atera charges per technician; per-device pricing is planned when PALMI Cloud opens. License, hosting, ticketing, monitoring, AI: a sourced, dated comparison, limits included.",
    "h1": "PALMI or Atera: which one for your MSP business?",
    "enBref": "Atera is a commercial SaaS RMM and ticketing platform, priced per technician with unlimited devices (MSP Pro at €129 per technician per month, billed annually; the page does not state how VAT applies). PALMI is an open-source RMM (AGPL-3.0), self-hostable now with no license fee, with a service hosted in France planned (SaaS waiting list), priced per device. Depending on the MSP plan, Atera offers ticketing and management features, as well as monitoring and alerts; PALMI does not provide monitoring or alerts in the version reviewed, and an MSP that needs a built-in PSA keeps a separate tool alongside PALMI.",
    "statut": "PALMI is in early access (version {{VERSION}}).",
    "sections": [
      {
        "title": "How do PALMI and Atera differ?",
        "blocks": [
          {
            "t": "table",
            "head": [
              "Criterion",
              "PALMI",
              "Atera",
              "Atera source (checked 19/12/2026)"
            ],
            "rows": [
              [
                "Price",
                "PALMI hosted offer (SaaS), not yet open; prices planned at launch: {{P:mensuel}} excl. VAT per device per month from one device, with no minimum; or {{P:annuel}} excl. VAT per device per month when billed annually. From 101 to 500 devices, each device beyond the 100th is billed {{P:palier}} excl. VAT per month, or {{P:palierAnnuel}} excl. VAT per month when billed annually; the first 100 stay at {{P:mensuel}} excl. VAT (or {{P:annuel}} excl. VAT billed annually). Example for 250 devices: {{P:exemple}} excl. VAT per month billed monthly, {{P:exempleAnnuel}} excl. VAT per month billed annually. Above 500: on quote. SaaS waiting list. Self-hosted: available now, with no license fee (AGPL-3.0). MCP server and AI agents included, with no additional charge per user or per AI-agent connection. The AI provider subscription remains the customer's responsibility.",
                "Per technician, unlimited devices (\"Pay-per-technician for unlimited endpoints\"). MSP: Pro €129/month billed annually (€139 monthly), Growth €159 (€189), Power €209 (€249), Superpower: contact sales. VAT not stated on the page. 30-day free trial, no credit card",
                "https://www.atera.com/msp-pricing/"
              ],
              [
                "Multi-tenant",
                "One isolated organization per customer, 4 roles, per-organization audit",
                "MSP offer; audit log retained 1 month (Pro), 6 months (Growth), 12 months (Power), 7 years (Superpower)",
                "https://www.atera.com/msp-pricing/"
              ],
              [
                "Remote desktop",
                "In the browser, from the PALMI console",
                "Through integrated third-party tools: Splashtop (2 concurrent sessions on Pro, unlimited from Growth), AnyDesk (from Growth); ScreenConnect or TeamViewer with your own license",
                "https://www.atera.com/msp-pricing/"
              ],
              [
                "Scripts",
                "Library, scheduled tasks",
                "IT automations, AI script generator",
                "https://www.atera.com/msp-pricing/"
              ],
              [
                "Software deployment",
                "MSI, EXE, winget, .deb, .rpm",
                "Software management (Homebrew, Chocolatey, WinGet); private software repository in Superpower",
                "https://www.atera.com/msp-pricing/"
              ],
              [
                "Windows patches",
                "Yes, with maintenance windows",
                "Yes (\"Patch management\")",
                "https://www.atera.com/msp-pricing/"
              ],
              [
                "Monitoring and alerts",
                "\u2014",
                "Yes: real-time monitoring, custom alert profiles; Network Discovery add-on (SNMP monitoring) at €29 per technician per month",
                "https://www.atera.com/msp-pricing/"
              ],
              [
                "AI / MCP",
                "Through the MCP server, an AI agent can read fleet information and propose scripts, whose execution requires human approval in the console. It can also request a visual troubleshooting session lasting 5 to 30 minutes, followed live, which a person must accept in the console before it starts. MCP server and AI agents included, with no additional charge per user or per AI-agent connection. The AI provider subscription remains the customer's responsibility.",
                "AI Copilot included in all plans; \"AI MCP integration\" listed in the pricing grid; Atera's help states that MCP integrations currently work with Robin, its AI agent.",
                "https://www.atera.com/msp-pricing/ and https://support.atera.com/hc/en-us/articles/24164010860700-AI-Center-Model-Context-Protocol-MCP-integrations (accessed 18 December 2026)"
              ],
              [
                "Operating systems",
                "Windows, Linux, macOS, Android; no iOS",
                "Pro: Windows; Growth and up: Windows, Mac and Linux. Technician mobile app for iOS and Android",
                "https://www.atera.com/msp-pricing/"
              ]
            ]
          },
          {
            "t": "p",
            "text": "Outside the table: Depending on the MSP plan, Atera offers ticketing and management features; check the included features and add-ons for the plan compared. As of 18 December 2026, the MSP price page ticks \"Ticketing & helpdesk\", customer portal, time tracking and billing in all four plans (https://www.atera.com/msp-pricing/). PALMI does not offer these."
          }
        ]
      },
      {
        "title": "When to choose Atera over PALMI",
        "blocks": [
          {
            "t": "ul",
            "items": [
              "You want **RMM and ticketing in one tool**, with a customer portal, time tracking and billing.",
              "You need **monitoring and alerts**, including SNMP network monitoring as an add-on.",
              "You are **one or two technicians with a very large fleet**: per-technician pricing, independent of device count, can then be lower.",
              "You want a **mobile technician app** (iOS and Android)."
            ]
          }
        ]
      },
      {
        "title": "When to choose PALMI",
        "blocks": [
          {
            "t": "ul",
            "items": [
              "Your team has **several technicians**: the prices planned at the launch of the hosted offer are stated per device.",
              "You want to **read the code** and self-host now, with no license fee (AGPL-3.0), or wait for the service hosted in France (SaaS waiting list).",
              "You want remote control from the PALMI console."
            ]
          }
        ]
      },
      {
        "title": "How to move from Atera to PALMI",
        "blocks": [
          {
            "t": "ol",
            "items": [
              "Keep or choose a ticketing tool (for example GLPI): PALMI has none.",
              "Install the self-hosted server, available now with no license fee (AGPL-3.0), or join the waiting list for the service hosted in France.",
              "Create one organization per Atera customer and invite your technicians.",
              "Recreate your scripts, deployments and maintenance windows.",
              "Install the latest published PALMI agent (Windows, Linux, macOS or Android, see \"Download the PALMI agents\"), matching your server version, on each organization's devices, run both tools side by side and remove the old agent only after verifying that PALMI meets each device's needs."
            ]
          }
        ]
      }
    ],
    "faqTitle": "FAQ",
    "faq": [
      {
        "q": "Does PALMI have ticketing like Atera?",
        "a": [
          "No. PALMI has no ticketing or PSA, and does not provide monitoring or alerts in the version reviewed. It is used alongside your ticketing tool."
        ]
      },
      {
        "q": "Does PALMI charge for technicians or AI agents?",
        "a": [
          "No. The prices planned at the launch of the hosted offer are stated per device per month. MCP server and AI agents included, with no additional charge per user or per AI-agent connection. The AI provider subscription remains the customer's responsibility."
        ]
      }
    ],
    "note": "Comparison prepared by Pulse myIT. Versions, plans, scope and sources are identified above; sources last checked on 19 December 2026. Features and prices may change. Product names are used for identification; Pulse myIT is not affiliated with any of the vendors named. Report an error: hello@pulsemyit.fr."
  }
]

const TOUS_EN = prixDans(mentionMcp(BRUT_EN, 'en'), 'en')

// Aucun comparatif reporté (Atera remis le 18/12/2026 : relevé manuel de ses sources). Liste prévue pour un report futur.
// Atera reporté (décision de Killian, 18/12/2026) : texte conservé, non publié.
export const VS_REPORTES = ['palmi-vs-atera']
export const VS_EN_REPORTES = TOUS_EN.filter((d) => VS_REPORTES.includes(d.key))
// Ouverture GEO et titre de page par besoin (#267), voir vs-geo.mjs.
export const VS_EN = TOUS_EN.filter((d) => !VS_REPORTES.includes(d.key)).map((d) => ({ ...d, title: GEO[d.key].en.title, geo: GEO[d.key].en }))
