-- Keep confirmed misses across restarts and failed frame captures. Earlier workers
-- already attempted capture for jobs with a frame cooldown, including failed ones.
ALTER TABLE episode_repair ADD COLUMN tmdb_empty INTEGER NOT NULL DEFAULT 0;
UPDATE episode_repair SET tmdb_empty=1 WHERE frame_after>0;
