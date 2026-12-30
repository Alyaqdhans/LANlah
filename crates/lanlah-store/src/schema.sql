-- Schema version 3.
--
-- `op` is the source of truth. `log`, `gone` and `expected` say how it hangs
-- together. Everything below is derived from it and could be rebuilt by replaying it,
-- except for the choices of the user.

-- Everybody who has ever been met or mentioned. The rest of the database refers to
-- people and conversations by the number `n`, which means nothing anywhere else.
CREATE TABLE peer (
    n            INTEGER PRIMARY KEY,
    id           BLOB    NOT NULL UNIQUE,
    -- JSON, so that fields can be added without a migration.
    profile      TEXT    NOT NULL DEFAULT '{}',
    preferences  TEXT    NOT NULL DEFAULT '{}',
    last_seen    INTEGER NOT NULL DEFAULT 0,
    address      TEXT,
    -- Their name as they have signed it, so that it can be passed on.
    nameplate    BLOB
) STRICT;

CREATE TABLE conversation (
    n            INTEGER PRIMARY KEY,
    id           BLOB    NOT NULL UNIQUE,
    -- The other person of a private conversation, NULL for groups.
    peer         INTEGER,
    owner        INTEGER,
    name         TEXT    NOT NULL DEFAULT '',
    emblem       TEXT    NOT NULL DEFAULT '',
    -- Time and author of the last change to name or emblem. Ties between
    -- simultaneous changes are broken by author so that everyone agrees.
    look_time    INTEGER NOT NULL DEFAULT 0,
    look_by      BLOB    NOT NULL DEFAULT x'',
    created      INTEGER NOT NULL DEFAULT 0,
    -- Time of the newest operation, which also drives the logical clock.
    latest       INTEGER NOT NULL DEFAULT 0,
    -- When something was last written in it, see dates.rs.
    active       INTEGER NOT NULL DEFAULT 0,
    read_up_to   INTEGER NOT NULL DEFAULT 0,
    -- What the user wants to be told about it: 0 is everything, 1 nothing, 2 only what is
    -- meant for them. Before 0.6.0, there was nothing but 0 and 1.
    muted        INTEGER NOT NULL DEFAULT 0,
    hidden       INTEGER NOT NULL DEFAULT 0,
    -- Entries up to this time were cleared by the user.
    cleared      INTEGER NOT NULL DEFAULT 0,
    -- For how many days the user wants to keep messages of this conversation. 0 is for
    -- ever, NULL is as everywhere else.
    keep         INTEGER,
    -- The highest number that others know of the user's own operations, as long as the user
    -- may have written some on another computer: -1 until anybody has said something about
    -- that, and NULL when nothing is in doubt. See `leap` in log.rs. Since version 0.6.0.
    claimed      INTEGER
) STRICT;

-- What has to be remembered for keeping order, see `keep.rs`. There is only one row.
CREATE TABLE upkeep (
    -- When the clock of this computer was last right, as far as anybody can tell.
    believed     INTEGER NOT NULL,
    -- Since when it has been saying something else.
    doubted      INTEGER,
    -- 1 if something was taken out of the index for searching, which only marks it there.
    -- 2 while all of that is being removed.
    remains      INTEGER NOT NULL,
    -- 1 if the user has taken their identity to another computer or has brought it here, and
    -- 2 if this has just happened, see `copy.rs`. Since version 0.6.0.
    is_shared    INTEGER NOT NULL DEFAULT 0
) STRICT;

INSERT INTO upkeep (believed, doubted, remains) VALUES (0, NULL, 0);

-- What is known about the clock of this computer, see `ClockNote` in dates.rs. There is at
-- most one row.
CREATE TABLE clock (
    time         INTEGER NOT NULL,
    shift        INTEGER NOT NULL,
    is_proven    INTEGER NOT NULL
) STRICT;

-- Signed operations. The header is spread over the columns, and `tail` is everything
-- behind it. What has been deleted has neither tail nor signature any more.
CREATE TABLE op (
    n            INTEGER PRIMARY KEY,
    id           BLOB    NOT NULL,
    conversation INTEGER NOT NULL,
    author       INTEGER NOT NULL,
    seq          INTEGER NOT NULL,
    -- Where it stands in the conversation, which is usually when it was written.
    time         INTEGER NOT NULL,
    -- When it was written, if that is something else. See dates.rs.
    date         INTEGER,
    -- Whether that is not known for sure.
    is_guess     INTEGER NOT NULL DEFAULT 0,
    -- See `kind` in log.rs. Everything above zero is an entry of the timeline.
    kind         INTEGER NOT NULL,
    -- The operation that it changes.
    target       BLOB,
    -- Whether it names those before it. Versions before 0.4.0 did not.
    is_linked    INTEGER NOT NULL,
    tail         BLOB    NOT NULL,
    signature    BLOB    NOT NULL,
    -- When it arrived here, and who has handed it over. NULL for what was written here, and
    -- for everything that is older than version 0.6.0, see `add_columns` in migrate.rs.
    arrived      INTEGER,
    via          INTEGER
) STRICT;

