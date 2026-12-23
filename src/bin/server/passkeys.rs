//! WebAuthn ceremonies are single-use, bounded and tied to a validated HTTPS origin.
use super::*;
use Failure::*;
use hearth::core::EnrolledKey;
use webauthn_rs::prelude::*;

#[derive(Default)]
pub(super) struct Keys {
    pending: HashMap<String, (Instant, String, bool, Ceremony)>,
    invitations: HashMap<String, (Instant, String, String, String, Option<String>)>,
}
enum Ceremony {
    Login(DiscoverableAuthentication, Option<String>),
    Register(PasskeyRegistration, String, String, String, bool),
}

impl Service {
    // Publish only the currently active private HTTPS origin on the same managed domain.
    pub(crate) fn related_origin(&self) -> Option<String> {
        let local = self.lan.status();
        let name = local["name"].as_str()?;
        let public = self.remote.hostname();
        if local["phase"] != "ready"
            || name == public
            || !crate::remote::valid_host(name)
            || name.split_once('.')?.1 != public.split_once('.')?.1
        {
            return None;
        }
        Some(format!("https://{name}:{}", local["port"].as_u64()?))
    }

    fn invitation(&self, code: &str, origin: &str) -> Result<String> {
        let (_, name, target, binding, existing) =
            self.keys.invitations.get(code).ok_or(Forbidden)?;
        if target != origin
            || self.core.session_binding(self.core.admin()).as_ref() != Some(binding)
            || name == self.core.admin()
            || self.core.session_binding(name) != *existing
            || self.core.enrolled_keys(name).is_some() != existing.is_some()
        {
            return Err(Forbidden);
        }
        Ok(name.clone())
    }
    pub(super) fn passkey(&mut self, action: &str, bearer: &str, p: Input) -> Result<Value> {
        if self.core.system_accounts() || self.core.needs_claim() {
            return Err(Forbidden);
        }
        self.keys
            .pending
            .retain(|_, (t, ..)| t.elapsed().as_secs() < 120);
        self.keys
            .invitations
            .retain(|_, (t, ..)| t.elapsed().as_secs() < 900);
        let actor = self
            .sessions
            .get(bearer)
            .map(|s| s.user.clone())
            .filter(|u| self.core.active(u));
        if action == "passkey-invite" {
            if p.public || actor.as_deref() != Some(self.core.admin()) {
                return Err(Forbidden);
            }
            let admin = self.core.admin().to_owned();
            self.verify(&admin, &p.current_password, true)?;
            let target = self.remote.status();
            if target["running"] != true {
                return Err(Invalid(
                    "Start the secured tunnel before inviting a member.",
                ));
            }
            let existing = self.core.session_binding(&p.user);
            if !core::valid_id(&p.user) || p.user == admin {
                return Err(Invalid(
                    "Choose a valid member username. Administrator access stays local.",
                ));
            }
            if p.operation == "existing" {
                if existing.is_none() || !self.core.active(&p.user) {
                    return Err(Invalid("Choose an active member account."));
                }
            } else if self.core.enrolled_keys(&p.user).is_some() {
                return Err(Invalid(
                    "That username is taken. Select Existing member to add a passkey.",
                ));
            }
            let url = format!("https://{}", target["hostname"].as_str().ok_or(Forbidden)?);
            self.keys.invitations.retain(|_, (_, u, ..)| u != &p.user);
            if self.keys.invitations.len() >= 32 {
                return Err(Busy);
            }
            let code = core::token()?;
            self.keys.invitations.insert(
                code.clone(),
                (
                    Instant::now(),
                    p.user,
                    url.clone(),
                    self.core.session_binding(&admin).ok_or(Forbidden)?,
                    existing,
                ),
            );
            return Ok(json!({"url":format!("{url}/#join={code}")}));
        }
        let origin = p.origin.ok_or(Forbidden)?;
        let url = Url::parse(&origin).map_err(|_| Forbidden)?;
        let related = match action {
            "passkey-login" | "passkey-password" => p.operation == "home",
            "passkey-finish" => self.keys.pending.get(&p.ticket).is_some_and(|c| c.2),
            _ => false,
        };
        let public_url;
        let remote_name = self.remote.hostname().to_owned();
        let (rp, builder) = if related {
            if p.public || self.related_origin().as_deref() != Some(&origin) {
                return Err(Forbidden);
            }
            let rp = remote_name.as_str();
            public_url = Url::parse(&format!("https://{rp}")).map_err(|_| Forbidden)?;
            if action == "passkey-finish" {
                use base64::prelude::{BASE64_URL_SAFE_NO_PAD as B64, Engine};
                let raw = B64
                    .decode(
                        p.credential["response"]["clientDataJSON"]
                            .as_str()
                            .ok_or(Forbidden)?,
                    )
                    .map_err(|_| Forbidden)?;
                let client: Value = serde_json::from_slice(&raw).map_err(|_| Forbidden)?;
                if client["origin"] != origin {
                    return Err(Forbidden);
                }
            }
            (
                rp,
                WebauthnBuilder::new(rp, &public_url)
                    .map_err(|_| Forbidden)?
                    .append_allowed_origin(&url),
            )
        } else {
            let rp = url.domain().ok_or(Forbidden)?;
            (rp, WebauthnBuilder::new(rp, &url).map_err(|_| Forbidden)?)
        };
        let auth = builder.rp_name("Sketos").build().map_err(|_| Forbidden)?;
        if action == "passkey-clear" {
            let user = actor.ok_or(Denied)?;
            self.verify(&user, &p.current_password, true)?;
            self.core.clear_keys(&user)?;
            self.keys.pending.clear();
            self.revoke(&user, Some(bearer));
            return Ok(json!({}));
        }
        if action == "passkey-finish" {
            let (_, expected, _, challenge) =
                self.keys.pending.remove(&p.ticket).ok_or(Forbidden)?;
            if expected != origin {
                return Err(Forbidden);
            }
            match challenge {
                Ceremony::Login(state, set_password) => {
                    let response = serde_json::from_value(p.credential).map_err(|_| Forbidden)?;
                    let (handle, _) = auth
                        .identify_discoverable_authentication(&response)
                        .map_err(|_| Forbidden)?;
                    let handle = handle.to_string();
                    let user = self
                        .core
                        .key_owner(rp, &handle)
                        .ok_or(Forbidden)?
                        .to_owned();
                    if !self.core.active(&user)
                        || ((related || p.public) && user == self.core.admin())
                    {
                        return Err(Forbidden);
                    }
                    let item = self
                        .core
                        .enrolled_keys(&user)
                        .and_then(|keys| keys.iter().find(|k| k.rp == rp && k.handle == handle))
                        .ok_or(Forbidden)?;
                    let mut key: Passkey =
                        serde_json::from_value(item.credential.clone()).map_err(|_| Forbidden)?;
                    let result = auth
                        .finish_discoverable_authentication_v2(&response, state, &key)
                        .map_err(|_| Forbidden)?;
                    if !result.user_verified() {
                        return Err(Forbidden);
                    }
                    if key.update_credential(&result) == Some(true) {
                        self.core.update_key(
                            &user,
                            EnrolledKey {
                                rp: rp.into(),
                                handle,
                                credential: json!(key),
                            },
                        )?;
                    }
                    if let Some(binding) = set_password {
                        if actor.as_ref() != Some(&user) || sessions::digest(bearer) != binding {
                            return Err(Forbidden);
                        }
                        password_length(&p.password)?;
                        let saved = self.core.add_password(&user, &p.password);
                        self.account_result(&user, saved)?;
                    }
                    return self.issue_for(user, p.public.then(|| rp.to_owned()));
                }
                Ceremony::Register(state, user, handle, binding, new) => {
                    if new {
                        if self.invitation(&binding, &origin)? != user {
                            return Err(Forbidden);
                        }
                    } else if actor.as_ref() != Some(&user) || sessions::digest(bearer) != binding {
                        return Err(Forbidden);
                    }
                    let response = serde_json::from_value(p.credential).map_err(|_| Forbidden)?;
                    let key = auth
                        .finish_passkey_registration(&response, &state)
                        .map_err(|_| Forbidden)?;
                    self.core.enroll_key(
                        &user,
                        EnrolledKey {
                            rp: rp.into(),
                            handle,
                            credential: json!(key),
                        },
                        new && self.core.enrolled_keys(&user).is_none(),
                    )?;
                    if new {
                        self.keys.invitations.remove(&binding);
                        return self.issue_for(user, p.public.then(|| rp.to_owned()));
                    }
                    return Ok(json!({"saved":true}));
                }
            }
        }
        if self.keys.pending.len() >= 128 {
            return Err(Busy);
        }
        let (options, challenge) = match action {
            "passkey-login" | "passkey-password" => {
                let (challenge, state) = auth
                    .start_discoverable_authentication()
                    .map_err(|_| Internal)?;
                (
                    json!(challenge),
                    Ceremony::Login(
                        state,
                        if action == "passkey-password" {
                            Some(sessions::digest(bearer))
                        } else {
                            None
                        },
                    ),
                )
            }
            "passkey-register" => {
                let new = !p.invitation.is_empty();
                if p.public != new {
                    return Err(Forbidden);
                }
                let (user, binding) = if new {
                    (self.invitation(&p.invitation, &origin)?, p.invitation)
                } else {
                    let user = actor.ok_or(Denied)?;
                    self.verify(&user, &p.current_password, true)?;
                    (user, sessions::digest(bearer))
                };
                let handle = Uuid::new_v4();
                let keys = self.core.enrolled_keys(&user).unwrap_or(&[]);
                if keys.len() >= 12 {
                    return Err(Invalid("Remove old passkeys before adding more."));
                }
                let exclude = keys
                    .iter()
                    .filter(|k| k.rp == rp)
                    .filter_map(|k| serde_json::from_value::<Passkey>(k.credential.clone()).ok())
                    .map(|k| k.cred_id().clone())
                    .collect();
                let (challenge, state) = auth
                    .start_passkey_registration(handle, &user, &user, Some(exclude))
                    .map_err(|_| Internal)?;
                let mut opts = json!(challenge);
                opts["publicKey"]["authenticatorSelection"]["residentKey"] = json!("required");
                opts["publicKey"]["authenticatorSelection"]["requireResidentKey"] = json!(true);
                (
                    opts,
                    Ceremony::Register(state, user, handle.to_string(), binding, new),
                )
            }
            _ => return Err(Missing),
        };
        let ticket = core::token()?;
        self.keys
            .pending
            .insert(ticket.clone(), (Instant::now(), origin, related, challenge));
        Ok(json!({"ticket":ticket,"options":options["publicKey"]}))
    }
}
