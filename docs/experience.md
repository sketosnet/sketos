# One household experience

[Project overview](../README.md) · [Permissions](identity.md) · [Backup drill](storage.md)

**Requirement** · R3. Someone who learns to share a note should already know how to share a calendar. Before anyone changes access or removes data, explain who and what will be affected in everyday language.

## Proposed first run

1. **Find the server.** Show the machine name and a way to verify the intended device locally. Offer a fallback address when network discovery fails. Explain how to establish a trusted connection before asking for credentials.
2. **Create the first account.** Confirm local possession. Explain who can administer the system and how to recover access without email.
3. **Choose a folder.** Preview the disk, available space, ownership and copy behavior. Present indexing and importing as distinct choices, with a plain-language description of each.
4. **Inspect the server.** Confirm that no apps are required. Inspect [Performance](monitoring.md) and compare the device and volume lists in Storage. Show gaps, timestamps and unsupported readings explicitly. Run the Core directory check separately, review activity and invite a member only if desired.
5. **Protect the data.** Choose an independent destination, save recovery material separately and practice restoring a sample. If skipped, leave a visible reminder of what is at risk.

Remote access is a later choice. Setup should reach a useful local home screen without a domain, subscription, catalog account or internet connection when an offline package is available.

## Everyday use and Admin mode

The v0.9 development preview opens Overview for administrators and My account for members. Its app views share one browser address. The following flows describe the planned design.

| Starting point | Destination |
| --- | --- |
| Ordinary sign-in | Apps shows a simple grid of permitted apps for everyone. Select an icon to open it. All apps returns to the grid. |
| Account control | My account shows the current identity, group memberships, Appearance, password and session controls, and Sign out. |
| Manage the server | An administrator explicitly enters Admin mode to see Overview and manage the server. Keep the mode visible and offer Return to apps. Even when no apps work, the administrator can still reach management. |
| Saved favorite | A bookmark or iPhone Home Screen icon opens the selected app. If sign-in is required, return to that app after checking access. If it is unavailable, explain the problem and offer Apps. |

A shortcut identifies an app and carries no credentials or private content. It cannot select an account, grant permissions or turn on Wi-Fi access. An iPhone needs an address it can reach. Keep the server’s current access rules in force regardless of which screen is visible.

## Shared interface rules

[The minimalist design brief](appearance.md) describes the planned layout across Core and all built-in apps. Each person will be able to choose an accent color first, followed by a display density that adjusts both padding and text size.

- Use the same item picker, people picker, permission vocabulary, undo rules and progress view in every first-party app. Show inherited access before and after a change.
- Distinguish saved on this device, saved on the server, included in a backup and successfully restored. Each describes a different event.
- Explain the affected data, consequence and next safe action. Preserve unfinished work through recoverable failures. Reserve destructive confirmations for choices with real consequences.
- Support keyboard operation, visible focus, screen readers, text enlargement, reduced motion and narrow phone screens. Pair color with text. Test actual tasks using these modes.

## Example states

| Situation | Suggested wording | Action |
| --- | --- | --- |
| A removable drive is missing | “Family Pictures is disconnected. Your albums are still here. Reconnect the original drive to open these photos.” | Check drive |
| A backup excludes a volume | “Two folders were skipped. Your last complete backup was Tuesday at 8 PM.” | Review skipped folders |
| A member still has group access | “Bea can still read this note through Household.” | Review group access |
| A concurrent edit arrived | “Another version was saved while you were editing. Both versions are available.” | Compare changes |
| A managed address expires | “Your remote address has expired. Files are still available at home.” | Review connection options |

## Usability check

First ask a new administrator to claim the server, check storage, inspect an empty application inventory and recover settings. For the later household trial, give a first-time user a phone and a second account. Ask them to share a note without its attachment, explain who can still see it, revoke the grant and restore yesterday's copy. Observe which screens require coaching. Repeat on a keyboard and with a screen reader. If restoring the note silently restores its old share, treat it as a privacy defect.
