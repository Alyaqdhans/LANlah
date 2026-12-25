-- Schema version 1.
--
-- `op` is the source of truth. Everything below it is derived from the log and
-- could be rebuilt by replaying it.

CREATE TABLE op (
    id           BLOB    NOT NULL PRIMARY KEY,
    conversation BLOB    NOT NULL,
    author       BLOB    NOT NULL,
    seq          INTEGER NOT NULL,
    time         INTEGER NOT NULL,
    target       BLOB,
    signed       BLOB    NOT NULL,
    UNIQUE (conversation, author, seq)
) STRICT, WITHOUT ROWID;

CREATE INDEX op_by_time ON op (conversation, time);
CREATE INDEX op_by_target ON op (target) WHERE target IS NOT NULL;

CREATE TABLE conversation (
    id           BLOB    NOT NULL PRIMARY KEY,
    -- The other person of a direct conversation, NULL for groups.
    peer         BLOB,
    owner        BLOB,
    name         TEXT    NOT NULL DEFAULT '',
    emblem       TEXT    NOT NULL DEFAULT '',
    -- Time and author of the last change to name or emblem. Ties between
    -- simultaneous changes are broken by author so that everyone agrees.
    look_time    INTEGER NOT NULL DEFAULT 0,
    look_by      BLOB    NOT NULL DEFAULT x'',
    created      INTEGER NOT NULL DEFAULT 0,
    -- Time of the newest operation, which also drives the logical clock.
    latest       INTEGER NOT NULL DEFAULT 0,
    read_up_to   INTEGER NOT NULL DEFAULT 0,
    muted        INTEGER NOT NULL DEFAULT 0,
    hidden       INTEGER NOT NULL DEFAULT 0,
    -- Entries up to this time were cleared by the user.
    cleared      INTEGER NOT NULL DEFAULT 0
) STRICT, WITHOUT ROWID;

CREATE TABLE member (
    conversation BLOB    NOT NULL,
    peer         BLOB    NOT NULL,
    present      INTEGER NOT NULL,
    time         INTEGER NOT NULL,
    changed_by   BLOB    NOT NULL,
    PRIMARY KEY (conversation, peer)
) STRICT, WITHOUT ROWID;

CREATE TABLE message (
    n            INTEGER PRIMARY KEY,
    id           BLOB    NOT NULL UNIQUE,
    conversation BLOB    NOT NULL,
    author       BLOB    NOT NULL,
    time         INTEGER NOT NULL,
    -- Encoded `Body` for things that happened to the group, NULL for messages.
    event        BLOB,
    text         TEXT    NOT NULL DEFAULT '',
    reply_to     BLOB,
    attachments  BLOB,
    edited       INTEGER NOT NULL DEFAULT 0,
    deleted      INTEGER NOT NULL DEFAULT 0,
    pinned       INTEGER NOT NULL DEFAULT 0,
    pin_time     INTEGER NOT NULL DEFAULT 0,
    pin_by       BLOB    NOT NULL DEFAULT x''
) STRICT;

CREATE INDEX message_by_time ON message (conversation, time);

CREATE TABLE reaction (
    message      BLOB    NOT NULL,
    author       BLOB    NOT NULL,
    emoji        TEXT    NOT NULL,
    present      INTEGER NOT NULL,
    time         INTEGER NOT NULL,
    PRIMARY KEY (message, author, emoji)
) STRICT, WITHOUT ROWID;

-- Trigrams match any part of a word in any language, which matters for Arabic
-- where prefixes attach to the word.
CREATE VIRTUAL TABLE message_text USING fts5 (text, tokenize = 'trigram');

CREATE TABLE peer (
    id           BLOB    NOT NULL PRIMARY KEY,
    -- JSON, so that fields can be added without a migration.
    profile      TEXT    NOT NULL DEFAULT '{}',
    preferences  TEXT    NOT NULL DEFAULT '{}',
    last_seen    INTEGER NOT NULL DEFAULT 0,
    address      TEXT
) STRICT, WITHOUT ROWID;