CREATE UNIQUE INDEX op_by_id ON op (id);
CREATE UNIQUE INDEX op_by_author ON op (conversation, author, seq);
CREATE INDEX op_by_time ON op (conversation, time);
CREATE INDEX op_by_date ON op (conversation, date) WHERE date IS NOT NULL;
CREATE INDEX op_guessed ON op (conversation, time) WHERE is_guess = 1;
CREATE INDEX op_by_target ON op (target) WHERE target IS NOT NULL;
CREATE INDEX op_unlinked ON op (conversation) WHERE is_linked = 0;
-- Who is in a group and what its rules are. There is little of that among many messages.
-- Versions before 0.8.0 use this one, and later ones those that `add_columns` in migrate.rs
-- adds.
CREATE INDEX op_about_group ON op (conversation, time) WHERE kind IN (2, 5, -1);

-- The newest operation of everybody. It is never forgotten, however old it is.
CREATE TABLE log (
    conversation INTEGER NOT NULL,
    author       INTEGER NOT NULL,
    seq          INTEGER NOT NULL,
    id           BLOB    NOT NULL,
    time         INTEGER NOT NULL,
    -- Whether another operation names it already.
    is_named     INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (conversation, author)
) STRICT, WITHOUT ROWID;

-- Stretches of numbers whose operations are not here any more. The operation right behind
-- such a stretch always is, and names the last one of it.
CREATE TABLE gone (
    conversation INTEGER NOT NULL,
    author       INTEGER NOT NULL,
    first        INTEGER NOT NULL,
    last         INTEGER NOT NULL,
    -- Fingerprint and time of the last one.
    id           BLOB    NOT NULL,
    time         INTEGER NOT NULL,
    -- Whether they were dropped here. Otherwise somebody else did not have them any more,
    -- and a third person still might.
    is_own       INTEGER NOT NULL,
    PRIMARY KEY (conversation, author, first)
) STRICT, WITHOUT ROWID;

-- Operations that others have seen and that have not arrived here.
CREATE TABLE expected (
    conversation INTEGER NOT NULL,
    id           BLOB    NOT NULL,
    -- When the operation was written that names it.
    time         INTEGER NOT NULL,
    PRIMARY KEY (conversation, id)
) STRICT, WITHOUT ROWID;

-- Where a chain does not hold.
CREATE TABLE flaw (
    conversation INTEGER NOT NULL,
    author       INTEGER NOT NULL,
    seq          INTEGER NOT NULL,
    -- See `Doubt` in log.rs.
    kind         INTEGER NOT NULL,
    time         INTEGER NOT NULL,
    PRIMARY KEY (conversation, author, seq, kind)
) STRICT, WITHOUT ROWID;

CREATE TABLE member (
    conversation INTEGER NOT NULL,
    peer         INTEGER NOT NULL,
    present      INTEGER NOT NULL,
    time         INTEGER NOT NULL,
    -- The ID and not the number, because everybody has to break ties in the same way.
    changed_by   BLOB    NOT NULL,
    PRIMARY KEY (conversation, peer)
) STRICT, WITHOUT ROWID;

-- What has happened to a message since it was written. Most have no row here.
CREATE TABLE state (
    message      INTEGER PRIMARY KEY,
    -- The operation with its newest text.
    edit         INTEGER,
    edited       INTEGER NOT NULL DEFAULT 0,
    deleted      INTEGER NOT NULL DEFAULT 0,
    pinned       INTEGER NOT NULL DEFAULT 0,
    pin_time     INTEGER NOT NULL DEFAULT 0,
    pin_by       BLOB    NOT NULL DEFAULT x''
) STRICT;

CREATE INDEX state_by_pin ON state (message) WHERE pinned = 1;

CREATE TABLE reaction (
    message      INTEGER NOT NULL,
    author       INTEGER NOT NULL,
    emoji        TEXT    NOT NULL,
    present      INTEGER NOT NULL,
    time         INTEGER NOT NULL,
    PRIMARY KEY (message, author, emoji)
) STRICT, WITHOUT ROWID;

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
    used         INTEGER NOT NULL,
    -- Which files of a folder the user wants to have, and how many bytes those have. NULL if
    -- that is all of them.
    picked       BLOB,
    picked_size  INTEGER,
    -- Whether all of those are here. The rest is paused then, so that versions before 0.7.0
    -- do not fetch it.
    is_settled   INTEGER NOT NULL DEFAULT 0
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

-- Trigrams match any part of a word in any language, which matters for Arabic
-- where prefixes attach to the word. The index knows neither the text nor where in it
-- something is, so whatever it finds has to be looked at again. That makes it a quarter
-- as large.
CREATE VIRTUAL TABLE message_text USING fts5 (
    text, tokenize = 'trigram', content = '', contentless_delete = 1, detail = 'none'
);

-- Otherwise deleting many messages would now and then take seconds. See `Store::shrink`.
INSERT INTO message_text (message_text, rank) VALUES ('deletemerge', 0);
