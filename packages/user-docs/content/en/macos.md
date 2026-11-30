# Install on macOS

Install the agent on a Mac from the console, then grant it Full Disk Access by hand. The agent is signed with an internal certificate, but not by Apple yet: installation is done Mac by Mac.

## Prerequisites

- An enrollment token: see [Before you start](./getting-started.md#create-an-enrollment-token).
- An administrator account on the Mac.
- One of the two latest major versions of macOS, on an Apple Silicon or Intel Mac.

> [!WARNING]
> The macOS agent is signed with an internal certificate, without an Apple Developer ID or notarization. Without a Mac management tool (MDM), each Mac needs a hands-on step: removing the quarantine (the console command does it) and granting permissions by hand (step 4).

## Step 1: download the agent

In the **Add a device** window, choose “macOS, Apple Silicon” or “macOS, Intel”, then click **Download**. The `rmm-agent` file is the same for both: it runs on both kinds of Mac.

## Step 2: check the fingerprint

In Terminal, go to the file’s folder:

```sh rmm-verify=macos file=rmm-agent
shasum -a 256 ./rmm-agent
```

The result must match the fingerprint shown by the console. If it differs, do not install this file.

## Step 3: install

Paste the command shown by the console. It removes the quarantine attribute set by the browser, makes the file executable, asks for the token (what you type is not displayed), then installs the agent. It looks like this:

```sh rmm-install=macos-arm64 file=rmm-agent
xattr -d com.apple.quarantine ./rmm-agent 2>/dev/null; chmod +x ./rmm-agent && printf '%s' 'Enrollment token : ' && IFS= read -rs RMM_TOKEN && echo && printf '%s' "$RMM_TOKEN" | sudo ./rmm-agent install --server-url 'wss://agents.example.com/agent' --pin '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef' --enrollment-token-file -; unset RMM_TOKEN
```

> [!NOTE]
> Always copy the command from the console: it contains your server’s real address and fingerprint. The example above cannot be used as is.

The agent copies itself to `/Library/Application Support/rmm-agent` and starts as a system service. Never disable Gatekeeper to install the agent: removing the quarantine from the one file you checked is enough.

## Step 4: grant Full Disk Access

Without this permission, commands and terminals started from the console get “Operation not permitted” on the folders macOS protects (Documents, Desktop, Downloads…). The device inventory works without it.

1. Open **System Settings › Privacy & Security › Full Disk Access**.
2. Click **+**, then press `⇧⌘G` and enter `/Library/Application Support/rmm-agent/bin/rmm-agent`.
3. Add the file and turn the switch on.

> [!WARNING]
> The agent is signed with a stable internal certificate (since version 0.1.3): this permission is kept across its updates. An older, unsigned agent loses it on each update: remove it and grant it again.

## Step 5: check

The Mac appears in **Devices** within a few seconds. On the Mac:

```sh
sudo launchctl print system/fr.aidalinfo.rmm-agent | head -20
tail -f "/Library/Logs/rmm-agent/agent.log"
```

## Remote control

“Take control” shows and drives the screen of the user signed in on the Mac. You need:

- a session open on the Mac (not just the login window);
- two macOS permissions granted to the file `/Library/Application Support/rmm-agent/bin/rmm-agent`: **Screen & System Audio Recording** (see the screen) and **Accessibility** (keyboard and mouse).

To grant them, on the Mac, as the session user:

1. From the console, click **Take control**. The first attempt fails: the console shows the missing permission, and `rmm-agent` appears in the matching list of **System Settings › Privacy & Security** (macOS may also show a prompt).
2. In that list, turn on the switch for `rmm-agent`.
3. Click **Take control** again in the console.

Each attempt reports only one missing permission: screen recording first, then accessibility on the next attempt. Expect two attempts before the first successful session.

If `rmm-agent` is not in the list, add it by hand: click **+**, press `⇧⌘G`, type `/Library/Application Support/rmm-agent/bin/rmm-agent`, add the file, then turn on its switch.

> [!NOTE]
> The agent is signed with a stable internal certificate: these permissions are kept across its updates. It is not notarized by Apple: Gatekeeper still warns on first open (see step 3).

If remote control still fails, see [Troubleshooting](./troubleshooting.md#remote-control-fails-on-a-mac).

## What is specific to Windows

Event log reading and patch installation are Windows features: they are not offered on Macs. Commands, the terminal, inventory and file transfer work.
