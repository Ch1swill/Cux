use super::super::plugin_platform::episode_tmdb_expired;
use super::*;

impl Database {
    /// Keyset walk of the live index. Skip queued episodes without touching their source paths.
    pub(crate) async fn discover_episode_repairs(
        &self,
        before: (i64, &str),
        now: i64,
    ) -> Result<Vec<(i64, String, String, i64)>, StorageError> {
        self.query_as(concat!(
            "WITH page AS MATERIALIZED (
                SELECT added_at,id,library_id,title,overview,premiere_date,parent_id,series_id,season_number FROM media_items
                WHERE item_type='EPISODE' AND removed_at IS NULL AND merged_into_item_id IS NULL
                  AND has_available_source=1 AND (added_at,id)<(?,?)
                ORDER BY added_at DESC,id DESC LIMIT 256)
             SELECT m.added_at,m.id,m.title,
               CASE WHEN l.is_enabled=0 OR l.realtime_metadata_auto_match_enabled=0
                  OR q.item_id IS NOT NULL OR NOT (coalesce(l.scraper_id,'') IN ('org.lux.tmdb','tmdb') OR EXISTS (
                   SELECT 1 FROM library_scrapers ls WHERE ls.library_id=l.id
                   AND ls.scraper_id IN ('org.lux.tmdb','tmdb'))) THEN 0
                 WHEN ", episode_tmdb_expired!(), " THEN
                     CASE WHEN EXISTS (SELECT 1 FROM item_images i WHERE i.item_id=m.id
                         AND i.image_type IN ('THUMB','FANART','POSTER')) THEN 0 ELSE 2 END
                 WHEN trim(coalesce(m.overview,''))='' OR NOT EXISTS (
                     SELECT 1 FROM item_images i WHERE i.item_id=m.id
                     AND i.image_type IN ('THUMB','FANART','POSTER')
                     AND upper(i.source) NOT IN ('FFMPEG','FFMPEG_FALLBACK','STRM_FFMPEG')) THEN 2
                 ELSE 1 END
             FROM page m JOIN libraries l ON l.id=m.library_id
             LEFT JOIN episode_repair q ON q.item_id=m.id
             ORDER BY m.added_at DESC,m.id DESC",
        ))
        .bind(before.0)
        .bind(before.1)
        .bind(now)
        .fetch_all(&self.pool)
        .await
        .map_err(self.sqlx_err())
    }

    pub(crate) async fn queue_episode_repairs(
        &self,
        ids: &[String],
        now: i64,
    ) -> Result<(), StorageError> {
        if ids.is_empty() {
            return Ok(());
        }
        self.query(
            "INSERT OR IGNORE INTO episode_repair(item_id,first_at,next_at)
             SELECT m.id, coalesce(t.first_attempt_at,?), ?
             FROM json_each(?) batch JOIN media_items m ON m.id=batch.value
             LEFT JOIN thumbnail_scraper_retries t ON t.item_id=m.id
             WHERE m.item_type='EPISODE' AND m.removed_at IS NULL AND m.merged_into_item_id IS NULL")
            .bind(now).bind(now).bind(serde_json::json!(ids).to_string())
            .execute(&self.pool).await.map_err(self.sqlx_err())?;
        Ok(())
    }

    pub(crate) async fn due_episode_repairs(
        &self,
        now: i64,
    ) -> Result<Vec<(String, i64, i64, i64)>, StorageError> {
        self.query_as(
            "SELECT q.item_id,q.first_at,q.failures,q.frame_after FROM episode_repair q
             JOIN media_items m ON m.id=q.item_id JOIN libraries l ON l.id=m.library_id
             WHERE q.next_at<=? AND l.is_enabled=1 AND l.realtime_metadata_auto_match_enabled=1
               AND (coalesce(l.scraper_id,'') IN ('org.lux.tmdb','tmdb') OR EXISTS (
                   SELECT 1 FROM library_scrapers ls WHERE ls.library_id=l.id
                   AND ls.scraper_id IN ('org.lux.tmdb','tmdb'))) AND m.has_available_source=1
               AND m.removed_at IS NULL AND m.merged_into_item_id IS NULL AND m.item_type='EPISODE'
               AND NOT EXISTS (SELECT 1 FROM metadata_reidentify_job_items j
                   WHERE j.item_id=m.id AND j.status IN ('PENDING','RUNNING'))
             ORDER BY (m.added_at>=?) DESC,
               EXISTS(SELECT 1 FROM user_series_next n WHERE n.next_item_id=m.id) DESC,
               EXISTS(SELECT 1 FROM user_item_state u WHERE u.item_id=m.id AND u.is_played=0 AND u.position_ticks>0) DESC,
               q.next_at,m.added_at DESC,m.id LIMIT 8")
             .bind(now).bind(now-86400).fetch_all(&self.pool).await.map_err(self.sqlx_err())
    }

    pub(crate) async fn mark_episode_tmdb_empty(&self, id: &str) -> Result<(), StorageError> {
        self.query("UPDATE episode_repair SET tmdb_empty=1 WHERE item_id=? AND tmdb_empty=0")
            .bind(id)
            .execute(&self.pool)
            .await
            .map(|_| ())
            .map_err(self.sqlx_err())
    }

    pub(crate) async fn finish_episode_repair(
        &self,
        id: &str,
        next: Option<i64>,
        failures: i64,
        frame_after: i64,
    ) -> Result<(), StorageError> {
        if let Some(at) = next {
            self.query(
                "UPDATE episode_repair SET next_at=?,failures=?,frame_after=? WHERE item_id=?",
            )
            .bind(at)
            .bind(failures)
            .bind(frame_after)
            .bind(id)
            .execute(&self.pool)
            .await
        } else {
            self.query("DELETE FROM episode_repair WHERE item_id=?")
                .bind(id)
                .execute(&self.pool)
                .await
        }
        .map_err(self.sqlx_err())?;
        Ok(())
    }

    pub(crate) async fn episode_repair_enabled(&self, id: &str) -> Result<bool, StorageError> {
        self.query_scalar::<i64>("SELECT EXISTS(SELECT 1 FROM media_items m JOIN libraries l ON l.id=m.library_id
            WHERE m.id=? AND m.item_type='EPISODE' AND m.removed_at IS NULL AND m.merged_into_item_id IS NULL
            AND m.has_available_source=1 AND l.is_enabled=1 AND l.realtime_metadata_auto_match_enabled=1
            AND (coalesce(l.scraper_id,'') IN ('org.lux.tmdb','tmdb') OR EXISTS (
                   SELECT 1 FROM library_scrapers ls WHERE ls.library_id=l.id
                   AND ls.scraper_id IN ('org.lux.tmdb','tmdb'))))")
            .bind(id).fetch_one(&self.pool).await.map(|v|v!=0).map_err(self.sqlx_err())
    }

    pub(crate) async fn episode_frame_source(
        &self,
        id: &str,
    ) -> Result<Option<(String, String, String, Option<String>)>, StorageError> {
        self.query_as("SELECT r.canonical_path,f.relative_path,s.source_kind,s.external_url
            FROM media_sources s JOIN filesystem_entries f ON f.id=s.filesystem_entry_id
            JOIN library_roots r ON r.id=f.library_root_id JOIN media_items m ON m.id=s.item_id AND m.library_id=r.library_id
            WHERE s.item_id=? AND s.source_kind IN ('LOCAL_FILE','STRM_URL') AND f.is_missing=0
              AND r.is_available=1 AND m.item_type='EPISODE' AND m.removed_at IS NULL
            ORDER BY s.is_default DESC,s.id LIMIT 1")
            .bind(id).fetch_optional(&self.pool).await.map_err(self.sqlx_err())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn episode_repair_cutoff_respects_each_season_and_calendar_months()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let db = Database::connect(&crate::config::Config {
            http_addr: "127.0.0.1:8097".parse()?,
            config_dir: dir.path().join("config"),
        })
        .await?;
        db.query(
            "INSERT INTO libraries(id,name,kind,scraper_id,realtime_metadata_auto_match_enabled)
                  VALUES('l','Show','SERIES','org.lux.tmdb',1)",
        )
        .execute(&db.pool)
        .await?;
        db.query("INSERT INTO media_items(id,library_id,item_type,title,sort_title,identification_status,premiere_date)
                  VALUES('show','l','SERIES','Show','show','LOCAL_CONFIRMED','2001-01-01')").execute(&db.pool).await?;
        db.query("INSERT INTO media_items(id,library_id,item_type,series_id,season_number,title,sort_title,identification_status,premiere_date)
                  VALUES('s1','l','SEASON','show',1,'S1','s1','LOCAL_CONFIRMED','2001-01-01'),
                        ('s2','l','SEASON','show',2,'S2','s2','LOCAL_CONFIRMED','2024-02-10')").execute(&db.pool).await?;
        db.query("INSERT INTO media_items(id,library_id,item_type,series_id,parent_id,season_number,title,sort_title,identification_status,has_available_source,added_at,premiere_date)
                  VALUES('old','l','EPISODE','show','s1',1,'Old','old','LOCAL_CONFIRMED',1,unixepoch('2024-02-01'),NULL),
                        ('new','l','EPISODE','show','s2',2,'New','new','LOCAL_CONFIRMED',1,1,'bad'),
                        ('leap','l','EPISODE','show','s1',1,'Leap','leap','LOCAL_CONFIRMED',1,1,'2023-08-31'),
                        ('added','l','EPISODE','show',NULL,3,'Added','added','LOCAL_CONFIRMED',1,unixepoch('2024-02-01'),NULL)")
            .execute(&db.pool).await?;
        let at = db
            .query_scalar::<i64>("SELECT unixepoch('2024-02-29 23:59:59')")
            .fetch_one(&db.pool)
            .await?;
        let rows = db.text_repair_page_at("", None, at).await?;
        let expired = |id: &str| {
            rows.iter()
                .find(|row| row.id == id)
                .map(|row| row.tmdb_expired)
        };
        assert_eq!(expired("old"), Some(1));
        assert_eq!(expired("new"), Some(0));
        assert_eq!(expired("added"), Some(0));
        assert_eq!(expired("leap"), Some(0));
        assert_eq!(
            db.text_repair_page_at("", Some("leap"), at + 1).await?[0].tmdb_expired,
            1
        );
        let page = db.discover_episode_repairs((at, ""), at).await?;
        assert_eq!(page.len(), 4);
        assert!(
            page.iter().all(|row| row.3 == 2),
            "old episodes still need frames"
        );
        db.close().await;
        Ok(())
    }

    #[tokio::test]
    async fn episode_repair_persists_and_skips_disabled_or_deleted_items()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let config = crate::config::Config {
            http_addr: "127.0.0.1:8097".parse()?,
            config_dir: dir.path().join("config"),
        };
        let db = Database::connect(&config).await?;
        db.query("INSERT INTO libraries(id,name,kind,scraper_id,realtime_metadata_auto_match_enabled) VALUES('s','Show','SERIES','org.lux.tmdb',1)").execute(&db.pool).await?;
        db.query("INSERT INTO media_items(id,library_id,item_type,title,sort_title,identification_status,has_available_source,added_at)
            VALUES('ep','s','EPISODE','第 11 集','e11','LOCAL_CONFIRMED',1,100)").execute(&db.pool).await?;
        assert_eq!(db.discover_episode_repairs((200, ""), 200).await?[0].3, 2);
        db.queue_episode_repairs(&["ep".into()], 200).await?;
        db.mark_episode_tmdb_empty("ep").await?;
        db.finish_episode_repair("ep", Some(300), 1, 400).await?;
        db.close().await;
        let db = Database::connect(&config).await?;
        db.queue_episode_repairs(&["ep".into()], 250).await?;
        assert_eq!(db.text_repair_page("", Some("ep")).await?[0].tmdb_empty, 1);
        assert!(db.due_episode_repairs(299).await?.is_empty());
        assert_eq!(
            db.due_episode_repairs(300).await?,
            [("ep".into(), 200, 1, 400)]
        );
        db.query("UPDATE libraries SET scraper_id='example.other'")
            .execute(&db.pool)
            .await?;
        assert!(!db.episode_repair_enabled("ep").await?);
        assert!(db.due_episode_repairs(300).await?.is_empty());
        assert_eq!(db.integrity_backfill_candidates(8000).await?.len(), 1);
        db.query("UPDATE libraries SET scraper_id='org.lux.tmdb'")
            .execute(&db.pool)
            .await?;
        assert!(db.integrity_backfill_candidates(8000).await?.is_empty());
        db.query("UPDATE libraries SET realtime_metadata_auto_match_enabled=0")
            .execute(&db.pool)
            .await?;
        assert!(db.due_episode_repairs(300).await?.is_empty());
        assert!(!db.episode_repair_enabled("ep").await?);
        assert!(db.episode_frame_source("ep").await?.is_none());
        db.query("UPDATE media_items SET removed_at=400")
            .execute(&db.pool)
            .await?;
        assert_eq!(
            db.query_scalar::<i64>("SELECT count(*) FROM episode_repair")
                .fetch_one(&db.pool)
                .await?,
            0
        );
        db.close().await;
        Ok(())
    }
}
