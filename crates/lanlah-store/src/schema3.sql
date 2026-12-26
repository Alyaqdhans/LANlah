-- What version 3 of the schema has in addition to version 2. `schema.sql` contains it as well.

ALTER TABLE conversation ADD COLUMN active INTEGER NOT NULL DEFAULT 0;
UPDATE conversation SET active = latest;

ALTER TABLE op ADD COLUMN date INTEGER;
ALTER TABLE op ADD COLUMN is_guess INTEGER NOT NULL DEFAULT 0;
CREATE INDEX op_by_date ON op (conversation, date) WHERE date IS NOT NULL;
CREATE INDEX op_guessed ON op (conversation, time) WHERE is_guess = 1;

CREATE TABLE clock (
    time         INTEGER NOT NULL,
    shift        INTEGER NOT NULL,
    is_proven    INTEGER NOT NULL
) STRICT;

-- Files that were sent with messages. Derived from those.
CREATE TABLE attachment (
    message      INTEGER NOT NULL,
    position     INTEGER NOT NULL,
    hash         BLOB    NOT NULL,
    PRIMARY KEY (message, position)
) STRICT, WITHOUT ROWID;

CREATE INDEX attachment_by_hash ON attachment (hash);

-- What is on this computer of such a file. The same one can belong to several messages.
CREATE TABLE content (
    hash         BLOB    NOT NULL PRIMARY KEY,
    is_folder    INTEGER NOT NULL,
    size         INTEGER NOT NULL,
    -- See `Whereabouts` in files.rs.
    place        INTEGER NOT NULL,
    path         TEXT    NOT NULL,
    -- What has arrived so far, empty as long as that is nothing. NULL once all of it is there.
    bookmark     BLOB,
    -- Whether the user wants the rest to wait.
    is_paused    INTEGER NOT NULL,
    -- When anybody last looked at it. Whatever was not needed for the longest time goes
    -- first.
    used         INTEGER NOT NULL
) STRICT, WITHOUT ROWID;

CREATE INDEX content_wanted ON content (used) WHERE bookmark IS NOT NULL;

-- Who may have a file that is only sent once, who asks for it and who has got it. Its sender
-- knows that best. Everybody else knows it as far as it concerns them.
CREATE TABLE standing (
    message      INTEGER NOT NULL,
    position     INTEGER NOT NULL,
    peer         INTEGER NOT NULL,
    -- See `Standing` in files.rs.
    state        INTEGER NOT NULL,
    PRIMARY KEY (message, position, peer)
) STRICT, WITHOUT ROWID;
