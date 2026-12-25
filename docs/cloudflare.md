# Sketos remote access with Cloudflare

Households with Sketos-managed accounts can enable public sign-in. Members use a passkey. The administrator can opt in separately with a dedicated passkey and the administrator password. There is no password-only public sign-in. Local access continues to work with the connector off.

## What the administrator controls

Open **Admin → Remote Access** on the private HTTPS console. Configure a dedicated hostname, start or stop the connector, and create setup links. These actions require the administrator password. The home server initiates the tunnel. Keep router ports closed.

**Cloudflare terminates public HTTPS.** It can inspect proxied traffic, including the administrator password submitted during remote sign-in. Leave administration private if you do not want that password to pass through Cloudflare. Use a separate member account for daily access. Keep the local admin port private.

## Guided setup on the Debian Mini

Start at [Remote Access](http://sketos.local/admin/remote-access) on trusted home Wi-Fi. The initial local page uses HTTP. Only use it on a network you trust. Check that the approval page is on **dash.cloudflare.com**. Never paste a Cloudflare password or token into Sketos. The Mini uses the [official Cloudflare CLI device flow](https://developers.cloudflare.com/cf/get-started/) and an isolated temporary profile for each approval. No SSH, port forwarding or app registration is needed for the guided path.

1. **Your domain** — Enter the domain you manage in Cloudflare, for example `example.org`. Sketos suggests `sketos.example.org` for the public tunnel. Saving the domain only stores a preference on the server. Use **Expand all steps** to review each task. A manual check means Sketos cannot confirm it from the Mini.
2. **Enable private HTTPS** — Choose one of the private addresses below. If you already have a valid private setup address, open it and sign in again. Keep your router ports closed.
   - **Home certificate** — Choose **Create home certificate** on a trusted network. This issues a local certificate for `https://sketos.local:8443` without publishing an A record. Install the public `Sketos-Home.cer` root on each home device. Use **Share certificate** if the browser allows sharing files, or download and transfer it securely. Verify the SHA-256 fingerprint with the administrator through an independent trusted channel. Never trust a root supplied by a stranger. The signing key is discarded immediately after issuing one server certificate.
   - **Optional setup subdomain** — Choose a private name such as `setup.example.org`. Check the Mini’s detected private IPv4 address and accept the Let’s Encrypt terms. Request Cloudflare approval and enter the case-sensitive code. Check the zone read and DNS read/write permissions. Sketos adds a DNS-only A record, checks it, creates a TXT proof and attempts to remove the proof afterwards. For manual DNS, press **Done** after adding each record and remove the manual TXT proof after issuance. The private IP is visible in DNS and the name appears in certificate logs. Reserve the IP on your router if you keep this address.
   - Stay on home Wi-Fi and sign in at the HTTPS link. Never bypass a certificate warning. The listener accepts IPv4 devices sharing the first three octets of the Mini's private IP. Only one private address uses port 8443 at a time. To switch methods, make sure HTTP access still works on your trusted network, close the previous private address, and set up the replacement. The old DNS record remains unless you remove it in Cloudflare.
3. **Connect the public tunnel** — Choose a separate hostname such as `sketos.example.org`. Choose **Connect tunnel** or **Update Cloudflare rules** if you previously configured device certificates. Confirm with your administrator password, then review the Cloudflare consent screen. Check permissions carefully because they may extend across the zone. Return to Sketos and wait for **Connector configured**.
   - New installations create a dedicated tunnel, a proxied DNS record, an HTTPS firewall rule, a request header rule and a cache bypass.
   - Migration reuses the existing tunnel and DNS record. It updates matching Sketos rules and removes the public name from the client certificate host list, preserving other names. If a rule has been edited, review the conflict in Cloudflare before retrying. Partial updates are possible. The connector remains off until you start it.
   - You can cancel any pending device profile installation. Sketos no longer uses device files. Previously issued client certificates still exist in Cloudflare. Revoke unused ones after checking that no other service needs them. This does not change the certificate used for HTTPS at home.
4. **Start and test** — Choose **Start tunnel** and confirm with your administrator password. **Connector running** reports that the connector process is running. Use **Create setup link** to enroll a member and test sign-in over cellular. Use **Stop tunnel** to turn public access off.

### Trust and renewal at home

Only if you chose the self-signed home certificate, follow these trust steps. On [iPhone and iPad](https://support.apple.com/en-us/102390), install the downloaded profile, then go to **Settings → General → About → Certificate Trust Settings** and enable full trust for the verified Sketos root. On Android, install it as a CA certificate in security settings. On macOS use Keychain Access and trust the certificate for SSL. Device policies and some apps may reject user-installed roots.

Sign in to the secure home page before choosing **Require HTTPS**. This action revokes other sessions and stops local HTTP access to accounts and data. HTTP still serves basic health checks and static scripts/styles for deployment, and redirects normal page visits to HTTPS. The existing nginx listener stays in place. Bookmark the HTTPS address instead of relying on an HTTP redirect.

Renewal is manual. Record the expiry date. The home certificate lasts 364 days. Before it expires, re-enable local HTTP on a trusted network, replace the home certificate, install the new root, remove the previous root, verify secure sign-in and require HTTPS again. If the certificate expires while HTTP is locked, recovery may require access to the host. For Let’s Encrypt, repeat the DNS authorization before expiry.

### Passkeys and family accounts

1. From the private HTTPS console, choose **Remote Access → Start and test → Create setup link** or **Users & Spaces → Invite with passkey**. Choose a new username or select an existing active member. An existing member keeps their files, sharing settings and local password. A new member joins the Family space. Member passkeys cannot unlock administration.
2. Send the link privately. Anyone who redeems it first can enroll a passkey and access that account. A link lasts 15 minutes, expires on restart or tunnel stop, and is replaced by another link for that username. Keep it out of screenshots and shared chats.
3. Open the link on the intended device and choose **Create my passkey**. On future visits, the public page requests a passkey when no valid session exists. A local password session cannot be used there.
4. For direct uploads on home Wi-Fi, open the private HTTPS address from Step 2. On supported browsers choose **Use my public passkey on Wi-Fi**. Sketos publishes the active private HTTPS origin on the same domain at `/.well-known/webauthn` using [WebAuthn Related Origin Requests](https://web.dev/articles/webauthn-related-origin-requests). The browser may contact the public hostname for verification. Uploads from the private page go directly to the Mini. This requires a running public connector and a compatible browser. The public address still uses Cloudflare on Wi-Fi.
5. On older computers use the private page and a local username and password. Passwordless members who need one can sign in on private HTTPS with their public passkey and use **My account → Passkeys** to set a local password. Existing member passwords continue working locally. The administrator can reset a member password, which removes their passkeys and ends their sessions. Issue a new setup link afterwards.

The setup helper downloads pinned Cloudflare CLI and Node packages on Linux x86-64 or ARM64. It requires Python 3 and outbound HTTPS. The CLI profile is temporary. Review connected applications in Cloudflare after setup. A successful tunnel installation does not guarantee an end-to-end connection. Test the public route before using private data.

### Optional remote administration

Starting the tunnel leaves administration private by default. Only the existing Sketos administrator can enroll.

1. With the tunnel running, sign in on the **private HTTPS console**. Choose **Admin → Remote Access → Start and test → Set up admin passkey**. Enter the administrator password and choose **Create admin link**.
2. Choose **Open admin setup** on your own device. Never forward this single-use link. It expires in 15 minutes. Verify the public hostname, choose **Create admin passkey**, save the passkey, then enter the administrator password and choose **Finish setup**. Sketos saves the credential only after both steps succeed.
3. On later visits, open the public home page. Select the admin passkey, enter the administrator password and choose **Unlock admin**. A wrong password or a delay of two minutes after passkey verification requires a fresh passkey check.

Each remote admin session lasts **at most 15 minutes**, even while active. The countdown shows the time left. You cannot extend it with **Keep this session signed in**. Choose **Sign out** when finished.

You can check server activity, read logs and name places in Photos. Use the private console to claim the server, manage accounts and security, change the tunnel or network, configure storage folders, manage applications or run backups.

## Manual alternative for an unconfigured server

Use a separate, already claimed test household for initial verification. Keep real data offline during the first test. Use these manual steps only if you skipped the wizard. No Cloudflare API token, account signing key, device private key or tunnel credential belongs in a Sketos browser form.

1. On a trusted admin computer, follow [Cloudflare's locally managed tunnel guide](https://developers.cloudflare.com/tunnel/features/locally-managed-tunnels/create-local-tunnel/). Run `cloudflared tunnel login` and `cloudflared tunnel create hearth-household`. Reserve this tunnel for Sketos alone. Keep the account-wide cert.pem off the server. Defer the DNS route.
2. Install the official cloudflared binary on the server. Leave the standalone cloudflared service disabled for this tunnel. Sketos owns its lifecycle. Create a private directory outside all file shares, for example `/var/lib/hearth/remote`, owned by the Sketos service account, mode 0700. Store the tunnel's UUID JSON credential as `tunnel.json`. Generate a fresh private value in `edge.key` with `openssl rand -hex 32`. Both files must be mode 0600 and readable by the service account. Never use an account token as the edge key.
3. Add a systemd drop-in with the settings below, adjusting the binary location if necessary. Keep KillMode=control-group. Reload systemd and restart Sketos in a maintenance window. The dedicated loopback listener denies requests until the administrator explicitly starts the connector. Sketos writes the device list to remote.json in the same private directory. Protect backups of this directory.

   ```ini
   [Service]
   Environment=HEARTH_REMOTE_DIR=/var/lib/hearth/remote
   Environment=HEARTH_CLOUDFLARED=/usr/bin/cloudflared
   ```
4. Open the private HTTPS link created in guided setup and save your public hostname without the scheme or path.
5. Verify Cloudflare Universal SSL is active. Block plaintext HTTP and incoming copies of `X-Hearth-Edge` and `X-Hearth-Device` for this hostname on all paths. Set `X-Hearth-Edge` to the private edge value using an HTTPS-only request transform scoped to that exact hostname. Bypass caching on the entire hostname. Do not route a Worker or any alternate hostname to the origin. Keep the edge key private. The application checks the hostname, edge header, origin and passkey session.

## Guest photo links

[Guest links](photos-import.md#collecting-photos-without-accounts) allow a
specific album to receive pictures or share reviewed previews without a member
sign-in. These optional links grant no account or console access. A guest page
reads the secret from the link fragment and sends it in a request header to
the guest endpoints. Keep request headers out of logs. Cloudflare processes
guest uploads, including any location metadata in originals, and can see
guest access headers. Revoke links in Photos when the event ends.

## Publish and test

After reviewing the policy, start the tunnel from Sketos. The connector receives an exact hostname route to a dedicated ephemeral loopback port and a catch-all 404. For manual setup only, create a proxied CNAME to `<tunnel-UUID>.cfargotunnel.com` for that hostname. Use [Cloudflare's DNS instructions](https://developers.cloudflare.com/cloudflare-one/networks/connectors/cloudflare-tunnel/routing-to-tunnel/dns/). The browser's HTTPS session ends at Cloudflare. Cloudflare can inspect content. Its connection to the connector is encrypted. The last hop uses HTTP on the Mini's loopback interface. The existing .local address remains HTTP.

From outside your LAN, verify the following before sharing the address.

- The public page offers only passkey sign-in or enrollment through a valid link. Check that expired or redeemed links cannot add credentials.
- Verify member file permissions, logout, session revocation and the absence of cached private data. Signed-out visitors and members must be denied access to `/admin`.
- If you enrolled an admin passkey, verify that the public site requires both factors, shows the countdown and denies access to `/admin` after sign-out or expiry.
- Stop the tunnel and ensure the local console still works. Before any public rollout review Cloudflare's upload limits, media policy, logging and the proxy trust boundary.

For an emergency shutdown, stop the connector in Sketos and remove the DNS route. If local administration is unavailable, stop Sketos and disable the tunnel from Cloudflare before restarting. Keep remote settings and credentials private. When re-enabling, review the saved enabled flag and enrolled members first.
