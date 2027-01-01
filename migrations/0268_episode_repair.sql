-- One bounded background worker owns the queue. No URLs or provider payloads are persisted.
CREATE TABLE episode_repair (
    item_id TEXT PRIMARY KEY REFERENCES media_items(id) ON DELETE CASCADE,
    first_at INTEGER NOT NULL,
    next_at INTEGER NOT NULL,
    failures INTEGER NOT NULL DEFAULT 0,
    frame_after INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX idx_episode_repair_due ON episode_repair(next_at, item_id);
CREATE TRIGGER trg_episode_repair_remove AFTER UPDATE OF removed_at, merged_into_item_id ON media_items
WHEN NEW.removed_at IS NOT NULL OR NEW.merged_into_item_id IS NOT NULL
BEGIN
    DELETE FROM episode_repair WHERE item_id=NEW.id;
END;
CREATE INDEX idx_episode_repair_discovery ON media_items(added_at DESC,id DESC)
WHERE item_type='EPISODE' AND removed_at IS NULL AND merged_into_item_id IS NULL AND has_available_source=1;
