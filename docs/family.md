# Family files and identities

See [Spaces in Files](spaces.md) for the new default Files view. This page describes the earlier Family browser under Other files and the existing Notes and media apps.

Choose Originals once. Every active account joins the system-managed Everyone Space when sharing is on. Files opens Shared/Family under Originals.
Notes shows Markdown documents inside Shared/Family/Files. The explorer
shows that folder alongside Music, Photos and other shared folders when
they exist. Keep private content out of this tree. With sharing enabled, anyone with
Files access can browse every shared original, even without the specialized
app. Music and Photos folders are read-only in the explorer to preserve
references in those apps. Personal opens the
previous catalog, including private records, grants and resumable imports.
Family sharing defaults to on under Admin → Users & Spaces.
Switch it off to hide the shared Space without removing files. Renaming
Everyone leaves Shared/Family in place. Enable apps separately in Applications.

## Portable storage

The default writer is the service account. An attached SSD and an SMB share
use the same family access checks. Mount the disk before starting the server.
The server needs write access to Originals. No account broker is required.
A direct connection through Finder uses the share's own permissions.
Sketos cannot revoke that access or override the owners displayed by a client.

The app checks Family membership and the app's access policy before opening
the folder. It uses relative paths, refuses symlinks and hard-linked files,
and skips hidden names. Opening or refreshing the folder reads the filesystem.
There are no required per-document SQLite records. The app registry, storage
settings and personal catalog continue to use the Library. Keep media
metadata, playlists, albums and duplicate decisions in the app tables.

The shared web editor and uploads handle files up to 4 MiB.
In portable mode, Files streams larger downloads and supports seeking and
in-browser previews for supported image, audio and video formats. In individual
owner mode, open files over 4 MiB directly on the drive. A folder can list up to 10,000 items.
Stale edits are checked against the current content before writing. External
programs can still race a save. Some SMB servers lack exclusive rename.
On those servers new files use exclusive creation and rename may fail.
Back up Shared/Family separately. A Library backup or household bundle does
not contain these originals. Move a populated Family folder separately before
changing the Originals location. A reset never erases the Family folder.

## Optional Debian system accounts

This mode is for a fresh Core. It does not link existing users by matching
names. Keep the packaged service unprivileged. Use a trusted HTTPS frontend
or a local-only connection. Do not expose server password login over plain
LAN HTTP. The web UI checks for a secure browser context. That check does
not secure an HTTP proxy or replace TLS.

The Debian package includes a disabled socket and a one-request helper.
Install python3-pampy and configure the host family group (GID at least 1000).
Only members with normal user IDs from 1000 through 59999 and Sketos-compatible
names are eligible. Include the intended administrator. Start the root-owned
hearth-accounts.socket and configure HEARTH_SYSTEM_ACCOUNTS=1 on hearth.service
before first enrollment. Use the private setup link and that member’s existing
server password. There is no automatic sudo-to-admin mapping.

The socket is accessible only to root and the dedicated hearth group. Do
not add household users to that service group. The helper uses the hearth
PAM service and exports family and hearth-* memberships. The Core pins UIDs,
keeps its administrator and app settings, and stores no OS password hashes.
Adding a server user requires administrator reauthentication and creates a
non-login account without a home. Manage membership and passwords on Debian.
Removal from family ends Sketos access on sync. Keep a valid administrator
in the group. If the directory fails or an identity changes unexpectedly,
access stops until the host directory is repaired. Account recovery on a
different machine requires explicit re-enrollment. Do not enable this mode
against a previously claimed Core or an existing password-based restore.

## Optional individual file owners

Use a POSIX disk or a dedicated NFS export with matching numeric IDs on all
machines. Keep root squashing, restrict the export to trusted clients and
avoid mapping all users to one account. For AUTH_SYS, a client controls the
IDs it presents. Each client needs its own trusted UID-to-name mapping for
ls -l to show names. Verify with ls -ln first. Do not change the existing SMB
mount or recursively change ownership of an existing library.

Pre-create Shared/Family and Shared/Family/Files with group family and mode 2770. Give Family
traversal to its parents and Sketos the access needed to validate Originals.
Set HEARTH_FAMILY_ROOT on hearth-accounts@.service to the absolute path
of Shared/Family and HEARTH_INDIVIDUAL_OWNERS=1 on hearth.service in system
account mode. The helper drops supplementary groups, sets the family GID
and the authenticated UID, then runs the packaged worker. It has no path
override from the web client. A mismatched folder or identity fails closed.
New shared documents use mode 0660. Edits lock and update the existing inode
to preserve its owner. These writes are not crash-atomic. Use snapshots.
Individual ownership currently covers shared Files and Notes only.

Before rollout use disposable accounts on the intended filesystem. Create
one document per account, verify distinct UIDs and the common GID from both
clients, edit each other's notes, then revoke one membership and verify denial.
The macOS server currently uses portable storage and Sketos accounts.
