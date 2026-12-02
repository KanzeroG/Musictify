-- Every artist credited on a track, in order. tracks.artist_id is the primary (first) one.
CREATE TABLE track_credits (
    track_id   TEXT NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
    artist_id  TEXT NOT NULL REFERENCES artists(id),
    position   INTEGER NOT NULL,
    PRIMARY KEY (track_id, artist_id)
);
CREATE INDEX track_credits_artist ON track_credits(artist_id);

INSERT INTO track_credits (track_id, artist_id, position) SELECT id, artist_id, 0 FROM tracks;
