# A minimalist interface for Sketos

[Everyday use](experience.md) · [Roadmap](roadmap.md) · [Household identity](identity.md)

**Product direction · 12 December 2026.** Sketos will use one minimalist layout across Core and its built-in apps. Each person can choose an accent color and, in the next step, a display density. The v0.9 development preview still uses the illustrated interface. This document describes planned work.

## Mobile flow whiteboard


| Row | What to check |
| --- | --- |
| 1 · Everyday sign-in | Both roles start at Apps. Open Tasks and check which actions an assignee can take. |
| 2 · My account and appearance | Compare Jamie’s task list before and after choosing Purple and Comfy. Alex’s choices stay unchanged. |
| 3 · My account and security | The left pair ends other sessions. The right pair changes the password and requires a fresh sign-in everywhere. |
| 4 · Save a favorite app | Bookmarks and Home Screen icons can each take either path in the last column. Check the session and app access on every launch. |
| 5 · Share a note | Explain who can read future edits before granting access. Make revocation easy to find. |
| 6 · Admin mode | Compare Alex’s My account with Jamie’s in row 2. Keep the server name, mode and return path visible during management. |
| 7 · Back up the household | Show what the copy includes, what verification checked and whether a separate copy exists. |
| 8 · When an app won’t open | Give a useful next step for an empty picker, lost access, an unreachable server and an expired session. |

On desktop, use the additional width for direct app switching and a list beside its detail view. Preserve the same role boundaries, plain labels and destinations. Keep My account and a route back to Apps reachable on both screen sizes. The whiteboard uses example text and sizes. Let layouts grow when people enlarge text.

## What changes on screen

On a phone, an owner opening Overview should be able to answer three questions at a glance. Which server is this? Who can reach it? Is my household backed up?

| Screen | Design direction |
| --- | --- |
| Overview | Lead with the server name and a labeled online state. Replace the landscape banner and repeated cards with simple rows. Keep the working address, Wi-Fi availability and backup coverage easy to find. Mark a proposed address as a preview and a copy on the same disk as local. |
| Applications | Put each app, who can open it and its primary action on one row. Let people switch directly between their permitted apps. Keep administrative actions separate. |
| Tasks | Lead with the task, person and due date. Give open and completed work different shapes and labels. Move revision details into the item view. |
| Events | Mark occupied days and show the upcoming schedule with readable dates and times. Make it clear when a filter hides appointments. |

Use a system sans-serif font, neutral surfaces, restrained dividers and room for long labels. Keep a recognizable Sketos mark. Use an accent for actions and selection. Always explain warnings, destructive actions, unsaved changes and access consequences in words.

## One layout, personal choices

1. **Build the shared layout and theme support together.** Define shared roles for text, surfaces, dividers, actions, focus, status, spacing and type size before migrating screens. Setup, sign-in, dialogs and empty or error states use the same components.
2. **Ship color choices first.** Start with Green and Purple. Switching accent changes the palette while preserving layout, content and the meaning of status indicators.
3. **Add density immediately afterward.** Comfy increases both padding and type size. Normal is the middle setting. Tight reduces both. Changing density preserves the accent and vice versa.

![The same task list in Green and Purple. Comfy has larger text and more padding, Normal sits between them, and Tight has smaller text and less padding.](images/appearance.svg)

*Illustrative design study. Compare across for color and down for density.*

## Proposed defaults and behavior

Put **Appearance** under **My account** for administrators and members. Start at **Green** and **Normal**. Show named choices, a check beside each current selection and a live sample. Let people cancel or restore defaults. If a save fails, keep the last saved choice and offer a retry.

Store the two choices with the signed-in Sketos account on this server. The same person should see their settings on another device. On sign-out or expiry, return to the shared baseline before showing the next sign-in screen. Keep system setup independent of personal preferences.

Use named values for each preference. Resolve a missing or unknown value to its own default without resetting the other choice. Keep components independent of palette names. For instance, a primary button uses the action color and its contrasting text color in either theme. Green actions can appear beside a healthy status, so pair the status with an icon and a label such as **Online**.

## How to verify the change

- Sign in as Alex with Green and Tight, then Jamie with Purple and Comfy on the same browser. Switch back, reload and try another device. Confirm that each account keeps its own choices and permissions.
- Check all six combinations on desktop and a narrow phone. Use long names, enlarged text, keyboard navigation and touch. Comfy must allow wrapping. Tight must keep controls easy to hit. Make focus, selection and errors distinguishable in both palettes.
- Change one setting while a draft is open. Preserve the text, focus and place in the list. Repeat with a failed save and verify that the message explains which preference is active.
- Ask a first-time owner to locate the reachable address and explain whether the latest backup would survive a disk failure. Ask a member to find an assigned task and tell whether it is complete.
