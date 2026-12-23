# Local access, personal domains and managed connections

[Project overview](../README.md) · [Security](security.md) · [Decision 0004](decisions/0004-remote.md) · [Decision 0009](decisions/0009-native-http-https.md)

**Requirements** · R2, R8. A household can use its own DNS, opt into a managed route or stay local. Leaving a service must preserve local accounts, files, exports and recovery. The name **myvault.io** refers to an earlier commercial idea. Domain ownership, availability, branding, price and service terms are unverified.

**Accepted transport direction:** ADR 0009 selects native socket activation on standard HTTP/HTTPS ports, opt-in LAN access and automated owner-controlled TLS (Let's Encrypt DNS-01 preferred for a registered name). Implementation and release qualification remain open.

## Proposed choices

| Mode | What it needs | What the owner must understand |
| --- | --- | --- |
| Home network only | A local route, a verified server identity and a trusted client connection | Discovery may fail across network segments. A local name alone provides no certificate trust. |
| Private remote network | Enrolled devices and a working private route or overlay | Good for household devices. External guests may need a different option. |
| Owner-managed domain | DNS control, a reachable endpoint or outbound tunnel, certificates and renewal | Owners can change providers. DNS changes alone cannot make an unreachable server reachable. |
| Optional managed address | Explicit enrollment, a service-controlled name and agreed relay model | Billing and service availability can affect remote access. Show what the operator can observe. |

**Recommendation.** Start with local access. Evaluate a private route for household devices before offering public links. Avoid automatic router changes. Keep the administration surface local by default even after someone shares a single app.

## Owner-managed setup

1. **Select a hostname.** Ask for a name such as `home.example.org` and identify the provider. Offer manual records and narrowly scoped automation, with Cloudflare as one candidate. A global account key should never be required.
2. **Determine reachability.** Distinguish name resolution, external routing, firewall policy and application health in the UI. Shared carrier address space may preclude inbound IPv4. Consider a private network, reachable IPv6 with explicit firewall rules or an outbound tunnel. Test from outside the home.
3. **Establish trust.** Choose a certificate validation method appropriate to the route. DNS-based validation can prove control without an inbound web listener. Validate renewal, expiry alerts and credential rotation. Public certificate issuance alone says nothing about reachability.
4. **Choose exposure.** List each service, audience and permitted actions. Require strong authentication for remote access. Serve extensions on isolated origins where necessary. Verify anonymous and disallowed requests fail.
5. **Test exit.** Disable the route and revoke its credentials. Verify the external endpoint stops serving data while the local UI and recovery remain usable.

A local discovery name such as `sketos.local` is an example. The design must solve certificate trust and name collisions before promising one-tap browser onboarding. Consider a paired client, a locally trusted issuer or an owner-controlled domain with local resolution. Never train owners to bypass browser warnings.

## Optional commercial service

A subscription could supply a hostname and an outbound route for homes without inbound connectivity. Charge for connectivity and support. Keep local identity, storage and restore independent of service enrollment.

**Before offering it**, decide where TLS terminates and who controls the endpoint keys. A provider that terminates TLS can potentially see content. A pass-through relay can still see connection metadata. Domain control and client trust also matter. Document operator visibility, logging duration, abuse handling, transfer limits and outage behavior before enrollment.

Price the service against video traffic, concurrent connections, support and abuse costs. A household streaming remotely has a different cost profile from one syncing tasks. Treat pricing as an experiment.

**Exit test.** Simulate a service outage and then cancellation. Verify local sign-in, independent export and an owner-managed route. Revoke device enrollment and stop renewal. Prevent hostname reuse from inheriting credentials or shares. Warn before permanent links, passkeys or [Solid identifiers](solid.md) tied to the old origin break.

## Technical references

See [multicast DNS](https://www.rfc-editor.org/info/rfc6762/), [shared address space](https://www.rfc-editor.org/info/rfc6598/), [ACME](https://www.rfc-editor.org/info/rfc8555/), [certificate validation choices](https://letsencrypt.org/docs/challenge-types/) and [Cloudflare Tunnel](https://developers.cloudflare.com/cloudflare-one/networks/connectors/cloudflare-tunnel/) as one example of an outbound connector.


## Current development LAN preview

Open Admin → Network on the server Mac at `http://127.0.0.1:8788/`.
Choose a local hostname (default `hearth`) and enable LAN access. A native
macOS authorization dialog permits the initial installation or code upgrade of a
separate development gateway;
Sketos never receives the OS password. Devices on the same LAN can then open
`http://sketos.local/` without a port suffix. Disable access in the same tab.
Hostnames must be unique on the network; network isolation or an OS firewall
can prevent another device from reaching the Mac.

The owner explicitly deferred certificates for this development preview.
HTTP traffic, including sign-in credentials, is unencrypted. This opt-in preview
is for a trusted development network, not an Internet deployment. The normal
loopback workflow remains available. HTTPS and Cloudflare/ACME are future work;
no CA account, DNS token, router port forwarding or trust installation is needed.

`launchd` binds port 80 and passes the socket to an unprivileged Python gateway.
Only root-owned installed gateway code is run by the new job, under the developer
user identity. The backend remains on loopback 8788. The gateway validates Host
and Origin before rewriting them for the fixed backend, rejects ambiguous HTTP
framing and never logs request paths, credentials or setup tokens. A private
per-checkout gateway token authenticates forwarded client IPs for session display.
The Network controls require the signed-in administrator and a verified request from the server Mac (loopback or its local interface
address, forwarded by the authenticated gateway). Other devices see the status
and disabled controls; they cannot trigger native authorization. The
installed service on 8787 and old MyVault on 3001 are separate.

Verification: `python3 scripts/test-dev-lan.py` checks the proxy boundary.
The existing disposable browser test accepts `--lan` to exercise a real HTTP
`.local` origin, including app writes without secure-context-only browser APIs.
Actual native authorization and iPhone reachability require an owner action;
a passing simulated browser test does not establish that the Mac firewall or
Wi-Fi permits another device.


The approved gateway remains registered with `launchd` and starts at boot.
Ordinary LAN switches and hostname changes atomically update a private saved
configuration; they do not reinstall or restart a privileged job. The unprivileged
gateway reads that configuration, rejects requests while disabled, and stops
Bonjour advertisement. Port 80 remains reserved by launchd while disabled.
Missing, malformed or wrong-backend configuration fails closed. Disabling LAN
never unregisters the startup service or touches other installed Sketos jobs.

A root-owned capability record binds the approved code version, owner, checkout
and backend port. Updating the gateway code requires one new native approval;
future routine setting changes then reuse that installation. The installer can
provision the same platform resources while already elevated. This source
preview does not install a general root command service. On Linux the equivalent
packaged startup mechanism is systemd; production listener integration remains
separate work under ADR 0009. The development Rust watcher itself still needs to
be running; boot-starting the gateway does not boot-start the foreground watcher.
