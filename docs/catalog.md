# The application catalog

[Project overview](../README.md) · [Built-in apps](apps.md) · [Dependency review](licensing.md)

**Requirement** · R9. Install useful software from inside Sketos with understandable permissions and a consistent way to update, disable, export and uninstall it. Photos, music and video are initial candidates. **Workshop** is a proposed catalog name.

## First milestone

The [development console](preview.md) offers six bundled applications. New households have zero installed. Catalog settings describe the access each view receives. Installation registers a disabled view and enabling opens it to the configured audience. Removal retains records, access policy and shares. Bundled code ships with Core and updates with it.

External packages remain a proposal. Before loading one, test an inert package through registration, disablement, reactivation, interrupted upgrade and removal. Repeat sign-in, settings backup, restart and recovery with the package absent. A catalog entry alone cannot establish isolation.

## What an owner should see

A catalog entry answers four questions before installation. Who publishes it? What will it read or change? What does it need from this machine? What will remain if I remove it?

### Example listing · Photo library

> Organize selected folders into albums. This app can read originals in **Family Pictures** and write thumbnails and albums in its own space. It cannot delete originals or read other folders. Internet access is off. Removing the app keeps originals. You can export captions and albums first.

That promise is only valid if the host can enforce those limits. A missing isolation mechanism blocks installation of a package that depends on it. A separately running process with full access to the same files would defeat the promise.

## Proposed package contract

| Manifest area | Required evidence |
| --- | --- |
| Identity and provenance | Stable package ID, publisher key, version, artifact digest, source, license and verified update channel |
| Compatibility | CPU, OS, minimum platform API, RAM and storage estimates, required isolation, network and acceleration features |
| Authority | Named resources and actions, outbound destinations, service identity, background jobs and reasons for each |
| Lifecycle | Health signal, migration versions, update and rollback limits, revocation behavior and offline startup |
| User data | Original vs derived data, export formats, consistent backup hook, restore verification and removal behavior |
| Interface | Entry point, shared account integration, accessible controls, errors and status reporting |

## Proposed lifecycle

1. **Review.** Check origin, signatures, known revocations, compatibility, license, resource budget and requested permissions. Distinguish reviewed, community and local packages.
2. **Install.** Obtain explicit grants. Stage a verified version in isolation, check health and register it only on success. Do not grant access to the platform's administration session.
3. **Update.** Show changed capabilities before activation. Freeze unattended updates that request broader access. Preserve a compatible recovery point before migration. Check data and health before accepting the new version.
4. **Fail or revoke.** Stop the process and related jobs, revoke its service credentials and withdraw routes. If a schema changed irreversibly, restoring the old executable alone is unsafe. Recover a compatible snapshot in isolation and account for subsequent edits.
5. **Remove.** Explain what will remain. Offer export before removing app-owned state. Deleting household originals is outside uninstall authority.

## First catalog gate

Test a read-only music indexer with one granted folder, an ungranted sibling and a link pointing outside the grant. Confirm it cannot read outside its scope, alter originals or contact an external service. Revoke access mid-scan. Verify no restricted results remain discoverable. Repeat after a failed migration and a restore.

Evaluate native services, isolated packages and containers against this same test. Keep the execution format and publisher governance open. One household should be able to install a vetted app before the project accepts arbitrary third-party submissions.
