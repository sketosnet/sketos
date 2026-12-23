//! Local socket protocol. Never fall back to a Core password if the broker fails.
use anyhow::{Result, ensure};
use serde::Deserialize;
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{Read, Write},
    os::unix::net::UnixStream,
    time::Duration,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Directory {
    pub users: BTreeMap<String, u32>,
    pub groups: BTreeMap<String, BTreeSet<String>>,
}
pub fn configured() -> bool {
    std::env::var_os("HEARTH_SYSTEM_ACCOUNTS").as_deref() == Some(std::ffi::OsStr::new("1"))
}

pub fn request(op: &str, user: &str, password: &str) -> Result<Directory> {
    ensure!(configured(), "system accounts disabled");
    let mut stream = UnixStream::connect("/run/hearth-accounts.sock")?;
    let timeout = Some(Duration::from_secs(10));
    stream.set_read_timeout(timeout)?;
    stream.set_write_timeout(timeout)?;
    let data = serde_json::to_vec(&json!({"op":op,"user":user,"password":password}))?;
    stream.write_all(&data)?;
    stream.shutdown(std::net::Shutdown::Write)?;
    let directory: Directory = serde_json::from_reader(stream.take(131072))?;
    if !user.is_empty() {
        ensure!(directory.users.contains_key(user), "access denied");
    }
    Ok(directory)
}

pub(crate) fn documents(
    user: &str,
    uid: u32,
    path: &std::path::Path,
    app: crate::workspace::App,
    request: crate::workspace::family::Request,
) -> Result<serde_json::Value> {
    let mut stream = UnixStream::connect("/run/hearth-accounts.sock")?;
    let timeout = Some(Duration::from_secs(12));
    stream.set_read_timeout(timeout)?;
    stream.set_write_timeout(timeout)?;
    writeln!(stream, "{}", json!({"op":"files","user":user,"uid":uid}))?;
    stream.write_all(&serde_json::to_vec(&(path, app, request))?)?;
    stream.shutdown(std::net::Shutdown::Write)?;
    let mut result = vec![];
    stream.take(8 * 1024 * 1024).read_to_end(&mut result)?;
    Ok(serde_json::from_slice(&result)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::Core;
    #[test]
    fn system_membership_and_uid_pinning() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("core");
        Core::initialize(&root)?;
        let mut core = Core::open(&root)?;
        let directory = |uid: Option<u32>| {
            let mut users = BTreeMap::from([("jane".to_string(), 1001)]);
            if let Some(id) = uid {
                users.insert("dick".to_string(), id);
            }
            let groups = BTreeMap::from([("Family".to_string(), users.keys().cloned().collect())]);
            Directory { users, groups }
        };
        core.sync_system(directory(Some(1002)), Some(("Home", "jane", None)))?;
        assert!(!core.needs_claim());
        assert!(core.active("dick") && core.member_of("dick", "Family"));
        assert!(core.authenticate("jane", "not-a-local-password").is_err());
        drop(core);
        let mut core = Core::open(&root)?;
        core.sync_system(directory(None), None)?;
        assert!(!core.active("dick") && !core.member_of("dick", "Family"));
        assert!(core.sync_system(directory(Some(2000)), None).is_err());
        assert!(!core.active("dick"));
        Ok(())
    }
}
