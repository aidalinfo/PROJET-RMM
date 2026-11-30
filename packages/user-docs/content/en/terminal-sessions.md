# Recorded terminal sessions

The content of terminal sessions (PowerShell, cmd, shell) opened from the console is recorded: what is displayed, what is typed and by whom. Owners and administrators of the organization can then replay each session.

## What is recorded

For each terminal session, the server keeps:

- **the output**: everything displayed in the terminal;
- **the keystrokes**: every key typed, with the member who typed it when several technicians share the session;
- **window resizes**, and the end of the process.

While recording is on, the terminal window shows the **Recorded session** banner.

> [!WARNING]
> Keystrokes are recorded as typed, **passwords included**: even when the terminal hides what you type, the keys go through the server. Avoid typing a password in a recorded session unless you have to.

Recorded output is capped per session: beyond the cap, the recording is marked **Incomplete** and only keystrokes keep being recorded. If the server is overloaded, part of the content may also be missing; the session itself is never slowed down or cut.

## Who can replay a session

Only the organization’s **owners** and **administrators** replay recordings, in **Events › Terminal sessions**. Every replay is itself recorded in the audit log, with the name of the person who did it.

In the **Events** log, the opening and the end of a recorded terminal session carry a **Replay the session** link.

## Replaying a session

The replay page has two views:

1. **Replay**: the terminal is played back as it was displayed, with play, pause, speed (1× to 8×), back to start and jump to end.
2. **Keystrokes**: the lines typed, one per Enter, with the time and the member. Special keys are shown (`^C`, `⌫`, arrows) but not applied: a corrected line also shows the erased characters.

## How long recordings are kept

Recordings are kept as long as the audit log (server setting `RMM_AUDIT_RETENTION_DAYS`, 365 days by default), then deleted automatically.

## Turning recording off

Recording is on by default. An owner or an administrator can turn it off in **Settings › Security policies**, setting **Record the content of terminal sessions**. The change is recorded in the audit log and applies to sessions opened afterwards: a session already open stays recorded until it ends.

Even when off, the opening, connections and end of each session are still logged.
