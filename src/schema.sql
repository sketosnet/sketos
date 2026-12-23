PRAGMA user_version = 1;

CREATE TABLE people (
    id TEXT PRIMARY KEY,
    verifier BLOB UNIQUE CHECK(verifier IS NULL OR length(verifier) = 32),
    owner INTEGER NOT NULL CHECK(owner IN (0, 1)),
    CHECK(owner = 0 OR verifier IS NOT NULL)
) STRICT;
CREATE UNIQUE INDEX single_owner ON people(owner) WHERE owner = 1;

-- In this slice all resources belong to the one owner. A revision doubles
-- as its save receipt. Restored revisions have no live operation IDs.
CREATE TABLE revisions (
    resource TEXT NOT NULL,
    revision INTEGER NOT NULL CHECK(revision >= 1),
    payload BLOB NOT NULL,
    digest BLOB NOT NULL CHECK(length(digest) = 32),
    operation TEXT UNIQUE,
    PRIMARY KEY(resource, revision)
) STRICT;

CREATE TABLE grants (
    resource TEXT NOT NULL,
    reader TEXT NOT NULL REFERENCES people(id),
    active INTEGER NOT NULL CHECK(active IN (0, 1)),
    PRIMARY KEY(resource, reader)
) STRICT;

CREATE VIEW heads AS
    SELECT resource, max(revision) AS revision FROM revisions GROUP BY resource;
