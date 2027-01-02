-- Local only. Pictures the person deleted on this device, so that another device which still has
-- them does not bring them back. One that is stored again counts as there.
CREATE TABLE deleted_blobs (
    sha256 TEXT PRIMARY KEY NOT NULL CHECK (length(sha256) = 64 AND sha256 NOT GLOB '*[^0-9a-f]*'),
    deleted_at INTEGER NOT NULL
) WITHOUT ROWID;
