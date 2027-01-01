use super::*;
use crate::storage::{IntegrityIssue, IntegrityRow};

impl Database {
    // Pick a small batch from the index only, never walk the media filesystem.
    // A recently attempted title is ineligible even when the provider had no art.
    pub(crate) async fn integrity_backfill_candidates(
        &self,
        now: i64,
    ) -> Result<Vec<(String, String)>, StorageError> {
        self.query_as::<(String, String)>(
            "SELECT m.library_id, m.id
             FROM media_items m JOIN libraries l ON l.id=m.library_id
             WHERE l.is_enabled=1 AND l.realtime_metadata_auto_match_enabled=1
               AND trim(coalesce(l.scraper_id,''))<>''
               AND m.removed_at IS NULL AND m.merged_into_item_id IS NULL
               AND m.added_at < ?
               AND (m.item_type IN ('SEASON','SERIES') OR m.has_available_source=1)
               AND (
                 (m.item_type IN ('MOVIE','SERIES') AND trim(coalesce(m.overview,''))='')
                 OR (m.item_type='EPISODE' AND NOT (l.scraper_id IN ('org.lux.tmdb','tmdb') OR EXISTS (
                   SELECT 1 FROM library_scrapers ls WHERE ls.library_id=l.id
                   AND ls.scraper_id IN ('org.lux.tmdb','tmdb')))
                     AND (trim(coalesce(m.overview,''))='' OR NOT EXISTS (
                       SELECT 1 FROM item_images i WHERE i.item_id=m.id AND i.image_type IN ('THUMB','FANART'))))
                 OR (m.item_type IN ('MOVIE','SERIES','SEASON') AND NOT EXISTS (
                      SELECT 1 FROM item_images i WHERE i.item_id=m.id AND i.image_type='POSTER'))
               )
               AND NOT EXISTS (SELECT 1 FROM metadata_reidentify_job_items j
                    WHERE j.item_id=m.id AND (j.updated_at>=? OR j.status IN ('PENDING','RUNNING')))
             ORDER BY m.added_at DESC, m.id LIMIT 12",
        )
        .bind(now - 3600)
        .bind(now - 7 * 86400)
        .fetch_all(&self.pool)
        .await
        .map_err(self.sqlx_err())
    }

    pub(crate) async fn integrity_coverage(
        &self,
        library: &str,
    ) -> Result<(i64, i64), StorageError> {
        self.query_as::<(i64,i64)>("SELECT count(*), count(CASE WHEN EXISTS
            (SELECT 1 FROM media_streams t WHERE t.media_source_id=s.id AND t.stream_type='VIDEO' AND t.is_external=0)
            THEN 1 END) FROM media_sources s JOIN media_items m ON m.id=s.item_id
            JOIN libraries l ON m.library_id=l.id JOIN filesystem_entries f ON f.id=s.filesystem_entry_id
            WHERE l.is_enabled=1 AND m.removed_at IS NULL AND m.merged_into_item_id IS NULL AND f.is_missing=0
            AND s.source_kind='STRM_URL' AND (?='' OR m.library_id=?)")
            .bind(library).bind(library).fetch_one(&self.pool).await.map_err(self.sqlx_err())
    }

