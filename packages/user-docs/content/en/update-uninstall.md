# Update and uninstall

Update the agent across the fleet, uninstall it from a device, and remove the device from the console.

## Update the agent

Updates are started from the console, through campaigns, in **Packages › Agent updates**: the instance administrator publishes the new version, then a campaign offers it to devices in batches. Each agent checks the file it receives, tries the new version and rolls back to the previous one on its own if the new one cannot connect to the server.

To update a Mac by hand, replace the binary then restart the service:

```sh
sudo install -m 0755 ./rmm-agent "/Library/Application Support/rmm-agent/bin/rmm-agent"
sudo launchctl kickstart -k system/fr.aidalinfo.rmm-agent
```

> [!WARNING]
> On macOS, Full Disk Access must be granted again after each update, as long as the agent is not signed: see [Install on macOS](./macos.md#step-4-grant-full-disk-access).

## Uninstall the agent

The `uninstall` command stops and removes the service. By default it **keeps the device identity**: reinstalling towards the same server finds the same machine in the console, without a new token. Add `--purge` to erase everything, identity included.

Windows, in an administrator PowerShell:

```powershell
& 'C:\Program Files\rmm\rmm-agent.exe' uninstall
```

Linux:

```sh
sudo rmm-agent uninstall
```

macOS:

```sh
sudo "/Library/Application Support/rmm-agent/bin/rmm-agent" uninstall
```

On Windows, the running agent file is only deleted at the next restart: the command says so. On Linux you can also remove the package: `sudo apt-get purge rmm-agent` (Debian, Ubuntu) or `sudo dnf remove rmm-agent` (Rocky, AlmaLinux), which also erase the identity.

## Attach the device to another server

The kept identity is tied to the original server: another server rejects it. Uninstall with `--purge`, then install with a token from the new server.

## Remove the device from the console

Uninstalling the agent does not remove the device from the console: it stays there, offline. To remove it, open the device in **Devices**, then the **Delete device** menu. Its inventory is erased; its history (executions, deployments, audit log) remains available.

After an uninstall with `--purge`, the device will have to be enrolled again with a new token: remove the old machine to avoid a duplicate.
