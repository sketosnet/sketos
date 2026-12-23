# ADR 0010 · Opt-in HTTP for the development LAN preview

**Status and date** · Accepted for the current development session, 2026-12-19.
The owner explicitly deferred certificate work and requested LAN controls in
Admin → Network. This temporarily supersedes ADR 0009's trusted-TLS prerequisite
for the source development preview only. Packaged-service TLS direction remains.

## Context

The owner needs to iterate on the development server and open it from other
household devices without a port suffix. Domain, ACME and Cloudflare integration
are deferred. The installed service on 8787 must remain separate.

## Decision

Use an explicitly enabled, development-only HTTP gateway on port 80, advertised
with Bonjour (`sketos.local` by default). One-time native macOS authorization installs a
root-owned launchd job and script; the gateway runs as the developer user with
an OS-created listening socket, never as root. It forwards to loopback 8788.
No router, public DNS, certificate or machine hostname changes are made.

Admin → Network contains a switch, hostname, copy icon and change-only Save
button. The OS prompt follows the user's action in Sketos. Direct local requests
and authenticated gateway requests from an address owned by the server Mac may
request changes; other devices see disabled controls. Core administrator
permission is also required. macOS handles its own password exclusively.
Subsequent switches/hostname edits change saved configuration without elevation.
The job stays registered at boot, reserves port 80, and denies HTTP requests and
stops discovery while disabled. Code upgrades require renewed native approval.

## Alternatives

Full TLS/ACME now was deferred by the owner. Root HTTP application code and
system-wide firewall redirection are unnecessary. High ports retain their use
for loopback development but do not satisfy the requested LAN address.

## Consequences

HTTP traffic is unencrypted, including sign-in credentials and app content.
This is an opt-in trusted-development-network preview. It does not qualify the
packaged service for authenticated LAN release or establish an HTTPS trust model.
Disable access in Network. The unprivileged loopback workflow remains available.
Implement ADR 0009's certificate, renewal and platform listener work separately.

## Validation and review

Disposable gateway tests cover allowed hosts/origins, framing, body limits and
forwarded identity replacement. Browser tests exercise a real insecure `.local`
origin, common controls, app writes and downloads. Debug/release builds and Core
tests pass. Native authorization is initiated by the owner in the app, never by
a test. Verify actual phone reachability on the household Wi-Fi separately.
