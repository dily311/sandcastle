CREATE TABLE bookmark (
    event_story TEXT NOT NULL,
    event_seq INTEGER NOT NULL CHECK (event_seq > 0),
    note TEXT,
    PRIMARY KEY (event_story, event_seq),
    FOREIGN KEY (event_story, event_seq) REFERENCES event(story, seq)
) WITHOUT ROWID;
