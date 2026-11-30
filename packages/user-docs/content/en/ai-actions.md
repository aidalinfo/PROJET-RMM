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

## Approve or refuse

- **Approve and run** starts the run, as from **Scripts**. A link then leads to its progress; the agent reads the result on its side.
- **Refuse** closes the request. The reason is optional and sent back to the agent.

If no device is online, approval is impossible: nothing would run and nothing is queued. If some are offline, the console says how many will not receive the order.

## Sign in again to approve

To approve, you must have signed in less than 15 minutes ago: a tab left open is not enough. Otherwise, the console offers **Sign in again to approve**: you sign in with your password and second factor, then come back to the request.

## Enable AI agent actions

Action proposals are disabled by default. An owner or an administrator enables them in **Settings › Security policies**, after AI agent read access. The agent must also have received your consent to propose actions.

Everything is recorded in **Events**: the **AI agents** filter shows every agent call, every proposal with its full script, and every decision.
