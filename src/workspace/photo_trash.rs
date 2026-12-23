//! Emptying Trash is a durable, explicitly requested operation. The photo
//! catalog retains the hash and owner scope after the original is removed.
use super::*;

const TRASH_ROWS: &str = "FROM photo_shared p LEFT JOIN photo_shared parent
    ON p.space GLOB 'paired-trash:*' AND parent.id=substr(p.space,14)
    WHERE p.space=?1 OR (?2 AND p.space='VisualTrash')
       OR (p.space GLOB 'paired-trash:*' AND (parent.space=?1 OR (?2 AND parent.space='VisualTrash')))";

impl Catalog {
    pub(super) fn trash_usage(&self, actor: &Actor) -> Result<Value> {
        let db=self.0.db()?;
        let private=format!("private-trash:{}",actor.user);
        let mut query=db.prepare(&format!("SELECT p.stamp {TRASH_ROWS}"))?;
        let mut count=0u64;
        let mut bytes=0u64;
        for row in query.query_map(params![private,actor.admin&&self.1],|r|r.get::<_,String>(0))? {
            count+=1;
            if let Some(size)=row?.split(':').nth(2).and_then(|v|v.parse::<u64>().ok()) {
                bytes=bytes.saturating_add(size);
            }
        }
        let (legacy_count,legacy_bytes):(i64,i64)=db.query_row(
            "SELECT count(*),coalesce(sum(size),0) FROM
             (SELECT DISTINCT b.id,b.size FROM photos_items p JOIN file_versions v ON v.file=p.file AND v.number=p.revision
              JOIN file_blobs b ON b.id=v.blob WHERE p.owner=? AND p.trashed=1)",
            [&actor.user],|r|Ok((r.get(0)?,r.get(1)?)))?;
        Ok(json!({"count":count,"bytes":bytes,"legacyCount":legacy_count,"legacyBytes":legacy_bytes}))
    }
    pub fn enqueue_trash_purge(&self, owner: &str, shared: bool) -> Result<Value> {
        let db=self.0.db()?;
        let config=serde_json::to_string(&(self.0.photos_folder()?,self.naming()?))?;
        let id=core::token()?;
        let private=format!("private-trash:{owner}");
        let scope=format!("private:{owner}");
        let tx=crate::workspace::write_queue::transaction(&db)?;
        if let Some(raw)=tx.query_row("SELECT status FROM shared_jobs WHERE kind='purge' AND owner=? AND active=1",[owner],|r|r.get::<_,String>(0)).optional()? {
            return Ok(serde_json::from_str(&raw)?);
        }
        let total=tx.execute(&format!("INSERT INTO photo_trash_purge_items(job,ordinal,photo,path,stamp,digest,space,scope)
            SELECT ?3,row_number() OVER(ORDER BY (p.space GLOB 'paired-trash:*') DESC,p.id),
            p.id,p.path,p.stamp,p.digest,p.space,CASE WHEN p.space='VisualTrash' OR parent.space='VisualTrash' THEN 'Family' ELSE ?4 END
            {TRASH_ROWS}"),params![private,shared,id,scope])?;
        if total==0 { return Ok(json!({"state":"idle","active":false,"total":0})); }
        let status=json!({"id":id,"state":"queued","active":true,"total":total,"done":0,"removed":0,"bytes":0,"skipped":0,"shared":shared});
        tx.execute("INSERT OR IGNORE INTO app_activity(id,at,title,state,removed,bytes)
            SELECT 'purge:'||id,strftime('%s','now'),'Empty photo trash',json_extract(status,'$.state'),removed,recovered FROM shared_jobs WHERE kind='purge' AND owner=? AND active=0",[owner])?;
        tx.execute("DELETE FROM photo_trash_purge_items WHERE job IN (SELECT id FROM shared_jobs WHERE kind='purge' AND owner=? AND active=0)",[owner])?;
        tx.execute("DELETE FROM shared_jobs WHERE kind='purge' AND owner=? AND active=0",[owner])?;
        tx.execute("INSERT INTO shared_jobs(kind,id,owner,folder,config,active,status) VALUES('purge',?,?,'',?,1,?)",params![id,owner,config,status.to_string()])?;
        tx.commit()?;
        Ok(status)
    }
    pub fn trash_purge_status(&self, owner: &str) -> Result<Value> {
        let db=self.0.db()?;
        let status:Option<String>=db.query_row("SELECT status FROM shared_jobs WHERE kind='purge' AND owner=? ORDER BY active DESC,seq DESC LIMIT 1",[owner],|r|r.get(0)).optional()?;
        Ok(status.map(|raw|serde_json::from_str(&raw)).transpose()?.unwrap_or(json!({"state":"idle","active":false})))
    }
    pub fn purge_trash(&self, job: &str, mut report: impl FnMut(Value)->Result<bool>) -> Result<bool> {
        let (volume,root)=self.photo_root()?;
        let db=self.0.db()?;
        let prefix=self.0.photos_folder()?;
        let (total,mut done,mut removed,mut bytes):(i64,i64,i64,i64)=db.query_row(
            "SELECT count(*),coalesce(sum(done),0),coalesce(sum(removed),0),coalesce(sum(bytes),0)
             FROM photo_trash_purge_items WHERE job=?",[job],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)))?;
        loop {
            if !report(json!({"done":done,"total":total,"removed":removed,"bytes":bytes,"skipped":done-removed}))? {return Ok(false);}
            let item:Option<PurgeItem>=db.query_row("SELECT photo,path,stamp,digest,space,scope FROM photo_trash_purge_items WHERE job=? AND done=0 ORDER BY ordinal LIMIT 1",[job],|r|Ok(PurgeItem{id:r.get(0)?,path:r.get(1)?,stamp:r.get(2)?,digest:r.get(3)?,space:r.get(4)?,scope:r.get(5)?})).optional()?;
            let Some(item)=item else{return Ok(true);};
            self.check_root("originals",&volume)?;
            let verified=(||->Result<(String,u64)>{
                ensure!(relative(&item.path)&&item.digest.len()==64,"invalid trash record");
                let mut file=open_file(&root,&item.path,false,false)?;
                let before=stamp(&file)?;
                ensure!(digest(&mut file)?==item.digest&&stamp(&file)?==before,"Trash original changed");
                Ok((before,file.metadata()?.len()))
            })();
            if !report(json!({"done":done,"total":total,"removed":removed,"bytes":bytes,"skipped":done-removed}))? {return Ok(false);}
            self.check_root("originals",&volume)?;
            if let Ok((before,length))=verified {
                if item.current(&db,&prefix)? {
                    self.purge_one(&db,&root,&volume,&prefix,job,&item,&before,length)?;
                    removed+=1;bytes+=i64::try_from(length)?;done+=1;continue;
                }
            }
            crate::workspace::write_queue::execute(&db,"UPDATE photo_trash_purge_items SET done=1 WHERE job=? AND photo=?",params![job,item.id])?;
            done+=1;
        }
    }
    fn purge_one(&self,db:&Connection,root:&File,volume:&File,prefix:&str,job:&str,item:&PurgeItem,before:&str,length:u64)->Result<()> {
        let (parent,name)=split(&item.path);
        let folder=open_folder(root,parent)?;
        let staged=format!(".purge-{}",core::token()?);
        {
            let tx=crate::workspace::write_queue::transaction(db)?;
            ensure!(item.current(&tx,prefix)?,"Trash changed");
            jobs::record_change(&tx,&item.path,&join(parent,&staged),before,"",&item.digest)?;
            tx.commit()?;
        }
        let commit=(||->Result<()>{
            self.check_root("originals",volume)?;
            ensure!(stamp(&open_file(&folder,name,false,false)?)?==before,"Trash original changed");
            renameat_with(&folder,name,&folder,&*staged,RenameFlags::NOREPLACE)?;
            ensure!(stamp(&open_file(&folder,&staged,false,false)?)?==before,"Staged original changed");
            files::sync_storage_directory_fd(&folder)?;
            let tx=crate::workspace::write_queue::transaction(db)?;
            ensure!(item.current(&tx,prefix)?,"Trash restored before deletion");
            for table in ["photo_shared_tags","photo_tags","shared_sources","shared_visual","shared_video_checks","photo_rotations","shared_capture"] {
                tx.execute(&format!("DELETE FROM {table} WHERE photo=?"),[&item.id])?;
            }
            // A reserved non-filesystem identifier frees the former path for
            // re-import. The generated original_path is NULL for deleted rows.
            ensure!(tx.execute("UPDATE photo_shared SET space=?,path=?,stamp='' WHERE id=? AND space=?",
                params![format!("deleted:{}",item.scope),format!(".deleted-{}",item.id),item.id,item.space])?==1,"Trash changed");
            tx.execute("UPDATE photo_trash_purge_items SET done=1,removed=1,bytes=? WHERE job=? AND photo=?",params![i64::try_from(length)?,job,item.id])?;
            tx.execute("UPDATE shared_jobs SET removed=removed+1,recovered=recovered+? WHERE id=?",params![i64::try_from(length)?,job])?;
            tx.execute("UPDATE shared_changes SET committed=1 WHERE slot=1",[])?;
            tx.commit()?;
            Ok(())
        })();
        if let Err(error)=commit {
            self.recover_photo_change()?;
            return Err(error);
        }
        ensure!(stamp(&open_file(&folder,&staged,false,false)?)?==before,"Staged original changed");
        rustix::fs::unlinkat(&folder,&*staged,AtFlags::empty())?;
        files::sync_storage_directory_fd(&folder)?;
        jobs::clear_change(db)?;
        Ok(())
    }
}
struct PurgeItem {
    id:String,path:String,stamp:String,digest:String,space:String,scope:String,
}
impl PurgeItem {
    fn current(&self,db:&Connection,prefix:&str)->Result<bool> {
        Ok(db.query_row("SELECT EXISTS(SELECT 1 FROM photo_shared WHERE id=? AND path=? AND stamp=? AND digest=? AND space=? AND state='trash')
            AND NOT EXISTS(SELECT 1 FROM file_blobs WHERE root='originals' AND path=? COLLATE NOCASE)
            AND NOT EXISTS(SELECT 1 FROM photo_shared WHERE space='paired-trash:'||?1)",
            params![self.id,self.path,self.stamp,self.digest,self.space,join(prefix,&self.path)],|r|r.get(0))?)
    }
}
