CREATE TABLE IF NOT EXISTS music_schema(version INTEGER PRIMARY KEY CHECK(version=1));
INSERT OR IGNORE INTO music_schema VALUES(1);
CREATE TABLE IF NOT EXISTS music_audio(
 id TEXT PRIMARY KEY, owner TEXT NOT NULL, file TEXT NOT NULL, revision INTEGER NOT NULL,
 digest TEXT NOT NULL, name TEXT NOT NULL, codec TEXT, duration REAL, bitrate INTEGER,
 channels INTEGER, tags TEXT, UNIQUE(owner,digest),
 FOREIGN KEY(file,revision) REFERENCES file_versions(file,number)
);
CREATE TABLE IF NOT EXISTS music_analysis(
 audio TEXT REFERENCES music_audio(id), method TEXT NOT NULL, samples TEXT NOT NULL,
 at INTEGER DEFAULT(unixepoch()), PRIMARY KEY(audio,method)
);
CREATE TABLE IF NOT EXISTS music_albums(
 id TEXT PRIMARY KEY, owner TEXT NOT NULL, title TEXT NOT NULL, artist TEXT NOT NULL,
 year TEXT DEFAULT '', edition TEXT DEFAULT '', homemade INTEGER DEFAULT 0,
 cover TEXT, cover_version INTEGER, FOREIGN KEY(cover,cover_version) REFERENCES file_versions(file,number)
);
CREATE INDEX IF NOT EXISTS music_album_names ON music_albums(owner,title,artist);
CREATE TABLE IF NOT EXISTS music_songs(
 id TEXT PRIMARY KEY, owner TEXT NOT NULL, audio TEXT NOT NULL REFERENCES music_audio(id),
 album TEXT NOT NULL REFERENCES music_albums(id), title TEXT NOT NULL, artist TEXT NOT NULL,
 disc INTEGER NOT NULL, position INTEGER NOT NULL, genre TEXT NOT NULL, recording TEXT NOT NULL,
 trashed INTEGER DEFAULT 0, UNIQUE(album,audio)
);
CREATE INDEX IF NOT EXISTS music_by_audio ON music_songs(audio);
CREATE INDEX IF NOT EXISTS music_by_title ON music_songs(owner,title COLLATE NOCASE,artist COLLATE NOCASE);
CREATE TABLE IF NOT EXISTS music_slots(
 id TEXT PRIMARY KEY,owner TEXT NOT NULL,album TEXT NOT NULL REFERENCES music_albums(id),
 disc INTEGER NOT NULL, position INTEGER NOT NULL, title TEXT NOT NULL, recording TEXT NOT NULL,
 song TEXT UNIQUE REFERENCES music_songs(id), UNIQUE(album,disc,position)
);
CREATE TABLE IF NOT EXISTS music_pairs(
 id TEXT PRIMARY KEY,owner TEXT NOT NULL,lhs TEXT NOT NULL REFERENCES music_songs(id),
 rhs TEXT NOT NULL REFERENCES music_songs(id), evidence TEXT NOT NULL,
 decision TEXT DEFAULT 'pending', preferred TEXT REFERENCES music_songs(id), UNIQUE(lhs,rhs)
);
CREATE TABLE IF NOT EXISTS music_credits(
 id TEXT PRIMARY KEY, owner TEXT NOT NULL, source TEXT REFERENCES music_songs(id),
 target TEXT REFERENCES music_songs(id), field TEXT NOT NULL, value TEXT NOT NULL,
 at INTEGER DEFAULT(unixepoch())
);
CREATE TABLE IF NOT EXISTS music_aliases(
 id TEXT PRIMARY KEY,owner TEXT NOT NULL,alias TEXT COLLATE NOCASE,artist TEXT NOT NULL,UNIQUE(owner,alias)
);
CREATE TABLE IF NOT EXISTS music_lists(id TEXT PRIMARY KEY,owner TEXT NOT NULL,title TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS music_entries(
 id TEXT PRIMARY KEY,owner TEXT NOT NULL,list TEXT REFERENCES music_lists(id),
 position INTEGER NOT NULL,song TEXT REFERENCES music_songs(id),UNIQUE(list,position)
);
CREATE TABLE IF NOT EXISTS music_imports(
 id TEXT PRIMARY KEY,owner TEXT NOT NULL,batch TEXT,name TEXT,digest TEXT,audio TEXT REFERENCES music_audio(id),
 result TEXT NOT NULL,at INTEGER DEFAULT(unixepoch())
);
CREATE TABLE IF NOT EXISTS music_history(
 seq INTEGER PRIMARY KEY,owner TEXT NOT NULL,actor TEXT NOT NULL,operation TEXT NOT NULL,action TEXT NOT NULL,
 at INTEGER DEFAULT(unixepoch()), undone INTEGER DEFAULT 0,request TEXT NOT NULL,receipt TEXT NOT NULL,
 UNIQUE(owner,operation)
);
CREATE INDEX IF NOT EXISTS music_changes ON music_history(owner,seq);
CREATE TABLE IF NOT EXISTS music_delta(
 n INTEGER PRIMARY KEY,seq INTEGER REFERENCES music_history(seq),kind TEXT NOT NULL,
 item TEXT NOT NULL,before TEXT,after TEXT
);
CREATE INDEX IF NOT EXISTS music_before ON music_delta(seq);
