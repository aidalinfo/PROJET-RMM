# Approve an AI agent action

An AI agent connected to the console (Claude, ChatGPT…) can propose to run a script on devices. Nothing runs until you approve it on this screen.

## Where the request comes from

The agent gives you a link to **AI agent actions**. The same request shows up in the menu, with the number of requests awaiting your approval in the active organization. If the link points to another organization you are a member of, the console switches to it and says so.

Only the person the agent acts for can approve or refuse their request. Other members can see it, without deciding it. Each request is read and decided on its own page: there is no bulk approval.

The request expires 15 minutes after it was proposed. The remaining time is shown at the top of the screen.

## Read the screen before approving

Read everything, in this order:

1. **The execution context**, at the top: `SYSTEM` has full rights on the device (root on Linux and macOS); the logged-on user only has the rights of their session.
2. **The full script**, numbered line by line. This is exactly what will run. Your browser recomputes its SHA-256 fingerprint: a mismatch is shown in red. Invisible characters are made visible and flagged.
3. **The devices**, with their system and status. Beyond 20, the list expands.
4. **The shell and the timeout**.
5. **The justification**, framed and labelled as written by the agent.

> [!WARNING]
> The justification is the agent's text, not a check. An agent can be wrong, or may have been manipulated by an instruction hidden in a log or an output it read. Rely on the script, the context and the devices.

If the request names a library script, the text shown is a frozen copy taken when it was proposed: later changes to the library do not change what will run.

The script’s **parameters** (environment variables it reads) are frozen too and shown below the script, with their values: check them as carefully as the script. An AI agent never passes a secret value: a script that declares a secret parameter (Wi-Fi key, token) is run from the console.

## Approve or refuse

- **Approve and run** starts the run, as from **Scripts**. A link then leads to its progress; the agent reads the result on its side.
- **Refuse** closes the request. The reason is optional and sent back to the agent.

If no device is online, approval is impossible: nothing would run and nothing is queued. If some are offline, the console says how many will not receive the order.

## Confirm your identity to approve

To approve, you must have signed in less than 15 minutes ago: a tab left open is not enough. Otherwise:

- **two-factor authentication on**: the console asks for the 6-digit code from your authenticator app, then approves the request, without signing in again. Your confirmation lasts 15 minutes. After 5 wrong codes, you are signed out;
- **without two-factor authentication**: the console offers **Sign in again to approve**: you sign in with your password, then come back to the request. Turn on two-factor authentication in **Settings › Security** to stop having to sign in again.

## Enable AI agent actions

Action proposals are disabled by default. An owner or an administrator enables them in **Settings › Security policies**, after AI agent read access. The agent must also have received your consent to propose actions.

Everything is recorded in **Events**: the **AI agents** filter shows every agent call, every proposal with its full script, and every decision.

## Visual troubleshooting session

An agent can also propose a **visual troubleshooting session** on a device: it will see the screen and use the mouse and keyboard for a bounded time (5 to 30 minutes, 15 by default). The request screen says so plainly, with the device and the duration.

- **Approve and open the session** also requires the remote control permission. Approval is not possible while the device is offline or a desktop session is already open on it: the request then stays pending.
- Depending on the group's consent mode, the device user sees a remote control request on behalf of “AI agent (your address)”. If they refuse, the session closes.
- Once the session is open, the request page shows the viewer: you watch live what the agent does, on the same session. **Stop the agent's session** cuts it at once, from the page or from the list.
- The session also closes at its deadline, when the agent ends it, or if visual troubleshooting is disabled for the organization.

> [!WARNING]
> Everything the agent types is logged in clear in **Events**. If a password is needed, type it yourself in the viewer: the agent must never type it.

The agent can neither send Ctrl+Alt+Del nor use the clipboard. Each screenshot given to the agent is logged by its fingerprint (the image is not kept), each click and keystroke with its coordinates or text.

Visual troubleshooting is enabled in **Settings › Security policies**, after action proposals.
