# Before you start

What you need before installing an agent on a device: a role that can enroll devices, an enrollment token, administrator access to the device, and outbound network access to the server.

## What an agent is

The agent is a service installed on each device you manage. It connects to the server on its own and opens **no listening port** on the device: only the device opens an outbound connection to the server.

Once enrolled, the device appears in **Devices**, in the group chosen when the token was created.

## Your role in the console

To install an agent you must be able to create enrollment tokens: the **Owner**, **Administrator** or **Technician** role in the organization. The **Read-only** role does not see the “Add a device” button.

## Supported systems

- **Windows**: Windows 10 and 11, Windows Server, on x64; Windows 11 on ARM64. See [Install on Windows](./windows.md).
- **Linux**: Debian 12 and 13, Ubuntu 24.04 and 26.04 (`.deb` package), Rocky Linux 9 and AlmaLinux 9 (`.rpm` package), on x86\_64 or aarch64. See [Install on Linux](./linux.md).
- **macOS**: the two latest major versions, on Apple Silicon or Intel Macs. See [Install on macOS](./macos.md).
- **Android**: phones and tablets running Android 10 or later, for attended support (remote control with the user’s consent). See [Install on Android](./android.md). iOS and iPadOS are not supported.

On any other system or version the agent may start, but nothing is tested or guaranteed there.

## Create an enrollment token

The token allows a device to join your organization. In the console:

1. Open **Devices**, then **Add a device**.
2. Give the token a label (for example “Paris office rollout”) and choose the **destination group** for the devices.
3. Choose the **Validity** (from 1 hour to 30 days) and the **Number of uses**: one use per device to install.
4. Click **Create token**, then copy it.

> [!WARNING]
> The token is shown only once: the server keeps only its fingerprint. Copy it before closing the window. If you lose it, revoke it in **Devices › Enrollment tokens** and create another one.

The same window then offers the agent download and the install command for the chosen system. The per-system guides describe the next steps.

## The device and the network

- An **administrator** account on the device: an administrator PowerShell prompt on Windows, `sudo` on Linux and macOS.
- **Outbound network access** to the agents address given by the install command (for example `wss://agents.example.com/agent`), usually on port 443. A firewall or proxy that blocks this address prevents enrollment.

## The token is never written in a command

The console commands ask for the token **at the keyboard**, then pass it to the agent on its standard input. It appears neither in the terminal history nor in the device’s process list. Never paste it as a command argument or into a shared script.
