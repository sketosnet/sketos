//! Family media provisioning through the shared authorization and path boundary.
use super::*;
use std::fs::File;
/// Relative to the configured Originals root. No absolute paths enter app metadata.
const SUBFOLDER: &str = "Photos";
impl Catalog {
    pub fn family_library_path() -> String {
        format!("{}/{}", family::ROOT, SUBFOLDER)
    }
    /// Explicit setup only: creates the ordinary Photos directory. It grants no
    /// access to existing private items and publishes no original into the catalog.
    /// Callers retain this descriptor rather than reopening a caller-supplied path.
    pub fn family_library_root(core: &Core, user: &str) -> Result<File> {
        core.check_identity()?;
        ensure!(
            family::allowed(core, user),
            "Family membership and sharing required"
        );
        ensure!(
            core.app_allowed(user, App::Photos),
            "Photos access required"
        );
        let workspace = Workspace::open(core)?;
        ensure!(
            workspace.enabled.contains(&App::Photos),
            "Photos is disabled"
        );
        let family = workspace.family_root(core, user)?;
        large_files::subdir(&family, SUBFOLDER, true)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn family_photos_setup_uses_actual_membership_and_shared_capability() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("core");
        Core::initialize(&root)?;
        let mut core = Core::open(&root)?;
        core.claim("Fixture", "owner", &core::token()?)?;
        core.member("alex", &core::token()?, false)?;
        core.member("outsider", &core::token()?, false)?;
        let mut workspace = Workspace::open(&core)?;
        workspace.enabled.insert(App::Photos);
        workspace.save(&core)?;
        let c = Catalog::open(&core)?;
        let db = c.0.db()?;
        crate::workspace::write_queue::execute_batch(&db,"INSERT INTO file_entries VALUES('private','outsider','Private.jpg',1,0,0); INSERT INTO file_blobs VALUES('private','originals','private.jpg',0,'fixture',0,'upload'); INSERT INTO file_versions VALUES('private',1,'private','Private.jpg',0); INSERT INTO photos_items(id,owner,file,revision,kind) VALUES('private','outsider','private',1,'photo');")?;
        assert!(
            core.space_member("owner", "Family", "outsider", false)
                .is_err()
        );
        core.set_sharing(false)?;
        assert!(Catalog::family_library_root(&core, "outsider").is_err());

        assert!(Catalog::family_library_root(&core, "owner").is_err());
        core.set_sharing(true)?;
        let folder = Catalog::family_library_root(&core, "alex")?;
        assert!(folder.metadata()?.is_dir());
        assert!(root.join("Data/Shared/Family/Photos").is_dir());
        assert_eq!(
            db.query_row(
                "SELECT owner FROM photos_items WHERE id='private'",
                [],
                |r| r.get::<_, String>(0)
            )?,
            "outsider"
        );
        let member = Actor {
            user: "alex".into(),
            admin: false,
        };
        assert_eq!(
            c.browse(&member, "", false, "all", "", "")?["items"],
            json!([])
        );
        let original = Actor {
            user: "outsider".into(),
            admin: false,
        };
        assert_eq!(
            c.browse(&original, "", false, "all", "", "")?["items"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        let space = core.create_space("owner", "Photos allowed")?;
        core.restrict_app(App::Photos, &space)?;
        assert!(Catalog::family_library_root(&core, "alex").is_err());
        core.restrict_app(App::Photos, "")?;
        let mut workspace = Workspace::open(&core)?;
        workspace.enabled.remove(&App::Photos);
        workspace.disabled.insert(App::Photos);
        workspace.save(&core)?;
        assert!(Catalog::family_library_root(&core, "alex").is_err());
        workspace.disabled.remove(&App::Photos);
        workspace.enabled.insert(App::Photos);
        workspace.save(&core)?;
        #[cfg(unix)]
        {
            let path = root.join("Data/Shared/Family/Photos");
            std::fs::remove_dir(&path)?;
            std::os::unix::fs::symlink(temp.path(), &path)?;
            assert!(Catalog::family_library_root(&core, "alex").is_err());
            std::fs::remove_file(path)?;
        }
        drop(core);
        // Explicit opt-out survives restart.
        let state = root.join("state.json");
        let mut settings: Value = serde_json::from_slice(&std::fs::read(&state)?)?;
        settings["family_sharing"] = json!(false);
        std::fs::write(&state, serde_json::to_vec(&settings)?)?;
        let core = Core::open(&root)?;
        assert!(!core.member_of("alex", "Family"));
        assert!(Catalog::family_library_root(&core, "alex").is_err());
        Ok(())
    }
}
