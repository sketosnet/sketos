# Spaces in Sketos

Under Admin → Users & Spaces, choose Manage → Edit Space → Available in.
Spaces created in Photos start with Photos selected. Names are unique
across apps regardless of capitalization or surrounding spaces. Enable
another app on the same Space to reuse it. Removing an app hides that
Space there and preserves membership and tags. App access is managed separately.


Choose My account → Spaces or Admin → Users & Spaces to manage membership even when no apps are enabled.
Family sharing starts on. The system Space is initially called Everyone.
All active accounts belong automatically. An administrator can rename it
or turn Family sharing off in Users & Spaces. Turning it off hides the
Space and pauses shared access. Turning it back on restores the name and
tags without moving originals. Content tagged with another Space remains
visible there. The physical Shared/Family path and the internal ID stay
unchanged. Recovery to a new server starts with sharing off.

Each account starts with a personal Space. Anyone can create a Space.
Managers can edit each Space’s optional description. Members see it under My account.
Managers and administrators can rename and delete ordinary Spaces, including
personal ones. Deletion requires confirmation. It removes access immediately.
Files discards obsolete tags on the next scan. Untagged originals remain on
disk under Unassigned for administrators. Deleting a personal Space prevents
it from returning on restart. To delete a Space used by an app access rule,
change that rule in Applications first. The system Space uses the toggle instead.

Use Spaces next to a file or folder to change its audience. Add the new Space
before removing the old one. The original stays in place. A folder tag includes
everything below it, including future files. Removing one direct tag leaves
all other direct and inherited tags intact. Members who can see an item may
share it with any Space they belong to. Sharing a folder includes its entire
subtree. Shared paths display ancestor folder names.

Files uses the Documents directory under Originals. Add file and New folder
at the top level tag the new item with the selected Space. Inside a folder,
they inherit all its Spaces. Physical names must be unique within a directory
even across Spaces. Other files opens the earlier Family and Personal tools.
Notes and Music still use their existing libraries. [Photos imports](photos-import.md) use the system Space.
There is no automatic migration.

## External changes

Refresh Files after changes on disk. The server scans on list and item operations.
Matching device, inode, type and creation time allow a rename or move to keep
direct tags. Without creation time the match also requires the same path.
Inherited tags always come from the current ancestors. Copies and unmatched
replacements receive new records. An administrator can tag items under
Unassigned and see missing paths there. Missing records are retained.
A disconnected configured drive stops the scan. A missing Documents directory
after indexing must be restored before scanning again.

## Development limits

- Scans are synchronous, limited to 10,000 entries and 63 folder levels.
  Hidden names, symlinks and multiply linked files are skipped. Web transfers
  in Spaces are limited to 4 MiB. Larger originals remain on disk.
- No watcher, scheduled scan or hash matching yet. Filesystem identity may
  change across remounts or be reused on some network storage. Test a
  disposable tree before relying on move detection.
- Keep Documents and the local Library SQLite database backed up together.
  File tags live in SQLite. Core stores the Space directory and memberships.
  Household bundles do not restore file tags. Storage reset and changing Originals are blocked once indexed.
- Direct disk access bypasses Sketos. Use trusted storage. No SMB service,
  filesystem ownership changes or extended attributes are involved.


## Directory upgrade

Core reads legacy groups and app restrictions as Spaces and Space IDs.
New personal Spaces use the capitalized username. Managers can rename a
Space without changing logins, tag IDs or app restrictions. My account lists
memberships only. Admin lists every Space. Membership changes retire existing
app keys for that user. Core writes the new settings layout on startup.
Use a Spaces-aware binary with these settings. Old binaries reject the new fields.
