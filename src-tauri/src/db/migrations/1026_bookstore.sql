-- Only the branch pointer moves. A bundle contains all accepted lines from one action.
CREATE TABLE book_bundles (
    id TEXT PRIMARY KEY,
    prev TEXT REFERENCES book_bundles(id),
    body TEXT NOT NULL CHECK (json_valid(body))
);
CREATE TABLE book_branches (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    head TEXT NOT NULL REFERENCES book_bundles(id)
);
CREATE TABLE book_attempts (
    id TEXT PRIMARY KEY,
    branch TEXT NOT NULL REFERENCES book_branches(id),
    base TEXT NOT NULL REFERENCES book_bundles(id),
    state TEXT NOT NULL CHECK (state IN ('pending','done','failed','interrupted'))
);
CREATE UNIQUE INDEX book_single_generation ON book_attempts(branch) WHERE state='pending';
