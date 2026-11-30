# Install on Windows

Install the agent on a Windows device from the console: download the file, check its fingerprint, then run the install command in an administrator PowerShell.

## Prerequisites

- An enrollment token: see [Before you start](./getting-started.md#create-an-enrollment-token).
- An administrator account on the device.
- Windows 10 or 11, or Windows Server, on x64; or Windows 11 on ARM64.

## Step 1: download the agent

In the **Add a device** window, once the token is created, choose the device operating system: “Windows 10/11, Windows Server (x64)” or “Windows 11 (ARM64)”. Click **Download**: the console saves `rmm-agent.exe` after checking its SHA-256 fingerprint.

If no version is offered, the instance administrator has not published the agent for this system yet: ask them to do so.

## Step 2: check the fingerprint on the device

Copy the file to the device, open PowerShell in its folder, then run:

```powershell rmm-verify=windows file=rmm-agent.exe
(Get-FileHash .\rmm-agent.exe -Algorithm SHA256).Hash.ToLower()
```

The result must match the fingerprint shown by the console. If it differs, do not install this file.

## Step 3: install

Open **PowerShell as administrator** (right-click, “Run as administrator”), go to the file’s folder and paste the command shown by the console. It looks like this, with your server’s address and fingerprint:

```powershell rmm-install=windows-x64 file=rmm-agent.exe
$token = Read-Host -Prompt "Enrollment token"; $token | .\rmm-agent.exe install --server-url 'wss://agents.example.com/agent' --pin '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef' --enrollment-token-file -
```

Paste the token when asked, then press Enter. The agent copies itself to `C:\Program Files\rmm`, registers as a Windows service (automatic start) and starts.

> [!NOTE]
> Always copy the command from the console: it contains your server’s real address and fingerprint. The example above cannot be used as is.

## Step 4: check

The device appears in **Devices** within a few seconds, in the token’s group. On the device, the service is named `rmm-agent`:

```powershell
Get-Service rmm-agent
Get-Content C:\ProgramData\rmm\logs\agent.log -Tail 50
```

## Windows warning

The agent is not signed yet: Windows or the antivirus may show an “unknown publisher” warning. Check the fingerprint (step 2) before going further. If the antivirus blocks the file, see [Troubleshooting](./troubleshooting.md).
