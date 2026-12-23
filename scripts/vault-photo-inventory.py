"""Generate only checksums and sizes of ready Vault media for a capacity check."""
import hashlib
import sqlite3
import sys
from pathlib import Path

def inventory(database,output):
    db=sqlite3.connect(database.resolve().as_uri()+'?mode=ro',uri=True)
    try:
        rows=db.execute("SELECT hash,kind,size FROM assets WHERE deleted_at IS NULL AND status='ready' AND kind IN ('photo','video') ORDER BY hash")
        h=hashlib.sha256()
        with output.open('xb') as out:
            for digest,kind,size in rows:
                line=f'{digest} {kind} {size}\n'.encode('ascii')
                out.write(line)
                h.update(line)
        print(h.hexdigest())
    finally:
        db.close()

if __name__=='__main__':
    inventory(Path(sys.argv[1]),Path(sys.argv[2]))
