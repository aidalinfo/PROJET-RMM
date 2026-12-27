// English content of the PALMI site, served under /en/ (issue #178): a faithful mirror of contenu-fr.mjs.
// Same rule: no invented fact. Paths are translated; each page pairs with its French twin through hreflang.
import { cards, esc, points, prose, table } from './composants.mjs'
import { LIENS, lienInstallation } from './textes.mjs'
import { TARIFS as T, bouton, boutonsAttente, eur, MENTION_MCP, formulaireTarifs, mensuelCloud, niveauxSupport, SUPPORT } from './tarifs.mjs'

const L = 'en'
const a = (href, text) => href.startsWith('http') ? `<a href="${href}" rel="noopener">${text}</a>` : `<a href="${href}">${text}</a>`
const YES = 'Yes'
const NO = 'No'

const SYSTEMS = table(['System', 'Supported versions', 'Architectures'], [
  ['Windows', 'Windows 10 and 11, Windows Server', 'x64; Windows 11 on ARM64'],
  ['Linux', 'Debian 12 and 13, Ubuntu 24.04 and 26.04 (.deb package); Rocky Linux 9, AlmaLinux 9, Fedora 44 and 45 (.rpm package), with systemd', 'x86_64, aarch64'],
  ['macOS', 'The two latest major versions', 'Apple Silicon and Intel'],
  ['Android', 'Android 10 or later, for attended support', 'Phones and tablets']
], 'Systems supported by the PALMI agent')