    pub(crate) async fn integrity_rows(
        &self,
        issue: IntegrityIssue,
        library: &str,
        offset: i64,
        limit: i64,
    ) -> Result<Vec<IntegrityRow>, StorageError> {
        // Only fixed expressions selected by the enum enter the statement. One row per
        // affected title, except for tracks, which belong to a particular edition.
        let sources = matches!(issue, IntegrityIssue::Media | IntegrityIssue::Subtitle);
        let (source, join) = if sources {
            (
                "s.id",
                "JOIN media_sources s ON s.item_id=m.id JOIN filesystem_entries f ON f.id=s.filesystem_entry_id AND f.is_missing=0",
            )
        } else {
            ("CAST(NULL AS TEXT)", "")
        };
        let condition = match issue {
            IntegrityIssue::Poster => "m.item_type IN ('MOVIE','SERIES','SEASON') AND NOT EXISTS (SELECT 1 FROM item_images i WHERE i.item_id=m.id AND i.image_type='POSTER')",
            IntegrityIssue::Still => "m.item_type='EPISODE' AND NOT EXISTS (SELECT 1 FROM item_images i WHERE i.item_id=m.id AND i.image_type IN ('THUMB','FANART') AND upper(i.source) NOT IN ('FFMPEG','STRM_FFMPEG','FFMPEG_FALLBACK'))",
            IntegrityIssue::Overview => "m.item_type IN ('MOVIE','SERIES','EPISODE') AND trim(coalesce(m.overview,''))=''",
            IntegrityIssue::Title => "m.item_type='EPISODE' AND length(trim(m.title))<=32",
            IntegrityIssue::Avatar => "m.item_type IN ('SERIES','MOVIE')",
            IntegrityIssue::Media => "s.source_kind='STRM_URL' AND NOT EXISTS (SELECT 1 FROM media_streams t WHERE t.media_source_id=s.id AND t.stream_type='VIDEO' AND t.is_external=0)",
            IntegrityIssue::Subtitle => "EXISTS (SELECT 1 FROM media_streams t WHERE t.media_source_id=s.id AND t.stream_type='VIDEO' AND t.is_external=0)
                AND NOT EXISTS (SELECT 1 FROM media_streams t WHERE t.media_source_id=s.id AND t.stream_type='SUBTITLE')",
            IntegrityIssue::Failed => "(SELECT j.status FROM metadata_reidentify_job_items j WHERE j.item_id=m.id ORDER BY j.updated_at DESC,j.job_id DESC LIMIT 1)='FAILED'",
        };
        let sql = format!(
            "SELECT m.id,m.title,m.item_type,l.name AS library, p.title AS series,
            m.season_number,m.episode_number,{source} AS source_id
            FROM media_items m JOIN libraries l ON l.id=m.library_id
            LEFT JOIN media_items p ON p.id=m.series_id {join}
            WHERE l.is_enabled=1 AND m.removed_at IS NULL AND m.merged_into_item_id IS NULL
            AND (?='' OR m.library_id=?) AND {condition}
            ORDER BY m.added_at DESC,m.id,source_id LIMIT ? OFFSET ?"
        );
        self.query_as::<IntegrityRow>(sqlx::AssertSqlSafe(sql))
            .bind(library)
            .bind(library)
            .bind(limit.clamp(1, 101))
            .bind(offset)
            .fetch_all(&self.pool)
            .await
            .map_err(self.sqlx_err())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn integrity_filters_and_paginates_live_items() -> Result<(), Box<dyn std::error::Error>>
    {
        let dir = tempfile::tempdir()?;
        let db = Database::connect(&crate::config::Config {
            http_addr: "127.0.0.1:8097".parse()?,
            config_dir: dir.path().join("config"),
        })
        .await?;
        db.query("INSERT INTO libraries (id,name,kind) VALUES ('lib','Movies','MOVIE')")
            .execute(&db.pool)
            .await?;
        db.query("INSERT INTO media_items(id,library_id,item_type,title,sort_title,identification_status)
            VALUES ('a','lib','MOVIE','A','a','LOCAL_CONFIRMED'),('b','lib','MOVIE','B','b','LOCAL_CONFIRMED')").execute(&db.pool).await?;
        use IntegrityIssue::*;
        for issue in [Still, Title, Media, Subtitle, Failed] {
            assert!(db.integrity_rows(issue, "", 0, 10).await?.is_empty());
        }
        for issue in [Avatar, Poster, Overview] {
            assert_eq!(db.integrity_rows(issue, "lib", 1, 1).await?[0].id, "b");
            assert!(db.integrity_rows(issue, "other", 0, 1).await?.is_empty());
        }
        assert_eq!(db.integrity_coverage("").await?, (0, 0));
        let now = time::OffsetDateTime::now_utc().unix_timestamp();
        db.query("UPDATE media_items SET added_at=?, has_available_source=1")
            .bind(now - 7200)
            .execute(&db.pool)
            .await?;
        assert!(db.integrity_backfill_candidates(now).await?.is_empty());
        db.query("UPDATE libraries SET realtime_metadata_auto_match_enabled=1, scraper_id='test'")
            .execute(&db.pool)
            .await?;
        assert_eq!(db.integrity_backfill_candidates(now).await?.len(), 2);
        db.query("INSERT INTO metadata_reidentify_jobs(id,status) VALUES('job','COMPLETED')")
            .execute(&db.pool)
            .await?;
        db.query("INSERT INTO metadata_reidentify_job_items(job_id,item_id,status) VALUES('job','a','COMPLETED')").execute(&db.pool).await?;
        assert_eq!(
            db.integrity_backfill_candidates(now).await?,
            vec![("lib".to_string(), "b".to_string())]
        );
        db.close().await;
        Ok(())
    }
}
