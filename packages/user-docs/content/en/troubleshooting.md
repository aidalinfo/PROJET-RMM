# Troubleshooting

What to do when a device does not show up in the console, or when the installation fails.

## The device does not show up in the console

First look at the agent log on the device: it says why the connection fails.

- Windows: `Get-Content C:\ProgramData\rmm\logs\agent.log -Tail 50`
- Linux: `journalctl -u rmm-agent -n 50`
- macOS: `tail -n 50 "/Library/Logs/rmm-agent/agent.log"`

Then check, in this order:

1. **The service is running**: `Get-Service rmm-agent` (Windows), `systemctl status rmm-agent` (Linux), `sudo launchctl print system/fr.aidalinfo.rmm-agent` (macOS).
2. **The network**: the device must reach the agents address of the install command, usually on port 443. A firewall, a proxy or TLS inspection on this traffic prevents the connection.
3. **The group**: the device joins the group chosen when the token was created. Check the group filter in **Devices**.

## The token is rejected

A token is rejected when it has expired, when all its uses are consumed, or when it was revoked. Its state is shown in **Devices › Enrollment tokens**. Create a new token and run the installation again.

A second installation is refused while the agent is already installed on the device: uninstall it first (see [Update and uninstall](./update-uninstall.md#uninstall-the-agent)).

## The server certificate is rejected

The agent checks the server certificate fingerprint given by the install command (`--pin`). If it no longer matches, the agent refuses to connect. Copy the command from the console again; if the error persists, tell the server administrator: the agents certificate may have changed.

## No agent version is offered

The **Add a device** window only offers downloads for versions published by the instance administrator. If there is none for your system, ask them to publish it.

## The install command is not shown

The server does not know its public address for agents or its certificate fingerprint yet. This is a server setting: tell its administrator.

## The antivirus or Windows blocks the agent

The agent is not signed yet, and to an antivirus a remote access tool looks like malware: Windows SmartScreen or the antivirus may block it. First check its fingerprint (see [Install on Windows](./windows.md#step-2-check-the-fingerprint-on-the-device)). If the file matches, unblock it before installing:

```powershell
Unblock-File -Path .\rmm-agent.exe
```

With Microsoft Defender, add these exclusions in an administrator PowerShell, before installing:

```powershell
Add-MpPreference -ExclusionPath 'C:\ProgramData\rmm','C:\Program Files\rmm'
Add-MpPreference -ExclusionProcess 'C:\Program Files\rmm\*'
```

On a managed fleet, set them through GPO or Intune instead. With another antivirus, add the same exclusions (both folders and the processes in the agent folder) in its management console.

## macOS refuses to open the agent

The “Apple could not verify…” message comes from the quarantine set by the browser. The console command removes it; if you run the agent another way, remove it from the one file you checked: `xattr -d com.apple.quarantine ./rmm-agent`. Do not disable Gatekeeper.

## Remote control fails on a Mac

The console shows the cause of the refusal:

- **“Screen Recording” is not granted** (`screen_recording_denied`) or **“Accessibility” is not granted** (`accessibility_denied`): grant the permission to `rmm-agent` on the Mac, then try again (see [Install on macOS](./macos.md#remote-control)).
- **The agent could not start the capture helper** (`helper_launch_failed`): the agent file, or a folder above it, is not accessible to the Mac user’s account. The agent fixes these permissions when it starts: restart it (`sudo launchctl kickstart -k system/fr.aidalinfo.rmm-agent`) and try again. The agent log says what is blocking.
- **The capture helper stopped without answering** (`helper_exited`): check `/Library/Logs/rmm-agent/launchd-stderr.log` and the agent log.

With agent **0.2.0 or earlier**, remote control fails with `helper_exited`, and `launchd-stderr.log` contains `sudo: unable to execute … Permission denied`: the agent folder is closed to the Mac user. Update the agent (the new version fixes the permissions by itself), or, in the meantime, on the Mac:

```sh
sudo chmod 711 "/Library/Application Support/rmm-agent"
sudo chmod 755 "/Library/Application Support/rmm-agent/bin"
```

> [!NOTE]
> This workaround is only for agents 0.2.0 and earlier: it will be removed from this page once every device runs a fixed version. It makes neither the agent configuration nor its identity readable: they stay reserved to root.

## Remote control fails on a Linux device

The console shows the cause of the refusal:

- **Wayland session not supported** (`wayland_session`): under Wayland, remote control works with **GNOME** and **KDE Plasma**, from agent 0.4 on. For another desktop (Sway, Hyprland…), or with an older agent, pick an X11 session at the login screen, or update the agent.
- **The GNOME session is locked** (`session_locked`): GNOME forbids any screen sharing while the session is locked. The user must unlock it; the agent does not do it for them.
- **The Wayland desktop refused access** (`compositor_refused`): on KDE Plasma 5.27 to 6.7, the agent is authorized by the file `/usr/share/applications/rmm-agent-desktop.desktop` from the `rmm-agent` package, which the session picks up a few seconds after installation. If the refusal persists right after the first installation, the user logs out and back in. Check that the file exists; the agent log (`journalctl -u rmm-agent`) gives the details.
- **PipeWire is missing or unreachable** (`pipewire_unavailable`): under Wayland, the screen image goes through PipeWire, normally installed with GNOME and KDE Plasma (packages `pipewire` and `libpipewire-0.3`). Check that it runs in the user’s session: `systemctl --user status pipewire` (as the user).

## The Android download page does not open

- **“This page does not exist or is no longer active”**: the page was disabled, or its link was regenerated. Check the setting in **Settings › Security policies** and send the current link.
- **“Too many attempts”**: 10 wrong passwords within 15 minutes lock the page for a quarter of an hour. Wait, then give the password to the user again.
- **“No version of the app is available yet”**: no Android version is published on the server. Ask the instance administrator to publish it.

## Android blocks the installation or accessibility

The app is installed outside the Play Store: Android asks to allow the file’s source, Play Protect may show a warning, and the accessibility service stays greyed out (“Restricted setting”) until the user chooses **⋮ › Allow restricted settings** on the app’s info page. See [Install on Android](./android.md#step-3-allow-restricted-settings).

## The Android phone stays offline

- **The token is rejected**: see [The token is rejected](#the-token-is-rejected). Create a new token and scan the new enrollment QR code.
- **The app shows “Offline, retrying soon”**: the phone cannot reach the server. Check Wi-Fi or mobile data.
- **The phone drops off with the screen off**: grant the **Background operation** permission in the app (see [Install on Android](./android.md#step-5-grant-the-permissions)).

## Remote control fails on an Android phone

- **The user declined, or did not answer**: the console says so. The request is declined automatically after 30 seconds: the user must be in front of the phone and accept, at every session.
- **The technician sees the screen but cannot act**: the user chose **View only**, paused control, or the accessibility service is off (the request then says “Control unavailable”). Turn it on in the app’s permissions screen.
- **The session stops right away**: the user declined Android’s screen sharing dialog, or Android stopped sharing. Try again and have the user choose **Entire screen**, then **Start**.
