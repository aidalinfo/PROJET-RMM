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