export const EN = {
  accueil: {
    path: '/en/',
    crumb: 'Home',
    title: 'PALMI · Open source RMM with remote control for MSPs',
    description: 'PALMI, an open source RMM under AGPL-3.0: remote control, scripts, deployments and Windows event logs, for MSPs and IT departments.',
    resume: 'Open-source console to manage and remotely control your fleet.'
  },

  fonctionnalites: {
    path: '/en/features/',
    crumb: 'Features',
    title: 'PALMI features · Open-source remote control and device management',
    description: 'Inventory, remote desktop and terminal, scripts, deployments, Windows updates and event logs, audit log: every feature of PALMI.',
    kick: 'Features',
    h1: 'Everything you do on a computer, from the console.',
    lede: 'PALMI is an open-source web console that brings together fleet inventory, remote control, scripts, software deployment, Windows updates and Windows event logs. Every action goes through the agent installed on the device and leaves a trace in the organization’s audit log. Every feature is included; none is held back.',
    resume: 'Every console feature, on one device or on a group.',
    body: [
      {
        kick: 'Know your fleet',
        title: 'What does the console know about each device?',
        body: cards([
          { icon: 'i-inventory-2', title: 'Fleet inventory', text: 'Hardware, system, disks, network and installed software of each device, organized by group.', href: '/en/features/inventory/' },
          { icon: 'i-computer', title: 'Agent and enrollment', text: 'One enrollment token, one install command, and the device shows up in the console.', href: '/en/features/agent/' }
        ], L, { two: true })
      },
      {
        kick: 'Take action',
        title: 'How do you work on a device remotely?',
        alt: true,
        body: cards([
          { icon: 'i-screen-share', title: 'Remote desktop', text: 'Take control of the screen from the browser, with consent set per group.', href: '/en/features/remote-desktop/' },
          { icon: 'i-terminal', title: 'Remote terminal', text: 'PowerShell, cmd, sh or Bash, as SYSTEM or as the signed-in user, with the session recorded.', href: '/en/features/remote-terminal/' },
          { icon: 'i-folder-open', title: 'File transfer', text: 'Browse, upload and download files, with a hash checked end to end.', href: '/en/features/file-transfer/' }
        ], L)
      },
      {
        kick: 'Automate',
        title: 'How do you act on many devices at once?',
        body: cards([
          { icon: 'i-terminal', title: 'Scripts', text: 'A script library per organization, run on a selection or a group, with results per device.', href: '/en/features/scripts/' },
          { icon: 'i-sync', title: 'Scheduled tasks', text: 'A library script run again on a cron schedule, with catch-up for offline devices.', href: '/en/features/scheduled-tasks/' },
          { icon: 'i-policy', title: 'AI agents', text: 'Connect an AI assistant with read access; it proposes, a person approves in the console.', href: '/en/features/ai-agents/' }
        ], L)
      },
      {
        kick: 'Deploy and patch',
        title: 'How do you install software and updates?',
        alt: true,
        body: cards([
          { icon: 'i-rocket-launch', title: 'Software deployment', text: 'MSI, silent EXE, winget, .deb and .rpm, tracked device by device.', href: '/en/features/software-deployment/' },
          { icon: 'i-system-update-alt', title: 'Windows updates', text: 'The pending updates of each computer, installed now or at the time you choose.', href: '/en/features/windows-updates/' },
          { icon: 'i-policy', title: 'Maintenance windows', text: 'The time slots in which deployments and tasks are allowed to start.', href: '/en/features/maintenance-windows/' }
        ], L)
      },
      {
        kick: 'Keep a trail',
        title: 'How do you know what happened?',
        body: cards([
          { icon: 'i-receipt-long', title: 'Windows event logs', text: 'The Event Viewer of your computers, read from the console without opening a session.', href: '/en/features/windows-event-logs/' },
          { icon: 'i-history', title: 'Audit log', text: 'Who did what, on which device, and when: successes and failures, append-only.', href: '/en/features/audit-log/' }
        ], L, { two: true })
      },
      {
        kick: 'By system',
        title: 'Which features on which system?',
        alt: true,
        body: table(['Feature', 'Windows', 'Linux', 'macOS', 'Android'], [
          [a('/en/features/remote-desktop/', 'Remote desktop'), YES, 'Yes (X11, or Wayland on GNOME or KDE Plasma)', YES, 'Yes, with the user’s consent at each session'],
          [a('/en/features/remote-terminal/', 'Remote terminal'), 'Yes (PowerShell, cmd)', 'Yes (sh, Bash)', 'Yes (sh, Bash)', NO],
          [a('/en/features/file-transfer/', 'File transfer'), YES, YES, YES, NO],
          [a('/en/features/scripts/', 'Scripts and scheduled tasks'), 'Yes (PowerShell, cmd)', 'Yes (sh, Bash)', 'Yes (sh, Bash)', NO],
          [a('/en/features/software-deployment/', 'Software deployment'), 'Yes (MSI, EXE, winget)', 'Yes (.deb, .rpm)', NO, NO],
          [a('/en/features/windows-updates/', 'Updates'), YES, NO, NO, NO],
          [a('/en/features/windows-event-logs/', 'Event logs'), YES, NO, NO, NO]
        ], 'PALMI features by operating system') + prose(`<p>Agent systems and versions: see ${a('/en/features/agent/', 'the PALMI agent')}.</p>`)
      }
    ]
  },

  inventaire: {
    path: '/en/features/inventory/',
    crumb: 'Fleet inventory',
    title: 'IT fleet inventory · PALMI',
    description: 'Hardware and software inventory of each device, groups, search by software and version, CSV export: fleet inventory in PALMI.',
    kick: 'Know your fleet',
    h1: 'Fleet inventory: each device, its hardware, its software.',
    lede: 'PALMI keeps the inventory of each enrolled device: system, hardware, disks, network and installed software, reported by the agent. The console finds, in one search, the devices that have a given program in a given version.',
    resume: 'Hardware, system and software of each device, search by version.',
    body: [
      {
        title: 'What does a device record contain?',
        body: table(['Section', 'Information reported by the agent'], [
          ['System', 'Host name, domain, operating system (name, version, build, architecture), boot time, signed-in users'],
          ['Hardware', 'Manufacturer, model, serial number, processor, cores and threads, memory'],
          ['Disks', 'Mount point, file system, total and free space'],
          ['Network', 'Interfaces, MAC addresses and IP addresses'],
          ['Software', 'Name, version, publisher and install date of each installed program'],
          ['Phones and tablets', 'Mobile-specific information: battery, security patch level, network']
        ], 'Inventory content of a device')
      },
      {
        title: 'How do you find a program across the fleet?',
        alt: true,
        body: points([
          { icon: 'i-inventory-2', title: 'Search by program and version', text: 'Which devices have a given program, and in which version: exact name (case-insensitive), optional version.' },
          { icon: 'i-receipt-long', title: 'Software on a device', text: 'The program list of each device, filterable by name, publisher or version.' },
          { icon: 'i-download', title: 'CSV export', text: 'The device list can be exported as CSV.' }
        ])
      },
      {
        title: 'How is the fleet organized?',
        body: points([
          { icon: 'i-apartment', title: 'One organization per customer', text: 'Each organization sees only its own devices. See the MSP page.' },
          { icon: 'i-dns', title: 'Device groups', text: 'Devices are sorted into groups; a group is a target for scripts and scheduled tasks, and sets consent to remote control.' },
          { icon: 'i-history', title: 'A removed device keeps its history', text: 'Removal is soft: host name and history stay available.' },
          { icon: 'i-vpn-key', title: 'Who sees, who manages', text: 'Every role sees devices; only owners and administrators manage devices and groups.' }
        ])
      }
    ]
  },

  agent: {
    path: '/en/features/agent/',
    crumb: 'Agent and enrollment',
    title: 'The PALMI agent: installation, enrollment and updates',
    description: 'The PALMI agent for Windows, Linux, macOS and Android: supported systems, token enrollment, outbound connection, staged updates with automatic rollback.',
    kick: 'Agent',
    h1: 'The PALMI agent: install it once, it joins the console on its own.',
    lede: 'The agent is a service installed on each device you manage, written in Rust and published under AGPL-3.0 like the rest of PALMI. It opens an outbound connection to your server by itself and opens no listening port on the device. One enrollment token is enough for it to show up in the console.',
    resume: 'Supported systems, token enrollment, staged updates.',
    body: [
      { title: 'Which systems does the agent run on?', body: SYSTEMS + prose('<p>On another system or version, the agent may start, but nothing there is tested or guaranteed. iOS and iPadOS are not supported.</p>') },
      {
        title: 'How do you enroll a device?',
        alt: true,
        body: points([
          { icon: 'i-vpn-key', title: '1. Create an enrollment token', text: 'Label, target group, validity from 1 hour to 30 days, number of uses. The token is shown only once: the server keeps only its hash.' },
          { icon: 'i-download', title: '2. Run the install command', text: 'The console provides the agent and the command for the chosen system, with the server address and its certificate fingerprint.' },
          { icon: 'i-terminal', title: '3. Type the token', text: 'The token is never passed as an argument: it is typed and sent through standard input, so it stays out of the shell history and the process list.' },
          { icon: 'i-computer', title: '4. The device shows up in the console', text: 'In the group chosen when the token was created. On Android, a QR code links the phone.' }
        ])
      },
      {
        title: 'How does the agent run on the device?',
        body: table(['System', 'How it runs'], [
          ['Windows', 'Windows service with automatic start, SYSTEM account'],
          ['Linux', 'systemd service, root account'],
          ['macOS', 'launchd service, root account; remote control needs the Screen Recording and Accessibility permissions'],
          ['Android', 'App (outside the Play Store, installed from an APK file), without terminal, files or scripts']
        ], 'How the agent runs on each system')
      },
      {
        title: 'How does the agent update itself?',
        alt: true,
        body: points([
          { icon: 'i-sync', title: 'Campaigns, in batches', text: 'The instance administrator publishes a version; a campaign offers it to devices in batches.' },
          { icon: 'i-check-circle', title: 'Automatic rollback', text: 'The agent checks the file it receives, tries the new version and goes back to the previous one on its own if it cannot connect to the server.' },
          { icon: 'i-dns', title: 'Server first', text: 'The server is updated before the agents: it refuses an agent newer than itself.' },
          { icon: 'i-download', title: 'Uninstall', text: 'Uninstalling keeps the device identity, so a reinstall needs no new token; an option wipes everything.' }
        ])
      }
    ]
  },

  'bureau-a-distance': {
    path: '/en/features/remote-desktop/',
    crumb: 'Remote desktop',
    title: 'Browser-based remote desktop · PALMI',
    description: 'Remote control of Windows, Linux, macOS and Android devices from the browser, with no inbound port at the customer site and consent set per group.',
    kick: 'Take action',
    h1: 'Remote desktop: take control from the browser.',
    lede: 'With PALMI, a technician takes control of the screen of a Windows, Linux, macOS or Android device from the browser, with nothing to install on their side and no port to open at the customer site. User consent is set per device group, and each session is recorded in the audit log.',
    resume: 'Take control of the screen from the browser, consent per group.',
    body: [
      {
        title: 'Is the user told?',
        body: table(['Group setting', 'What happens'], [
          ['Ask', 'The device user must accept each remote control session; refusal or no answer means no session.'],
          ['Notify', 'The user is told, without having to accept.'],
          ['None', 'No request and no notice: meant for servers and computers without a user.'],
          ['Android', 'The user always accepts screen sharing, at each session.']
        ], 'Consent to remote control') + prose('<p>On Windows, in Ask or Notify mode: if a user signs in during a session started on the sign-in screen, image and input are paused and that mode’s consent applies to them; a refusal or no answer closes the session.</p>')
      },
      {
        title: 'What can you do in a session?',
        alt: true,
        body: points([
          { icon: 'i-screen-share', title: 'One screen or all screens', text: 'Choice of displayed screen, Economy, Balanced or High quality; H.264 video, with an image fallback.' },
          { icon: 'i-policy', title: 'Windows secure desktop', text: 'User Account Control and the lock screen stay visible; Ctrl+Alt+Del is sent on Windows.' },
          { icon: 'i-receipt-long', title: 'Clipboard', text: 'Text copy and paste between the browser and the device, up to 128 KiB.' },
          { icon: 'i-apartment', title: 'Shared session', text: 'Several technicians can follow the same session.' }
        ])
      },
      {
        title: 'On which systems?',
        body: table(['System', 'Remote control'], [
          ['Windows', 'Yes'],
          ['Linux', 'X11 session, or Wayland on GNOME or KDE Plasma; other Wayland desktops are not supported'],
          ['macOS', 'Signed-in session, with the Screen Recording and Accessibility permissions granted to the agent'],
          ['Android', 'Attended support, with the user’s consent at each session']
        ], 'Remote desktop by system')
      },
      {
        title: 'Who can take control, and how is it tracked?',
        alt: true,
        body: points([
          { icon: 'i-vpn-key', title: 'Allowed roles', text: 'Owner, administrator and technician; the read-only role cannot take control.' },
          { icon: 'i-history', title: 'Audit log', text: 'Opening, connected technicians and duration of each session are recorded.' },
          { icon: 'i-policy', title: 'Can be turned off', text: 'An owner or administrator can turn remote control off for the whole organization; open sessions close at once.' }
        ])
      }
    ]
  },

  'terminal-a-distance': {
    path: '/en/features/remote-terminal/',
    crumb: 'Remote terminal',
    title: 'Remote PowerShell, cmd and Bash terminal · PALMI',
    description: 'Remote PowerShell, cmd, sh or Bash terminal on Windows, Linux and macOS, as SYSTEM or as the user, with sessions recorded and replayable.',
    kick: 'Take action',
    h1: 'Remote terminal: PowerShell or shell, without taking control.',
    lede: 'PALMI opens a PowerShell, cmd, sh or Bash terminal on a Windows, Linux or macOS device, right in the console. The execution account is chosen every time, SYSTEM or the signed-in user, and the session content is recorded for replay.',
    resume: 'PowerShell, cmd, sh or Bash in the console, session recorded.',
    body: [
      {
        title: 'With which rights does the terminal open?',
        body: table(['Context', 'Effect'], [
          ['SYSTEM', 'The device’s system account (root on Linux and macOS): full rights.'],
          ['Signed-in user', 'The terminal opens as the person signed in to the device.']
        ], 'Terminal execution contexts') + prose('<p>The context is chosen explicitly, with no default. Shells offered: PowerShell and cmd on Windows, sh and Bash on Linux and macOS. The terminal is not offered on Android.</p>')
      },
      {
        title: 'What is kept from a terminal session?',
        alt: true,
        body: points([
          { icon: 'i-history', title: 'Output and keystrokes recorded', text: 'What is displayed, each key typed and by whom, resizes and process end; a “Session recorded” banner shows it.' },
          { icon: 'i-policy', title: 'Passwords included', text: 'Keystrokes are recorded as typed, even when the terminal hides them: the console says so.' },
          { icon: 'i-vpn-key', title: 'Restricted replay', text: 'Owners and administrators replay sessions (1× to 8× speed, keystroke view); each replay is itself recorded.' },
          { icon: 'i-sync', title: 'On by default, can be turned off', text: 'Kept as long as the audit log (365 days by default, set by the operator).' }
        ])
      },
      {
        title: 'When does a session close?',
        body: points([
          { icon: 'i-check-circle', title: 'Maximum duration and inactivity', text: 'A session closes at its maximum duration, or after a long time without input.' },
          { icon: 'i-vpn-key', title: 'Changed rights', text: 'It also closes, at the latest when its authorization is renewed (a few minutes), if the technician’s rights change: role, organization, or an address no longer on the IP list.' },
          { icon: 'i-apartment', title: 'Together', text: 'A second technician can be invited into the same session; their keystrokes carry their name.' }
        ])
      }
    ]
  },

  'transfert-de-fichiers': {
    path: '/en/features/file-transfer/',
    crumb: 'File transfer',
    title: 'Remote file transfer · PALMI',
    description: 'Browse a device’s folders, upload and download files up to 8 GiB with an end-to-end SHA-256 check, on Windows, Linux and macOS.',
    kick: 'Take action',
    h1: 'File transfer: upload and download without leaving the device page.',
    lede: 'From the page of a Windows, Linux or macOS device, PALMI browses its folders, uploads and downloads files. Each transfer is checked end to end with a SHA-256 hash.',
    resume: 'Browse, upload and download files, hash checked.',
    body: [
      {
        title: 'What can you do in the file browser?',
        body: points([
          { icon: 'i-folder-open', title: 'Browse and search', text: 'Navigate the device’s folders, search, create a folder.' },
          { icon: 'i-download', title: 'Upload and download', text: 'Put a file on the device, get a file from the device, delete.' },
          { icon: 'i-vpn-key', title: 'Service account', text: 'Files are accessed with the agent’s account: SYSTEM on Windows, root on Linux and macOS.' }
        ])
      },
      {
        title: 'What are the limits?',
        alt: true,
        body: table(['Item', 'Value'], [
          ['Maximum transfer size', '8 GiB'],
          ['Integrity check', 'SHA-256 hash checked end to end'],
          ['Entries listed per folder', '5,000 at most'],
          ['Systems', 'Windows, Linux, macOS (not Android)'],
          ['Allowed roles', 'Owner, administrator, technician']
        ], 'File transfer limits')
      }
    ]
  },

  scripts: {
    path: '/en/features/scripts/',
    crumb: 'Scripts',
    title: 'PowerShell and shell scripts across your fleet · PALMI',
    description: 'A per-organization library of PowerShell, cmd, sh and Bash scripts, run on a selection or a group, with output, exit code and duration per device.',
    kick: 'Automate',
    h1: 'Scripts: one command, a whole group, one result per device.',
    lede: 'PALMI runs a PowerShell, cmd, sh or Bash script on a device, a selection or a group, and shows the output, exit code and duration of each device. Scripts are kept in a library that belongs to each organization.',
    resume: 'Script library, output and exit code per device.',
    body: [
      {
        title: 'How does a run work?',
        body: points([
          { icon: 'i-receipt-long', title: 'Organization library', text: 'Scripts are saved once and reused; PowerShell, cmd, sh and Bash.' },
          { icon: 'i-policy', title: 'Confirm before acting', text: 'The execution account (SYSTEM or signed-in user) is required and shown with the number of target devices before launch.' },
          { icon: 'i-vpn-key', title: 'Parameters and secret parameters', text: 'Script parameters are passed as environment variables; a parameter can be declared secret.' },
          { icon: 'i-check-circle', title: 'Result per device', text: 'Output, exit code and duration; “timed out” and “offline” states when a device does not answer.' }
        ])
      },
      {
        title: 'Does the agent embed a script engine?',
        alt: true,
        body: prose('<p>No. The agent starts the system’s own interpreter (PowerShell, cmd, sh, Bash): PALMI adds no scripting language to the agent. Scripts are not offered on Android.</p><p>To run a script on a schedule, see <a href="/en/features/scheduled-tasks/">scheduled tasks</a>; for an interactive session, the <a href="/en/features/remote-terminal/">remote terminal</a>.</p>')
      }
    ]
  },

  'taches-planifiees': {
    path: '/en/features/scheduled-tasks/',
    crumb: 'Scheduled tasks',
    title: 'Scheduled tasks: recurring scripts across your fleet · PALMI',
    description: 'Run a library script again on a cron schedule and time zone, on a selection or a group, with catch-up for offline devices.',
    kick: 'Automate',
    h1: 'Scheduled tasks: the same script, at regular intervals.',
    lede: 'A PALMI scheduled task runs a library script again on a cron schedule, in the chosen time zone, on a selection of devices or a group. A device that is offline at run time gets the script when it comes back, within the chosen catch-up delay.',
    resume: 'Scripts run on a cron schedule, catch-up for offline devices.',
    body: [
      {
        title: 'How is a scheduled task defined?',
        body: table(['Setting', 'Detail'], [
          ['Script', 'A script from the organization’s library'],
          ['Target devices', 'A selection of devices, or a group evaluated at each run: a device added to the group is served at the next run'],
          ['Schedule', 'Cron expression (minute, hour, day, month, day of week), at most one run every 5 minutes'],
          ['Time zone', 'Hours of the task’s time zone, daylight saving changes included'],
          ['Catch-up', 'A device that is off or asleep at run time gets the script if it comes back within this delay'],
          ['Maintenance window', 'Optional: runs respect the allowed time slots']
        ], 'Settings of a scheduled task')
      },
      {
        title: 'What becomes of each run?',
        alt: true,
        body: prose('<p>Each run is an ordinary execution: output, exit code and duration per device, and a trace in the <a href="/en/features/audit-log/">audit log</a>.</p>')
      }
    ]
  },

  'deploiement-logiciels': {
    path: '/en/features/software-deployment/',
    crumb: 'Software deployment',
    title: 'MSI, EXE, winget, .deb and .rpm software deployment · PALMI',
    description: 'Deploy MSI, silent EXE, winget, .deb and .rpm packages to Windows and Linux devices, within your maintenance windows, tracked device by device.',
    kick: 'Deploy',
    h1: 'Software deployment: publish a package, track every device.',
    lede: 'PALMI installs software on a set of Windows or Linux devices and tracks the result device by device. MSI, silent EXE, winget, .deb and .rpm packages are supported, and a deployment can wait for a maintenance window.',
    resume: 'MSI, EXE, winget, .deb and .rpm, tracked device by device.',
    body: [
      {
        title: 'Which package types?',
        body: table(['Type', 'System', 'Installation'], [
          ['MSI', 'Windows', '.msi file uploaded to the server, installed without UI (msiexec /qn, no restart)'],
          ['Silent EXE', 'Windows', '.exe file uploaded to the server, run with its silent arguments'],
          ['winget', 'Windows', 'Downloaded by the device from the winget source, by exact identifier'],
          ['.deb', 'Debian, Ubuntu', 'File uploaded to the server, installed by apt-get non-interactively'],
          ['.rpm', 'Rocky Linux, AlmaLinux, Fedora', 'File uploaded to the server, installed by dnf non-interactively']
        ], 'Supported package types') + prose('<p>Default success codes: 0, and 3010 (restart required). macOS packages are not offered by the console.</p>')
      },
      {
        title: 'How do you track a deployment?',
        alt: true,
        body: points([
          { icon: 'i-check-circle', title: 'Device by device', text: 'Each device has its state: pending, running, succeeded, succeeded with restart required, failed, offline, cancelled or not applicable.' },
          { icon: 'i-sync', title: 'Retry failures', text: 'Devices to retry are run again without redoing the successes.' },
          { icon: 'i-policy', title: 'Within a maintenance window', text: 'A deployment attached to a window starts only within its time slots.' },
          { icon: 'i-vpn-key', title: 'Allowed roles', text: 'Owner, administrator and technician.' }
        ])
      }
    ]
  },

  'correctifs-windows': {
    path: '/en/features/windows-updates/',
    crumb: 'Windows updates',
    title: 'Remote Windows Update patching · PALMI',
    description: 'List the pending Windows updates of each computer (KB, classification, size), install them now or at the time you choose, with no forced restart.',
    kick: 'Patch',
    h1: 'Windows updates: see what is missing, install when you choose.',
    lede: 'PALMI lists the pending Windows updates of each computer, with their KB number, classification and size, then installs them now or at the time you choose. Installation is tracked like a deployment, and the device does not restart on its own.',
    resume: 'Pending updates per computer, installed now or scheduled.',
    body: [
      {
        title: 'How do you install updates?',
        body: points([
          { icon: 'i-sync', title: 'Refresh the list', text: 'The agent queries Windows Update on the computer; the search can take up to 5 minutes.' },
          { icon: 'i-check-circle', title: 'Choose the updates', text: 'Select by KB number, classification and size.' },
          { icon: 'i-system-update-alt', title: 'Install now or later', text: 'Immediate or scheduled installation, within a maintenance window if needed.' },
          { icon: 'i-policy', title: 'No forced restart', text: 'Some updates need a restart: the console says so, the device does not restart on its own.' }
        ])
      },
      {
        title: 'On which systems?',
        alt: true,
        body: prose('<p>Windows only. On Linux, updates go through <a href="/en/features/software-deployment/">.deb or .rpm packages</a> or through <a href="/en/features/scripts/">scripts</a>.</p>')
      }
    ]
  },

  'fenetres-de-maintenance': {
    path: '/en/features/maintenance-windows/',
    crumb: 'Maintenance windows',
    title: 'Maintenance windows for deployments and tasks · PALMI',
    description: 'Set the time slots (days, time, duration, time zone) in which deployments, updates and scheduled tasks are allowed to start.',
    kick: 'Plan',
    h1: 'Maintenance windows: act when the customer planned for it.',
    lede: 'A PALMI maintenance window is a recurring time slot in which the deployments and scheduled tasks attached to it are allowed to start. It is set by days of the week, opening time, duration and time zone.',
    resume: 'Time slots in which deployments and tasks start.',
    body: [
      {
        title: 'How is a window defined?',
        body: table(['Setting', 'Detail'], [
          ['Days', 'One or more days of the week'],
          ['Opening time', 'The time at which the window opens'],
          ['Duration', 'From 1 to 1,440 minutes'],
          ['Time zone', 'Required: the window follows the customer’s local time']
        ], 'Settings of a maintenance window')
      },
      {
        title: 'What does it apply to?',
        alt: true,
        body: cards([
          { icon: 'i-rocket-launch', title: 'Software deployments', text: 'An attached deployment starts only within the window.', href: '/en/features/software-deployment/' },
          { icon: 'i-system-update-alt', title: 'Windows updates', text: 'Scheduled update installation follows the same rule.', href: '/en/features/windows-updates/' },
          { icon: 'i-sync', title: 'Scheduled tasks', text: 'The runs of a task respect the chosen window.', href: '/en/features/scheduled-tasks/' }
        ], L)
      }
    ]
  },

  'journaux-windows': {
    path: '/en/features/windows-event-logs/',
    crumb: 'Windows event logs',
    title: 'Remote Event Viewer for Windows event logs · PALMI',
    description: 'A Remote Event Viewer in your browser: read a computer’s Windows event logs from PALMI, with filters and export. The built-in Windows tools are covered too.',
    kick: 'Keep a trail',
    h1: 'Windows event logs: the Event Viewer, without taking control.',
    lede: 'PALMI reads a computer’s Windows event logs from the console, without opening an interactive session. It is a Remote Event Viewer in your browser. The computer must be running Windows and be online.',
    resume: 'The Event Viewer of your computers, read from the console.',
    body: [
      {
        title: 'Which logs can you read?',
        body: table(['Log', 'Who can read it'], [
          ['Application, System, Setup', 'Owner, administrator, technician and read-only'],
          ['Another channel, typed by name (for example Microsoft-Windows-PowerShell/Operational)', 'Owner, administrator, technician and read-only'],
          ['Security and ForwardedEvents (forwarded events)', 'Owner and administrator only']
        ], 'Windows logs readable from the console') + prose('<p>An organization can also turn event log reading off for all its members.</p>')
      },
      {
        title: 'How do you find an event?',
        body: table(['Filter', 'What you choose'], [
          ['Level', 'Critical, Error, Warning, Information or Verbose; one or several'],
          ['Source', 'The program that wrote the event, for example Service Control Manager'],
          ['Event ID', 'The number of the event, for example 7036'],
          ['Dates', 'From a date, to a date'],
          ['Shortcut', 'Errors and critical events of the last 24 hours']
        ], 'Event log filters') + prose('<p>One search takes up to 20 sources and event IDs in total. Events are listed from newest to oldest, up to 50 per page. You then move on to older ones. Click an event to see its message and its original XML.</p>')
      },
      {
        title: 'How are the logs read?',
        body: points([
          { icon: 'i-sync', title: 'On demand', text: 'The agent installed on the computer reads the events when you look at them. The server does not store them.' },
          { icon: 'i-computer', title: 'Through the agent', text: 'The agent opens the connection to the server itself. You do not type a Windows password.' },
          { icon: 'i-download', title: 'CSV or JSON export', text: 'The export uses your filters, beyond the page on screen, up to 10,000 events. An export that is too large or too long is refused: narrow the filters.' }
        ])
      },
      {
        title: 'What does the audit log keep?',
        body: table(['Action', 'Written to the audit log'], [
          ['Reading Security or ForwardedEvents', 'Yes: successful, failed or refused reads'],
          ['Exporting a log', 'Yes: successful or failed exports'],
          ['Reading any other log on screen', 'No']
        ], 'What is recorded about event logs') + prose(`<p>The ${a('/en/features/audit-log/', 'audit log')} is reserved for the organization’s owner and administrators.</p>`)
      },
      {
        title: 'What are the limits?',
        body: points([
          { icon: 'i-sync', title: 'Online computers', text: 'If the computer is off or disconnected, its logs cannot be read.' },
          { icon: 'i-computer', title: 'Windows only', text: 'The feature does not exist for Linux, macOS or Android.' },
          { icon: 'i-policy', title: 'No collection, no alerts', text: 'PALMI does not gather the logs of your computers and does not warn you when an event occurs.' }
        ])
      },
      {
        title: 'What about the Windows tools?',
        body: prose(`<p>Windows can read the logs of another computer, at no extra cost. On a local network or a domain, this works very well.</p>
<ul>
<li><strong>Event Viewer</strong>: the ${a('https://learn.microsoft.com/en-us/host-integration-server/core/how-to-select-computers-in-event-viewer1', '“Connect to another computer”')} command.</li>
<li><strong>wevtutil</strong>, on the command line: ${a('https://learn.microsoft.com/en-us/windows-server/administration/windows-commands/wevtutil', 'the <code>/r</code> option')} names the remote computer.</li>
<li><strong>PowerShell</strong>: ${a('https://learn.microsoft.com/en-us/powershell/module/microsoft.powershell.diagnostics/get-winevent', '<code>Get-WinEvent -ComputerName</code>')}, one computer at a time.</li>
</ul>
<p>What you need:</p>
<ul>
<li>your computer must reach the other one over the network;</li>
<li>on the remote computer, the firewall must allow ${a('https://learn.microsoft.com/en-us/windows/win32/wes/accessing-remote-computers', '“Remote Event Log Management”')};</li>
<li>the account you use must have rights on that computer;</li>
<li>for the Security log, it needs ${a('https://learn.microsoft.com/en-us/windows/win32/eventlog/event-logging-security', 'the right to manage auditing and the security log')}.</li>
</ul>`)
      }
    ]
  },

  'journal-d-audit': {
    path: '/en/features/audit-log/',
    crumb: 'Audit log',
    title: 'Audit log: who did what, on which device · PALMI',
    description: 'Append-only audit log per organization: each action, success or failure, with its author, target and date. Filters and configurable retention.',
    kick: 'Keep a trail',
    h1: 'Audit log: who did what, on which device, and when.',
    lede: 'PALMI writes each action to an audit log that belongs to the organization: its author, target, result and date, failures as well as successes. The entry is written in the same transaction as the action, and the log is append-only.',
    resume: 'Each action, success or failure, with author, target and date.',
    body: [
      {
        title: 'What makes this log reliable?',
        body: points([
          { icon: 'i-history', title: 'Same transaction as the action', text: 'An action without a trace is not committed: the audit entry is written with it.' },
          { icon: 'i-policy', title: 'Append-only', text: 'A database trigger refuses any change or deletion; only retention purging removes old entries.' },
          { icon: 'i-apartment', title: 'Two logs', text: 'One log per organization, and an instance log for the operator’s actions.' },
          { icon: 'i-check-circle', title: 'Successes and failures', text: 'A refused sign-in or a forbidden action is recorded just like a successful one.' }
        ])
      },
      {
        title: 'How do you read it?',
        alt: true,
        body: table(['Item', 'Detail'], [
          ['Filters', 'Action family, actor, target, result, dates; a dedicated filter for AI agents'],
          ['Who reads it', 'Owner and administrator of the organization'],
          ['Linked sessions', 'Recorded terminal sessions can be replayed from the log'],
          ['Viewing', 'Simply viewing something is generally not recorded, for example reading on screen a Windows log other than Security or ForwardedEvents'],
          ['Retention', '365 days by default, set by the operator'],
          ['Export', 'No audit log export at this time']
        ], 'Reading the audit log')
      }
    ]
  },

  'agents-ia': {
    path: '/en/features/ai-agents/',
    crumb: 'AI agents',
    title: 'AI agents and MCP server, under human control · PALMI',
    description: 'Connect an MCP-compatible AI assistant to PALMI: read access to the fleet, scripts proposed then approved by a person in the console. Off by default.',
    kick: 'Automate',
    h1: 'AI agents: the assistant proposes, a person approves.',
    lede: 'PALMI provides an MCP server that lets an AI assistant read an organization’s fleet: devices, inventory, logs, runs, deployments, audit. An AI agent can propose a script, but nothing runs until a person approves it in the console. The feature is off by default.',
    resume: 'An AI assistant reads the fleet and proposes; a person approves.',
    body: [
      {
        title: 'How is access opened?',
        body: points([
          { icon: 'i-dns', title: 'Off by default, twice', text: 'The MCP server is off by default on the operator side, and AI access is off by default in each organization.' },
          { icon: 'i-vpn-key', title: 'OAuth sign-in with consent', text: 'The MCP client (for example Claude Code, claude.ai or ChatGPT) connects with OAuth 2.1 after a consent screen.' },
          { icon: 'i-apartment', title: 'Limited to the active organization', text: 'The AI agent’s requests only cover the chosen organization.' }
        ])
      },
      {
        title: 'What can an AI agent do?',
        alt: true,
        body: table(['Action', 'Control'], [
          ['Read the fleet', 'Devices, inventory, software, updates, logs, scripts, runs, deployments, windows, packages, audit'],
          ['Propose a script', 'Nothing runs without human approval in the console; a proposal expires after 15 minutes; approving needs a recent sign-in or a one-time code'],
          ['Visual troubleshooting', 'Session of 5 to 30 minutes, watched live, stopped at once; a person must accept it in the console before it starts; no Ctrl+Alt+Del or clipboard'],
          ['Traceability', 'AI agent actions can be filtered in the audit log']
        ], 'What an AI agent can do')
      },
      {
        title: 'Does it cost extra?',
        body: prose(`<p><strong>${MENTION_MCP.en.inclus}</strong> ${MENTION_MCP.en.fournisseur} <a href="/en/pricing/">See pricing</a>.</p>`)
      }
    ]
  },

  msp: {
    menu: 'MSPs',
    path: '/en/msp/',
    crumb: 'IT providers and MSPs',
    title: 'PALMI for IT providers and MSPs · Isolated organizations',
    description: 'With PALMI, an MSP manages all its customers’ fleets from one console: one isolated organization per customer, four roles, audit and settings per organization.',
    kick: 'IT providers and MSPs',
    h1: 'Many customers, one console.',
    lede: 'With PALMI, an IT provider or MSP manages all its customers’ fleets from one console: one isolated organization per customer, with its members, roles, settings and audit log. Isolation between organizations is checked by a test on every continuous integration run.',
    resume: 'One isolated organization per customer, roles and audit per organization.',
    ctas: [{ href: lienInstallation(L), text: 'Install PALMI', primary: true }, { href: '/en/security/', text: 'See security' }],
    body: [
      {
        title: 'How are customers kept apart?',
        body: points([
          { icon: 'i-apartment', title: 'One organization per customer', text: 'Devices, groups, scripts, packages, logs and audit belong to an organization; an organization never sees its neighbor.' },
          { icon: 'i-policy', title: 'Filtering in the data access layer', text: 'Each request carries an organization, and the filter applies next to the database, not only in the interface.' },
          { icon: 'i-check-circle', title: 'Tested on every integration', text: 'An isolation test creates two organizations and one resource of each type: any cross read or write must fail. A table missing from the test makes it fail.' }
        ])
      },
      {
        title: 'Who can do what in an organization?',
        alt: true,
        body: table(['Role', 'Rights'], [
          ['Owner', 'Everything, billing included'],
          ['Administrator', 'Everything except billing: members, audit, IP list, Security log, settings'],
          ['Technician', 'See the fleet, terminal, remote desktop, files, scripts, packages, updates, logs (except Security), enrollment tokens'],
          ['Read-only', 'See devices and read logs (except Security)']
        ], 'Roles in an organization') + prose('<p>Members are invited by email (invitation valid for 7 days); there is no open sign-up. One account can belong to several organizations, with a role in each.</p>')
      },
      {
        title: 'What do you set customer by customer?',
        body: cards([
          { icon: 'i-policy', title: 'Features', text: 'Turn off remote control, terminal, scripts, files, packages and updates, or logs for a whole organization.' },
          { icon: 'i-vpn-key', title: 'IP list', text: 'The console and its API answer only the addresses listed for the organization.' },
          { icon: 'i-history', title: 'Terminal recording', text: 'On by default, can be turned off per organization.' },
          { icon: 'i-screen-share', title: 'Consent', text: 'Ask, notify or nothing, per device group.' },
          { icon: 'i-download', title: 'Android download page', text: 'One permanent link per organization, password-protected if needed.' },
          { icon: 'i-policy', title: 'AI agent access', text: 'Off by default, opened organization by organization.' }
        ], L)
      },
      {
        title: 'How do you start a new customer?',
        alt: true,
        body: prose('<p>The instance administrator creates the organization and invites its members; an enrollment token and an install command are then enough for each device, with no network setup at the customer site. See <a href="/en/features/agent/">the agent and enrollment</a>.</p>')
      }
    ]
  },

  securite: {
    path: '/en/security/',
    crumb: 'Security',
    title: 'PALMI security: outbound connection, pinned TLS, audit',
    description: 'How PALMI protects your fleet: connection opened by the agent, pinned TLS 1.3, two-factor authentication, IP list, append-only audit log, open code.',
    kick: 'Security',
    h1: 'An agent that runs as SYSTEM should be readable.',
    lede: 'The PALMI agent opens an encrypted connection to your server by itself: no port is opened at the customer site. It accepts only the certificate pinned at install time, every action goes through an authenticated account and leaves a trace in the audit log, and the agent’s code is public.',
    resume: 'Outbound connection, pinned TLS, two-factor authentication, audit.',
    body: [
      {
        title: 'How does the agent connect to the server?',
        body: table(['Mechanism', 'What PALMI does'], [
          ['Connection direction', 'The agent opens an outbound connection to the server (usually on port 443); it opens no listening port on the device'],
          ['Encryption', 'TLS 1.3'],
          ['Server check', 'The agent accepts only the certificate whose SHA-256 fingerprint was pinned at install time, without asking any certificate authority; a proxy that reissues certificates makes the connection fail'],
          ['Agent identity', 'Ed25519 signature authentication with replay protection; the private key never leaves the device'],
          ['Enrollment token', 'Shown only once, stored as a hash, never passed as a command argument']
        ], 'Connection between the agent and the server') + prose('<p>The desktop and terminal relay adds no end-to-end encryption between the browser and the agent: each leg is encrypted, and the server relays.</p>')
      },
      {
        title: 'How is console access protected?',
        alt: true,
        body: points([
          { icon: 'i-vpn-key', title: 'Two-factor authentication', text: 'Authenticator app (TOTP) and backup codes.' },
          { icon: 'i-apartment', title: 'Invitation-only accounts', text: 'No open sign-up; password of at least 12 characters, verified address, rate limiting.' },
          { icon: 'i-policy', title: 'IP list per organization', text: 'IPv4 and IPv6, CIDR ranges, optional expiry; each change is logged.' },
          { icon: 'i-check-circle', title: 'Roles', text: 'Four roles per organization, decided in a single place on the server.' }
        ])
      },
      {
        title: 'How are actions tracked?',
        body: cards([
          { icon: 'i-history', title: 'Audit log', text: 'Append-only, written in the same transaction as the action, successes and failures.', href: '/en/features/audit-log/' },
          { icon: 'i-terminal', title: 'Recorded terminal sessions', text: 'Output and keystrokes, replayed only by owners and administrators.', href: '/en/features/remote-terminal/' },
          { icon: 'i-screen-share', title: 'Consent to remote control', text: 'Ask, notify or nothing, set per device group.', href: '/en/features/remote-desktop/' }
        ], L)
      },
      {
        title: 'Are the agent binaries signed?',
        alt: true,
        body: table(['System', 'Status'], [
          ['Windows', 'Authenticode-signed with Azure Artifact Signing, publisher PULSE MyIT, timestamped, since version 0.14; SmartScreen reputation builds up over time'],
          ['macOS', 'Signed with a stable internal certificate, without Developer ID or notarization: Gatekeeper warns on first launch'],
          ['Linux', 'Not signed at this time'],
          ['All', 'The console shows the binary’s SHA-256 hash, to check on the device']
        ], 'Signing of the agent binaries')
      },
      {
        title: 'How do you report a vulnerability?',
        id: 'vulnerabilite',
        body: prose(`<p><strong>Do not open a public issue.</strong> Use ${a(LIENS.signalement, 'GitHub private reporting')} or write to <a href="mailto:${LIENS.courriel}">${LIENS.courriel}</a>. Acknowledgment within 5 business days; the security advisory is published with the fixed version. Only the latest published version receives security fixes. Details: ${a(LIENS.securite, 'security policy')} (in French).</p>`)
      }
    ]
  },

  'open-source': {
    path: '/en/open-source/',
    crumb: 'Open source',
    title: 'PALMI, open-source software under AGPL-3.0, agent included',
    description: 'PALMI is open-source software under the AGPL-3.0 license, agent included: no feature held back, self-hosting without third-party accounts, and what PALMI does not do.',
    kick: 'Open source',
    h1: 'You can read the fleet. And the code.',
    lede: 'PALMI is open-source software published under the GNU AGPL-3.0 license, agent included. The open-source version is the complete version: no feature is held back for a paid offer, and self-hosting needs no third-party account.',
    resume: 'AGPL-3.0, agent included, no feature held back.',
    ctas: [{ href: LIENS.code, text: 'View the source code', primary: true }, { href: '/en/docs/', text: 'Install step by step' }],
    body: [
      {
        title: 'Why open code?',
        body: prose('<p>The agent runs with SYSTEM (or root) rights on each device: it is the most privileged component of the fleet. Readable code is the only way to answer a customer who asks exactly what the binary installed on their computers does.</p>')
      },
      {
        title: 'What does the license say?',
        alt: true,
        body: table(['Point', 'Answer'], [
          ['License', `GNU Affero General Public License, version 3 only (${a(LIENS.licence, 'AGPL-3.0-only')})`],
          ['Scope', 'Agent, server services, console and this site'],
          ['Reserved features', 'None: no open core, no enterprise edition, no paid feature'],
          ['What is sold', 'The hosted offer by Pulse myIT, and services set out in the order (migration, agent installation, training…), for those who want them'],
          ['Trademarks', 'The PALMI name and logo are not granted by the license'],
          ['Third-party components', `Listed in the ${a(LIENS.notice, 'NOTICE')} file`]
        ], 'PALMI license')
      },
      {
        title: 'What does PALMI not do?',
        body: points([
          { icon: 'i-policy', title: 'No monitoring or alerting', text: 'No ticketing or CMDB either, and no managed backup or antivirus.' },
          { icon: 'i-computer', title: 'No Intel AMT, no iOS agent', text: 'No out-of-band management; iOS and iPadOS are not supported.' },
          { icon: 'i-screen-share', title: 'No desktop app for technicians', text: 'Everything happens in the web console.' },
          { icon: 'i-terminal', title: 'No script engine in the agent', text: 'The agent starts the system’s own interpreter.' }
        ])
      },
      {
        title: 'How do you contribute?',
        alt: true,
        body: prose(`<p>The ${a(LIENS.contribuer, 'contribution guide')} (in French) explains the process: an issue first, tests in every contribution, Conventional Commits messages. Contributions are published under AGPL-3.0. To run the code yourself, follow the <a href="/en/docs/">self-hosting documentation</a>. Vulnerabilities are reported privately: see <a href="/en/security/#vulnerabilite">the Security page</a>.</p>`)
      }
    ]
  },

  hebergement: {
    path: '/en/hosting/',
    crumb: 'Hosting',
    title: 'Hosting PALMI: on your server or hosted for you',
    description: 'Install PALMI on your Linux server with Docker Compose, without third-party accounts, or let Pulse myIT host it: the same open-source software either way.',
    kick: 'Hosting',
    h1: 'On your server, or hosted for you.',
    lede: 'PALMI installs right now on your own Linux server with Docker Compose, without any third-party account. The hosted offer, whose hosting in France by Pulse myIT is planned, is not open yet: a waitlist lets you hear when it opens. It is the same open-source software either way, with the same features.',
    resume: 'Self-hosting with Docker Compose now; the offer hosted by Pulse myIT soon.',
    ctas: [{ href: lienInstallation(L), text: 'Installation guide', primary: true }, { href: '#offre-hebergee', text: 'Hosted offer' }],
    body: [
      {
        title: 'What do you need to host PALMI yourself?',
        id: 'auto-hebergement',
        body: table(['Item', 'Requirement'], [
          ['Server', 'Linux, amd64 or arm64; 2 vCPUs and 4 GB of memory for about a hundred agents'],
          ['Software', 'Docker Engine 27 or later, Docker Compose v2'],
          ['Network', 'Only inbound ports 80 and 443; two DNS names, for the console and for the agents'],
          ['Certificates', 'Obtained automatically (ACME)'],
          ['Email', 'Optional SMTP server'],
          ['Services', 'PostgreSQL, the PALMI server, the console and the Caddy proxy, run by Docker Compose'],
          ['Images', 'Published for amd64 on a public registry, with no account; on an arm64 server, built on site']
        ], 'Self-hosting requirements') + prose(`<p>Installation is done on the command line, with no secret passed as an argument; backup and restore are documented. See the ${a('/en/docs/', 'step-by-step self-hosting documentation')}, and the ${a(LIENS.installationDepot, 'installation and operations guide')} of the repository (in French) for the detail.</p>`)
      },
      {
        title: 'How do you get the agent?',
        id: 'agent',
        alt: true,
        body: prose(`<p>Devices get the agent from the console: at enrollment, it offers the file and install command for the chosen system, from the versions the instance administrator has published there. For a self-hosted instance, the binaries of each version (since 0.16.0) are published openly, with no account, with their SHA-256 fingerprints, on Pulse myIT’s delivery platform; the administrator then publishes them in their console. Their address is in the ${a(lienInstallation(L), 'installation guide')}, or on request at <a href="mailto:${LIENS.courriel}">${LIENS.courriel}</a>. See <a href="/en/features/agent/">the agent and enrollment</a>.</p>`)
      },
      {
        title: 'What will the hosted offer include?',
        id: 'offre-hebergee',
        body: table(['Point', 'Offer hosted by Pulse myIT'], [
          ['Software', 'The same open-source software, with the same features'],
          ['Service', 'Hosting and updates; migration, agent installation, training and specific assistance only if the order includes them'],
          ['Hosting', 'Hosting in France is planned; the provider and data scope will be confirmed before launch.'],
          ['Availability', `Not open yet: waitlist; planned pricing from ${eur(T.cloud.mensuel, L)} per device per month excluding VAT (<a href="/en/pricing/">Pricing</a>)`],
          ['Ordering', 'On quotation, for business customers; no online sign-up'],
          ['Contract', 'Contract terms and renewal arrangements will be provided before launch'],
          ['Assistance', 'Business days, 9 am to 6 pm, with no guaranteed response time'],
          ['Terms', 'See the <a href="/juridique/cgv.html" hreflang="fr">terms of sale</a> (in French)']
        ], 'Hosted offer') + prose(`<p>Join the waitlist to hear when it opens.</p>
<p class="ctas">${boutonsAttente(L)}</p>`)
      },
      {
        title: 'Can you switch from one to the other?',
        alt: true,
        body: prose('<p>It is the same software on both sides. At the end of a hosted contract, the terms of sale provide for handing over the data that can be exported in the existing formats: the device list as CSV, and Windows event logs as CSV or JSON, device by device. The audit log, terminal recordings and detailed inventory cannot be exported.</p>')
      }
    ]
  },

  tarifs: {
    path: '/en/pricing/',
    crumb: 'Pricing',
    title: 'PALMI pricing: free open source now, SaaS coming soon',
    description: `Self-hosted PALMI is free and unlimited right now. The SaaS, planned from ${eur(T.cloud.mensuel, L)} per device per month excluding VAT, opens via a waitlist.`,
    kick: 'Pricing',
    h1: 'Free on your server now, as SaaS soon.',
    lede: `Self-hosted PALMI, under the AGPL-3.0 license, is available right now: free, unlimited, every feature included. The SaaS, whose hosting in France by Pulse myIT is planned, is not open yet; its planned pricing starts at ${eur(T.cloud.mensuel, L)} per device per month excluding VAT. A waitlist is open.`,
    resume: `Free self-hosted open source now; SaaS planned from ${eur(T.cloud.mensuel, L)} per device per month excluding VAT.`,
    ctas: [{ href: lienInstallation(L), text: 'Self-host PALMI', primary: true }, { href: bouton('listeAttente', L), text: 'Request to join the SaaS waitlist' }],
    body: [
      {
        title: 'What is available now?',
        body: table(['Offer', 'Price excl. VAT', 'Terms'], [
          ['Open source (self-hosted)', 'Free', 'Unlimited, on your server, AGPL-3.0 license, every feature'],
          ['Open-source support', `${T.support.map((n) => eur(n.prix, L)).join(' or ')} per month per instance`, 'For a self-hosted instance (<a href="#support">what each level includes</a>)']
        ], 'Offers available') + prose(`<p>The open-source edition installs without us: see the ${a(lienInstallation(L), 'installation guide')} and the <a href="/en/hosting/">Hosting</a> page.</p>`)
      },
      {
        title: 'What does open-source support include?',
        id: 'support',
        body: prose(`<p>${SUPPORT.en.gratuit}</p>`) + niveauxSupport(L) + prose(`<p>${SUPPORT.en.limites}</p>`) + `\n<p class="vsnote">${SUPPORT.en.note}</p>`
      },
      {
        title: 'Planned pricing at SaaS launch',
        id: 'saas',
        body: table(['Offer', 'Planned price excl. VAT', 'Planned terms'], [
          ['SaaS', `${eur(T.cloud.mensuel, L)} per device per month`, 'From 1 device, no minimum'],
          ['SaaS, annual payment', `${eur(T.cloud.annuel, L)} per device per month`, 'Amount per month, with annual payment'],
          [`SaaS, ${T.cloud.palier.de} to ${T.cloud.palier.a} devices`, `${eur(T.cloud.palier.mensuel, L)} per device per month; ${eur(T.cloud.palier.annuel, L)} with annual payment`, `For each device beyond the ${T.cloud.palier.de - 1}th (progressive); on quotation beyond ${T.cloud.devisAuDela}`]
        ], 'Planned SaaS pricing, prices excluding VAT') + prose('<p>The SaaS is not open yet: these are the prices planned at launch, excluding VAT. Migration, agent installation, training and specific assistance remain on quotation.</p>')
      },
      {
        title: 'What is included?',
        body: points([
          { icon: 'i-apartment', title: 'Unlimited users', text: 'As many technicians as you need, with no per-user cost.' },
          { icon: 'i-check-circle', title: 'Every feature', text: 'No reserved feature, self-hosted or as SaaS.' },
          { icon: 'i-policy', title: 'Unlimited AI agents, your AI over MCP', text: 'Your own AI connects over MCP, at no extra cost.' },
          { icon: 'i-dns', title: 'Hosting in France planned', text: 'The provider and data scope will be confirmed before launch.' }
        ]) + prose(`<p><strong>${MENTION_MCP.en.inclus}</strong> Applies to every offer: self-hosted open source, SaaS and support. ${MENTION_MCP.en.fournisseur} <a href="/en/features/ai-agents/">See the AI agents page</a>.</p>`)
      },
      {
        title: 'How much for my fleet, as SaaS?',
        body: table(['Devices', 'Monthly payment, excl. VAT per month', 'Annual payment, excl. VAT per month'], T.exemples.map((n) => [String(n), eur(mensuelCloud(n), L), eur(mensuelCloud(n, true), L)]), 'Examples of planned monthly prices') + prose(`<p>Calculation: the first ${T.cloud.palier.de - 1} devices at ${eur(T.cloud.mensuel, L)} (${eur(T.cloud.annuel, L)} annually), each further device at ${eur(T.cloud.palier.mensuel, L)} (${eur(T.cloud.palier.annuel, L)} annually).</p>`)
      },
      {
        title: 'How do you hear when it opens?',
        id: 'liste-attente',
        body: prose('<p>Join the waitlist: we will write to you when the SaaS opens.</p>') + formulaireTarifs('listeAttente', L)
      },
      {
        title: 'A question, a quotation?',
        id: 'nous-contacter',
        body: prose('<p>For self-hosted PALMI support or a one-off service, contact us for a quote. Online sign-up is unavailable. The “Support PALMI” annex attached to your support quote sets out what’s included and the terms that apply.</p>') + formulaireTarifs('contact', L)
      }
    ]
  },

  faq: {
    menu: 'FAQ',
    path: '/en/faq/',
    crumb: 'FAQ',
    title: 'Frequently asked questions about PALMI',
    description: 'Is PALMI free, do you need to open a port at the customer site, which systems, is the user told: short answers to frequently asked questions.',
    kick: 'FAQ',
    h1: 'Frequently asked questions about PALMI.',
    lede: 'PALMI is an open-source (AGPL-3.0) console for device management and remote control, built to manage the computers of several customers from one place. Here are short answers to the most frequent questions, with a link to the details.',
    resume: 'Short answers: price, network, systems, consent, security.',
    faq: [
      {
        titre: 'Choosing an RMM',
        questions: [
          { q: 'Which open source RMM for an MSP?', a: '<p>PALMI is an open source RMM (AGPL-3.0, agent included) built for IT providers: one isolated organization per customer, with its members, roles, settings and audit log, all managed from one console. It does no monitoring or alerting and no ticketing: those needs stay with other tools. <a href="/en/msp/">IT providers and MSPs</a>.</p>' },
          { q: 'Is there a self-hosted alternative to TeamViewer?', a: '<p>PALMI runs on your own Linux server (Docker Compose) and takes control of the screen of Windows, Linux, macOS or Android devices from the browser, with nothing to install on the technician side; the user’s consent is set per group. It is not a clone: no desktop app for technicians, no iOS agent, and the desktop relay is not end-to-end encrypted between the browser and the agent. <a href="/en/compare/palmi-vs-teamviewer/">PALMI vs TeamViewer</a>.</p>' },
          { q: 'Is there a French open-source RMM, hosted in France?', a: '<p>PALMI is open-source software (AGPL-3.0) published by Pulse myIT, a company based in Clisson, in Loire-Atlantique, France. When you self-host, the server is yours: it is in France if you put it there. The offer hosted by Pulse myIT, whose hosting in France is planned, is not open yet; a waiting list lets you be told when it is. <a href="/en/hosting/">Hosting</a>.</p>' }
        ]
      },
      {
        titre: 'The product',
        questions: [
          { q: 'What is PALMI?', a: '<p>PALMI is an open-source web console for device management and remote control: remote desktop and terminal, scripts, software deployment, Windows updates and event logs, audit log. An agent installed on each device connects it to the server. <a href="/en/features/">All features</a>.</p>' },
          { q: 'Is PALMI an RMM?', a: `<p>Yes: PALMI is an open source RMM (AGPL-3.0), a web console for device management and remote control of workstations and servers, for IT providers (MSPs) and IT departments. It does not cover ticketing or monitoring and alerting. ${a('/en/features/', 'Features')}.</p>` },
          { q: 'How do you install PALMI?', a: `<p>On a Linux server with Docker: the install.sh script pulls the public images, starts the stack and creates the first administrator. You need two DNS names and ports 80 and 443 open. Then an agent is installed on each Windows, Linux, macOS or Android device with an enrollment token. ${a(lienInstallation(L), 'Step-by-step installation')}.</p>` },
          { q: 'Is PALMI free?', a: `<p>The software is open source, under AGPL-3.0, and can be self-hosted for free, with no limit, no paid feature and no third-party account. The SaaS, whose hosting in France by Pulse myIT is planned, is not open yet: its planned pricing starts at ${eur(T.cloud.mensuel, L)} per device per month excluding VAT, with a waitlist. Open-source support and services (migration, installation, training) are paid. <a href="/en/pricing/">Pricing</a>.</p>` },
          { q: 'What does PALMI not do?', a: '<p>No ticketing, no CMDB, no monitoring or alerting, no managed backup or antivirus, no Intel AMT, no desktop app for technicians, no iOS agent. <a href="/en/open-source/">Open source</a>.</p>' },
          { q: 'How many devices?', a: '<p>PALMI is designed for about a hundred agents per instance, and must handle a thousand without a rewrite. A server with 2 vCPUs and 4 GB of memory is enough for about a hundred agents.</p>' }
        ]
      },
      {
        titre: 'Network and systems',
        questions: [
          { q: 'Do you need to open a port at the customer site?', a: '<p>No. The agent opens an outbound connection to the server, usually on port 443, and opens no listening port on the device. <a href="/en/security/">Security</a>.</p>' },
          { q: 'Which systems are supported?', a: '<p>Windows 10 and 11, Windows Server; Debian, Ubuntu, Rocky Linux, AlmaLinux and Fedora; the two latest macOS versions; Android 10 or later for attended support. iOS and iPadOS are not supported. <a href="/en/features/agent/">The agent</a>.</p>' },
          { q: 'Does remote desktop work on Linux?', a: '<p>Yes, in an X11 session, or on Wayland with GNOME or KDE Plasma. <a href="/en/features/remote-desktop/">Remote desktop</a>.</p>' }
        ]
      },
      {
        titre: 'Security and traceability',
        questions: [
          { q: 'Is the user told about remote control?', a: '<p>Depending on the device group setting: they must accept, they are only notified, or nothing (meant for servers and computers without a user). On Android, they always accept. <a href="/en/features/remote-desktop/">Remote desktop</a>.</p>' },
          { q: 'Are actions tracked?', a: '<p>Yes. Each action, successful or refused, is written to the organization’s append-only audit log, and terminal sessions are recorded by default. <a href="/en/features/audit-log/">Audit log</a>.</p>' },
          { q: 'Is traffic encrypted?', a: '<p>Yes: TLS 1.3 between the agent and the server, with a certificate pinned at install time, and an agent identity checked by Ed25519 signature. The desktop and terminal relay does not encrypt end to end between the browser and the agent. <a href="/en/security/">Security</a>.</p>' },
          { q: 'Does the console have two-factor authentication?', a: '<p>Yes: authenticator app (TOTP) and backup codes. Passkeys are not offered yet.</p>' },
          { q: 'Can you restrict console access by IP address?', a: '<p>Yes, with an IP list for each organization (IPv4, IPv6, CIDR ranges). <a href="/en/msp/">IT providers and MSPs</a>.</p>' },
          { q: 'Can you connect an AI assistant?', a: '<p>Yes, through an MCP server that is off by default. The assistant reads the fleet and can propose a script; nothing runs until a person approves it in the console. <a href="/en/features/ai-agents/">AI agents</a>.</p>' }
        ]
      }
    ],
    body: []
  },

  plan: {
    path: '/en/sitemap/',
    crumb: 'Site map',
    title: 'Site map · PALMI',
    description: 'Every page of the PALMI website: features, IT providers and MSPs, security, open source, hosting, frequently asked questions, legal pages.',
    kick: 'Site map',
    h1: 'Site map.',
    lede: 'Every page of the PALMI website, the open-source console for device management and remote control.',
    resume: 'Every page of the site.',
    final: false,
    body: []
  },

  introuvable: {
    path: '/en/',
    crumb: 'Page not found',
    title: 'Page not found · PALMI',
    description: 'This page does not exist or has moved.',
    kick: 'Error 404',
    h1: 'Page not found',
    lede: 'The address does not exist or has changed. These three pages lead to the whole site.',
    resume: '',
    body: []
  }
}
