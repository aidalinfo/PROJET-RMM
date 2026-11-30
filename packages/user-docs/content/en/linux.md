# Install on Linux

Install the agent on a Linux device from the console: download the `.deb` or `.rpm` package, check its fingerprint, then run the install command.

## Prerequisites

- An enrollment token: see [Before you start](./getting-started.md#create-an-enrollment-token).
- An account that can use `sudo`.
- A supported distribution, with systemd: Debian 12 or 13, Ubuntu 24.04 or 26.04, Rocky Linux 9 or AlmaLinux 9, on x86\_64 (amd64) or aarch64 (arm64).

## Step 1: download the package

In the **Add a device** window, choose the device operating system:

- “Debian, Ubuntu (amd64, .deb)” or “Debian, Ubuntu (arm64, .deb)”;
- “Rocky, AlmaLinux (x86\_64, .rpm)” or “Rocky, AlmaLinux (aarch64, .rpm)”.

Click **Download**: the console saves the package after checking its SHA-256 fingerprint.

## Step 2: check the fingerprint on the device

Copy the package to the device, then in its folder:

```sh rmm-verify=linux file=rmm-agent_1.2.3-1_amd64.deb
sha256sum ./rmm-agent_1.2.3-1_amd64.deb
```

The result must match the fingerprint shown by the console.

## Step 3: install

In a terminal, go to the package’s folder and paste the command shown by the console. It installs the package, asks for the token (what you type is not displayed), then enrolls the device. For Debian or Ubuntu it looks like this:

```sh rmm-install=debian-amd64 file=rmm-agent_1.2.3-1_amd64.deb
sudo apt-get install -y ./rmm-agent_1.2.3-1_amd64.deb && printf '%s' 'Enrollment token : ' && IFS= read -rs RMM_TOKEN && echo && printf '%s' "$RMM_TOKEN" | sudo rmm-agent install --server-url 'wss://agents.example.com/agent' --pin '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef' --enrollment-token-file -; unset RMM_TOKEN
```

For Rocky Linux or AlmaLinux, `dnf` installs the package:

```sh rmm-install=rhel-x86_64 file=rmm-agent-1.2.3-1.x86_64.rpm
sudo dnf install -y ./rmm-agent-1.2.3-1.x86_64.rpm && printf '%s' 'Enrollment token : ' && IFS= read -rs RMM_TOKEN && echo && printf '%s' "$RMM_TOKEN" | sudo rmm-agent install --server-url 'wss://agents.example.com/agent' --pin '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef' --enrollment-token-file -; unset RMM_TOKEN
```

> [!NOTE]
> Always copy the command from the console: it contains your server’s real address and fingerprint. The examples above cannot be used as is.

The package installs the agent and its systemd service; the `rmm-agent install` command records the server address and the token, then enables and starts the service.

## Step 4: check

The device appears in **Devices** within a few seconds. On the device:

```sh
systemctl status rmm-agent
journalctl -u rmm-agent -f
```
