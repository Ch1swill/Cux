use super::*;
use std::time::{Duration, Instant};
static MAINTENANCE_RUNNING: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Maximum number of tables one maintenance round may touch. Keeps the daily
/// pass bounded even on libraries with many large tables.
const MAX_MAINTENANCE_TABLES: usize = 12;
/// Default daily period, in seconds.
pub const DEFAULT_MAINTENANCE_INTERVAL_SECONDS: u64 = 86_400;
/// Default delay before the first round, so startup work owns the first minutes.
pub const DEFAULT_MAINTENANCE_INITIAL_DELAY_SECONDS: u64 = 600;

/// SQLite never reclaims free pages on its own. A full `VACUUM` rewrites the
/// whole database, so only run it when the freelist is both large in absolute
/// terms and a meaningful share of the file.
const SQLITE_VACUUM_MIN_FREELIST_PAGES: i64 = 256;
const SQLITE_VACUUM_MIN_FREELIST_PERCENT: i64 = 5;
/// `PRAGMA auto_vacuum` value for incremental mode. Only databases created by this
/// build reserve it; older databases stay at 0 until an operator runs a full VACUUM.
const SQLITE_AUTO_VACUUM_INCREMENTAL: i64 = 2;
/// Pages truncated per incremental step. Small steps keep the write lock short even
/// when a deletion of a whole library freed hundreds of thousands of pages.
const SQLITE_INCREMENTAL_VACUUM_PAGES_PER_STEP: i64 = 2_048;

const MAINTENANCE_ENV: &str = "LUX_DATABASE_MAINTENANCE";
const MAINTENANCE_INTERVAL_ENV: &str = "LUX_DATABASE_MAINTENANCE_INTERVAL_SECONDS";
const MAINTENANCE_INITIAL_DELAY_ENV: &str = "LUX_DATABASE_MAINTENANCE_INITIAL_DELAY_SECONDS";
/// A full SQLite `VACUUM` rewrites the entire file and holds the write lock for the
/// whole rewrite, so the default budget stays short. Operators who accept the lock
/// for an offline compaction can raise it.
const SQLITE_VACUUM_TIMEOUT_ENV: &str = "LUX_SQLITE_VACUUM_TIMEOUT_SECONDS";
const DEFAULT_SQLITE_VACUUM_TIMEOUT_SECONDS: u64 = 120;

/// One table selected for maintenance.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MaintenanceCandidate {
    pub table: String,
    pub dead_tuples: i64,
    pub live_tuples: i64,
    pub statistics_trusted: bool,
}

/// Outcome of one maintenance round.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct MaintenanceReport {
    pub vacuumed: Vec<String>,
    pub skipped_untrusted: Vec<String>,
    pub skipped_below_threshold: Vec<String>,
    pub failed: Vec<String>,
}

impl MaintenanceCandidate {
    pub fn can_be_evaluated(&self) -> bool {
        self.statistics_trusted
    }

    /// SQLite candidate: `dead_tuples` stores freelist pages and
    /// `live_tuples` stores total pages. A handful of freelist pages is not
    /// worth rewriting a multi-gigabyte file.
    pub fn sqlite_freelist_worth_vacuum(&self) -> bool {
        self.statistics_trusted
            && self.dead_tuples >= SQLITE_VACUUM_MIN_FREELIST_PAGES
            && self.live_tuples > 0
            && self.dead_tuples.saturating_mul(100)
                >= self
                    .live_tuples
                    .saturating_mul(SQLITE_VACUUM_MIN_FREELIST_PERCENT)
    }
}

/// Maintenance is on unless explicitly disabled.
/// Resolves the SQLite maintenance budget. Invalid or empty input falls back to the
/// default rather than disabling the bound.
pub(crate) fn resolve_sqlite_vacuum_timeout(configured: Option<&str>) -> Duration {
    let seconds = configured
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .and_then(|value| value.parse::<u64>().ok())
        .filter(|value| *value > 0)
        .unwrap_or(DEFAULT_SQLITE_VACUUM_TIMEOUT_SECONDS);
    Duration::from_secs(seconds)
}

fn sqlite_vacuum_timeout() -> Duration {
    resolve_sqlite_vacuum_timeout(std::env::var(SQLITE_VACUUM_TIMEOUT_ENV).ok().as_deref())
}

pub fn maintenance_enabled() -> bool {
    match std::env::var(MAINTENANCE_ENV) {
        Ok(value) => !matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "0" | "false" | "off" | "no"
        ),
        Err(_) => true,
    }
}

/// Daily period in seconds; `0` disables the schedule. Invalid input falls back
/// to the default rather than disabling maintenance silently.
pub fn maintenance_interval_seconds() -> u64 {
    std::env::var(MAINTENANCE_INTERVAL_ENV)
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .unwrap_or(DEFAULT_MAINTENANCE_INTERVAL_SECONDS)
}

pub fn maintenance_initial_delay_seconds() -> u64 {
    std::env::var(MAINTENANCE_INITIAL_DELAY_ENV)
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .unwrap_or(DEFAULT_MAINTENANCE_INITIAL_DELAY_SECONDS)
}

impl Database {
    /// Skip maintenance while a scan or metadata job is active.
    async fn maintenance_scan_in_progress(&self) -> Result<bool, StorageError> {
        let active: i64 = self
            .query_scalar(
                "SELECT CASE WHEN EXISTS(
                    SELECT 1 FROM scan_jobs WHERE status IN ('PENDING', 'RUNNING')
                ) OR EXISTS(
                    SELECT 1 FROM metadata_reidentify_jobs WHERE status IN ('PENDING', 'RUNNING')
                ) THEN 1 ELSE 0 END",
            )
            .fetch_one(&self.pool)
            .await
            .map_err(self.sqlx_err())?;
        Ok(active != 0)
    }

    /// Whether a client is watching right now.
    ///
    /// A full `VACUUM` rewrites the file while holding the write lock, and playback progress is
    /// persisted every few seconds, so a round that starts during playback competes with the one
    /// write a user notices immediately -- the resume position of the film they are watching.
    async fn active_playback_in_progress(&self) -> Result<bool, StorageError> {
        let query = format!(
            "SELECT CASE WHEN EXISTS(
                 SELECT 1 FROM playback_sessions
                 WHERE state IN ('PLAYING', 'PAUSED')
                   AND last_event_at > unixepoch() - {PLAYBACK_SESSION_STALE_AFTER_SECONDS}
             ) OR EXISTS(
                 SELECT 1 FROM web_playback_sessions
                 WHERE state = 'ACTIVE'
                   AND last_heartbeat_at > unixepoch() - {PLAYBACK_SESSION_STALE_AFTER_SECONDS}
                   AND expires_at >= unixepoch()
             ) THEN 1 ELSE 0 END"
        );
        let active: i64 = self
            .query_scalar(sqlx::AssertSqlSafe(query))
            .fetch_one(&self.pool)
            .await
            .map_err(self.sqlx_err())?;
        Ok(active != 0)
    }

    async fn maintenance_candidates(&self) -> Result<Vec<MaintenanceCandidate>, StorageError> {
        self.sqlite_maintenance_candidates().await
    }

    async fn sqlite_maintenance_candidates(
        &self,
    ) -> Result<Vec<MaintenanceCandidate>, StorageError> {
        let freelist: i64 = self
            .query_scalar("PRAGMA freelist_count")
            .fetch_one(&self.pool)
            .await
            .map_err(self.sqlx_err())?;
        let page_count: i64 = self
            .query_scalar("PRAGMA page_count")
            .fetch_one(&self.pool)
            .await
            .map_err(self.sqlx_err())?;
        // SQLite tracks no per-table dead tuples. Model the database-wide
        // freelist as one synthetic candidate so the round can run `VACUUM` when
        // enough pages are reclaimable, and skip it otherwise.
        let candidate = MaintenanceCandidate {
            table: "sqlite-main".to_owned(),
            dead_tuples: freelist,
            live_tuples: page_count,
            statistics_trusted: freelist > 0 && page_count > 0,
        };
        Ok(candidate
            .sqlite_freelist_worth_vacuum()
            .then_some(candidate)
            .into_iter()
            .collect())
    }

    async fn sqlite_auto_vacuum_mode(&self) -> Result<i64, StorageError> {
        self.query_scalar("PRAGMA auto_vacuum")
            .fetch_one(&self.pool)
            .await
            .map_err(self.sqlx_err())
    }

    /// Returns free pages to the filesystem in bounded steps. Incremental vacuum only
    /// truncates what sits at the tail of the file, so it stops as soon as a step no
    /// longer shrinks the freelist instead of spinning.
    async fn run_sqlite_incremental_vacuum(
        &self,
        table: &str,
        report: &mut MaintenanceReport,
    ) -> bool {
        let deadline = Instant::now() + sqlite_vacuum_timeout();
        loop {
            let freelist = match self.sqlite_freelist_count().await {
                Ok(freelist) => freelist,
                Err(error) => {
                    tracing::warn!(%error, table, "sqlite incremental vacuum could not read the freelist");
                    report.failed.push(table.to_owned());
                    return false;
                }
            };
            if freelist <= 0 {
                report.vacuumed.push(table.to_owned());
                return true;
            }
            if Instant::now() >= deadline {
                tracing::warn!(
                    table,
                    freelist,
                    "sqlite incremental vacuum stopped at its time budget"
                );
                report.failed.push(table.to_owned());
                return false;
            }
            let statement =
                format!("PRAGMA incremental_vacuum({SQLITE_INCREMENTAL_VACUUM_PAGES_PER_STEP})");
            if let Err(error) = self
                .query(sqlx::AssertSqlSafe(statement))
                .execute(&self.pool)
                .await
            {
                tracing::warn!(%error, table, "sqlite incremental vacuum failed");
                report.failed.push(table.to_owned());
                return false;
            }
            let remaining = self.sqlite_freelist_count().await.unwrap_or(freelist);
            if remaining >= freelist {
                // Only live pages sit at the tail now; a full VACUUM would be needed to
                // move them, and that is an offline decision.
                report.vacuumed.push(table.to_owned());
                return true;
            }
        }
    }

    async fn sqlite_freelist_count(&self) -> Result<i64, StorageError> {
        self.query_scalar("PRAGMA freelist_count")
            .fetch_one(&self.pool)
            .await
            .map_err(self.sqlx_err())
    }

    async fn run_maintenance_vacuum(&self, table: &str, report: &mut MaintenanceReport) -> bool {
        {
            if self.sqlite_auto_vacuum_mode().await.unwrap_or_default()
                == SQLITE_AUTO_VACUUM_INCREMENTAL
            {
                return self.run_sqlite_incremental_vacuum(table, report).await;
            }
            match tokio::time::timeout(
                sqlite_vacuum_timeout(),
                self.query("VACUUM").execute(&self.pool),
            )
            .await
            {
                Ok(Ok(_)) => {
                    report.vacuumed.push(table.to_owned());
                    true
                }
                Ok(Err(error)) => {
                    tracing::warn!(%error, table, "sqlite vacuum failed");
                    report.failed.push(table.to_owned());
                    false
                }
                Err(_) => {
                    tracing::warn!(
                        table,
                        "sqlite vacuum timed out; this database predates incremental                              auto-vacuum, so reclaiming the space needs an offline VACUUM"
                    );
                    report.failed.push(table.to_owned());
                    false
                }
            }
        }
    }
}

/// Statistics refresh outcomes. Every skip is a deliberate decision, not a failure.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SqliteStatisticsRefresh {
    /// Statistics existed already; the planner was told to check whether they still fit.
    Optimized,
    /// The database had never been analyzed, so a full `ANALYZE` ran.
    Analyzed,
    /// No catalog rows yet. Statistics taken on an empty database teach the planner that every
    /// table has a single row, which it then plans full scans for long after the library filled up.
    SkippedEmpty,
    /// A scan or metadata job owns the database; describing it mid-flight would sample a shape
    /// that is about to change.
    SkippedBusy,
}

/// `ANALYZE` reads every indexed row. A library that needs much longer than this is better served
/// by a partial sample than by holding the write lock for minutes.
const SQLITE_ANALYZE_TIMEOUT: Duration = Duration::from_secs(120);
/// `PRAGMA optimize` is bounded by `analysis_limit` on each connection, yet a busy writer or a
/// large index check must still yield promptly instead of stalling the statistics worker.
const SQLITE_OPTIMIZE_TIMEOUT: Duration = Duration::from_secs(10);
/// Statistics refresh cadence. `PRAGMA optimize` is usually a no-op, so this stays cheap enough
/// to run far more often than the daily maintenance round that reclaims space.
const STATISTICS_REFRESH_INTERVAL: Duration = Duration::from_secs(900);
const STATISTICS_REFRESH_INITIAL_DELAY: Duration = Duration::from_secs(10);

impl Database {
    /// Keeps `sqlite_stat1` describing the catalog the planner actually sees.
    ///
    /// Without statistics SQLite falls back to fixed selectivity guesses, which is exactly the
    /// wrong input for the composite indexes the catalog relies on (`library_id` + `removed_at` +
    /// `has_available_source` and friends are anything but uniform).
    ///
    /// The first pass after a library appears runs a bounded `ANALYZE` (`analysis_limit = 1000`);
    /// later passes only run `PRAGMA optimize`, which decides for itself whether any table grew
    /// enough to be worth re-sampling. The `analysis_limit` is read, updated, used for `ANALYZE`,
    /// and restored on the same pooled connection so it never leaks across connections.
    pub async fn refresh_query_statistics(&self) -> Result<SqliteStatisticsRefresh, StorageError> {
        let _refresh_guard = acquire_write_lock_without_outbox_signal(
            &self.statistics_refresh_lock,
            "sqlite_statistics",
        )
        .await;
        if self.maintenance_scan_in_progress().await? {
            return Ok(SqliteStatisticsRefresh::SkippedBusy);
        }
        let has_items: i64 = self
            .query_scalar("SELECT EXISTS(SELECT 1 FROM media_items)")
            .fetch_one(&self.pool)
            .await
            .map_err(self.sqlx_err())?;
        if has_items == 0 {
            return Ok(SqliteStatisticsRefresh::SkippedEmpty);
        }
        let analyzed: i64 = self
            .query_scalar(
                "SELECT EXISTS(
                     SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'sqlite_stat1')",
            )
            .fetch_one(&self.pool)
            .await
            .map_err(self.sqlx_err())?;
        if analyzed == 0 {
            self.analyze_catalog().await?;
            return Ok(SqliteStatisticsRefresh::Analyzed);
        }
        self.run_sqlite_optimize_with_timeout(SQLITE_OPTIMIZE_TIMEOUT)
            .await?;
        Ok(SqliteStatisticsRefresh::Optimized)
    }

    async fn run_sqlite_optimize_with_timeout(
        &self,
        timeout: Duration,
    ) -> Result<bool, StorageError> {
        match tokio::time::timeout(timeout, self.query("PRAGMA optimize").execute(&self.pool)).await
        {
            Ok(Ok(_)) => Ok(true),
            Ok(Err(source)) => Err(self.storage_error(source)),
            Err(_) => {
                tracing::warn!(
                    timeout_ms = u64::try_from(timeout.as_millis()).unwrap_or(u64::MAX),
                    "sqlite PRAGMA optimize timed out; continuing with existing statistics"
                );
                Ok(false)
            }
        }
    }

    /// Re-describes the catalog after a bulk change such as a completed scan or import.
    ///
    /// The periodic pass only runs `PRAGMA optimize`, which can leave a freshly scanned 60k-item
    /// library without statistics until the next 15-minute tick. The planner then falls back to
    /// fixed selectivity guesses and some catalog queries degrade by orders of magnitude
    /// (measured: a per-library "latest" selection taking 14 s instead of 2 ms). This pass is
    /// bounded by the same timeout and skips while a scan still owns the database.
    pub async fn refresh_query_statistics_after_bulk_change(
        &self,
    ) -> Result<SqliteStatisticsRefresh, StorageError> {
        let _refresh_guard = acquire_write_lock_without_outbox_signal(
            &self.statistics_refresh_lock,
            "sqlite_statistics",
        )
        .await;
        if self.maintenance_scan_in_progress().await? {
            return Ok(SqliteStatisticsRefresh::SkippedBusy);
        }
        let has_items: i64 = self
            .query_scalar("SELECT EXISTS(SELECT 1 FROM media_items)")
            .fetch_one(&self.pool)
            .await
            .map_err(self.sqlx_err())?;
        if has_items == 0 {
            return Ok(SqliteStatisticsRefresh::SkippedEmpty);
        }
        self.analyze_catalog().await?;
        Ok(SqliteStatisticsRefresh::Analyzed)
    }

    /// Runs [`Self::refresh_query_statistics_after_bulk_change`] in the background after a scan.
    pub fn spawn_bulk_change_statistics_refresh(&self) {
        if !maintenance_enabled() {
            return;
        }
        let database = self.clone();
        tokio::spawn(async move {
            match database.refresh_query_statistics_after_bulk_change().await {
                Ok(outcome) => {
                    tracing::debug!(?outcome, "post-scan query statistics refresh finished");
                }
                Err(error) => {
                    tracing::warn!(%error, "post-scan query statistics refresh failed");
                }
            }
        });
    }

    async fn analyze_catalog(&self) -> Result<(), StorageError> {
        let mut conn = self.pool.acquire().await.map_err(self.sqlx_err())?;
        let previous: Option<i64> = self
            .query_scalar("PRAGMA analysis_limit")
            .fetch_optional(&mut *conn)
            .await
            .map_err(self.sqlx_err())?;
        self.query("PRAGMA analysis_limit = 1000")
            .execute(&mut *conn)
            .await
            .map_err(self.sqlx_err())?;
        let analyzed = tokio::time::timeout(
            SQLITE_ANALYZE_TIMEOUT,
            self.query("ANALYZE").execute(&mut *conn),
        )
        .await;
        if let Some(limit) = previous {
            // Restore on the exact same connection before returning it to the pool.
            let restore = format!("PRAGMA analysis_limit = {limit}");
            let _ = self
                .query_dynamic(sqlx::AssertSqlSafe(restore))
                .execute(&mut *conn)
                .await;
        }
        drop(conn);
        match analyzed {
            Ok(Ok(_)) => {
                tracing::info!("analyzed sqlite catalog statistics");
                Ok(())
            }
            Ok(Err(source)) => Err(StorageError::Sqlx {
                path: self.path.clone(),
                source,
            }),
            Err(_) => {
                tracing::warn!(
                    timeout_seconds = SQLITE_ANALYZE_TIMEOUT.as_secs(),
                    "sqlite ANALYZE did not finish in time; keeping the statistics it wrote"
                );
                Ok(())
            }
        }
    }

    /// Keeps query statistics fresh between maintenance rounds.
    ///
    /// Separate from the space-reclaiming round on purpose: that one runs daily and skips whole
    /// scans, while a fresh library needs statistics within minutes of its first scan.
    pub fn spawn_query_statistics_refresh(&self) {
        if !maintenance_enabled() {
            tracing::info!("query statistics refresh disabled with database maintenance");
            return;
        }
        let database = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep(STATISTICS_REFRESH_INITIAL_DELAY).await;
            let mut ticker = tokio::time::interval(STATISTICS_REFRESH_INTERVAL);
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                ticker.tick().await;
                if let Err(error) = database.refresh_query_statistics().await {
                    tracing::warn!(%error, "refreshing query statistics failed");
                }
            }
        });
    }
}

impl Database {
    /// Starts the delayed, daily maintenance loop. No-op when disabled so
    /// operators can turn it off without a restart of dependent services.
    pub fn spawn_database_maintenance(&self) {
        if !maintenance_enabled() {
            tracing::info!("database maintenance disabled by configuration");
            return;
        }
        let interval_seconds = maintenance_interval_seconds();
        if interval_seconds == 0 {
            tracing::info!("database maintenance schedule disabled");
            return;
        }
        let database = self.clone();
        tokio::spawn(async move {
            let initial_delay = Duration::from_secs(maintenance_initial_delay_seconds());
            tokio::time::sleep(initial_delay).await;
            loop {
                let report = database.run_database_maintenance_round().await;
                if !report.vacuumed.is_empty() || !report.failed.is_empty() {
                    tracing::info!(
                        vacuumed = report.vacuumed.len(),
                        skipped_untrusted = report.skipped_untrusted.len(),
                        skipped_below_threshold = report.skipped_below_threshold.len(),
                        failed = report.failed.len(),
                        "database maintenance round finished"
                    );
                }
                tokio::time::sleep(Duration::from_secs(interval_seconds)).await;
            }
        });
    }

    pub(crate) async fn run_post_retention_maintenance(&self) {
        if !maintenance_enabled() || maintenance_interval_seconds() == 0 {
            return;
        }
        let report = self.run_database_maintenance_round().await;
        if !report.vacuumed.is_empty() || !report.failed.is_empty() {
            tracing::info!(
                vacuumed = report.vacuumed.len(),
                skipped_untrusted = report.skipped_untrusted.len(),
                skipped_below_threshold = report.skipped_below_threshold.len(),
                failed = report.failed.len(),
                "post-retention database maintenance round finished"
            );
        }
    }

    /// Runs one bounded maintenance round. Refuses to start when another round
    /// is in flight, and defers to scanning work so the maintenance pass never
    /// competes with an active scan.
    pub async fn run_database_maintenance_round(&self) -> MaintenanceReport {
        if MAINTENANCE_RUNNING.swap(true, std::sync::atomic::Ordering::AcqRel) {
            tracing::debug!("database maintenance round already running");
            return MaintenanceReport::default();
        }
        let report = self.perform_maintenance_round().await;
        MAINTENANCE_RUNNING.store(false, std::sync::atomic::Ordering::Release);
        report
    }

    async fn perform_maintenance_round(&self) -> MaintenanceReport {
        let mut report = MaintenanceReport::default();
        match self.maintenance_scan_in_progress().await {
            Ok(true) => {
                // Scanning owns the database while a job runs. Skipping this round
                // is cheaper than competing with the scan for I/O and locks.
                tracing::debug!("database maintenance skipped while a scan is running");
                return report;
            }
            Ok(false) => {}
            Err(error) => {
                tracing::warn!(%error, "database maintenance scan check failed");
                return report;
            }
        }
        match self.active_playback_in_progress().await {
            Ok(true) => {
                // Deferring costs nothing: the next round reclaims the same pages, and the client
                // never sees its progress write fail against a VACUUM holding the write lock.
                tracing::debug!("database maintenance deferred while a client is streaming");
                return report;
            }
            Ok(false) => {}
            Err(error) => {
                tracing::warn!(%error, "database maintenance playback check failed");
                return report;
            }
        }

        let candidates = match self.maintenance_candidates().await {
            Ok(candidates) => candidates,
            Err(error) => {
                tracing::warn!(%error, "database maintenance candidate query failed");
                return report;
            }
        };
        for candidate in candidates.into_iter().take(MAX_MAINTENANCE_TABLES) {
            if !candidate.can_be_evaluated() {
                report.skipped_untrusted.push(candidate.table.clone());
                continue;
            }
            let worth_vacuum = candidate.sqlite_freelist_worth_vacuum();
            if !worth_vacuum {
                report.skipped_below_threshold.push(candidate.table.clone());
                continue;
            }
            if !self
                .run_maintenance_vacuum(&candidate.table, &mut report)
                .await
            {
                continue;
            }
        }
        report
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(live: i64, dead: i64, trusted: bool) -> MaintenanceCandidate {
        MaintenanceCandidate {
            table: "t".into(),
            dead_tuples: dead,
            live_tuples: live,
            statistics_trusted: trusted,
        }
    }

    #[test]
    fn sqlite_vacuum_requires_absolute_and_relative_freelist() {
        let below_absolute = candidate(10_000, 255, true);
        assert!(!below_absolute.sqlite_freelist_worth_vacuum());
        let below_ratio = candidate(100_000, 4_999, true);
        assert!(!below_ratio.sqlite_freelist_worth_vacuum());
        let worth = candidate(10_000, 1_000, true);
        assert!(worth.sqlite_freelist_worth_vacuum());
        let untrusted = candidate(10_000, 1_000, false);
        assert!(!untrusted.sqlite_freelist_worth_vacuum());
        let empty = candidate(0, 1_000, true);
        assert!(!empty.sqlite_freelist_worth_vacuum());
    }

    #[test]
    fn defaults_keep_the_schedule_enabled_and_delayed() {
        // The schedule must default to a positive period and a positive first
        // delay, so startup work owns the first minutes of a deployment.
        assert_ne!(DEFAULT_MAINTENANCE_INTERVAL_SECONDS, 0);
        assert_ne!(DEFAULT_MAINTENANCE_INITIAL_DELAY_SECONDS, 0);
        let interval = DEFAULT_MAINTENANCE_INTERVAL_SECONDS;
        let delay = DEFAULT_MAINTENANCE_INITIAL_DELAY_SECONDS;
        assert!(
            delay < interval,
            "first round must precede the daily cadence"
        );
    }

    #[tokio::test]
    async fn analyze_catalog_uses_single_connection_and_restores_analysis_limit()
    -> Result<(), Box<dyn std::error::Error>> {
        let (_dir, db) = crate::storage::test_database().await?;
        sqlx::query("INSERT INTO libraries (id, name, kind) VALUES ('lib-1', 'Movies', 'MOVIE')")
            .execute(db.pool())
            .await?;
        sqlx::query(
            "INSERT INTO media_items (
                 id, library_id, item_type, title, sort_title, identification_status
             ) VALUES ('item-1', 'lib-1', 'MOVIE', 'Alpha', 'alpha', 'LOCAL_CONFIRMED')",
        )
        .execute(db.pool())
        .await?;

        // Fill every slot in the SQLite RW pool and assign each connection a distinct non-zero
        // `analysis_limit`. Because the RW pool is at capacity, `analyze_catalog` must reuse one
        // of these seeded connections (it cannot open a fresh default-0 connection) and must
        // restore that exact connection's previous value without leaking 0 or 1000.
        let pool_capacity = usize::try_from(db.pool().options().get_max_connections())?;
        let mut seeded_conns = Vec::with_capacity(pool_capacity);
        let mut expected = Vec::with_capacity(pool_capacity);
        for index in 0..pool_capacity {
            let mut conn = db.pool().acquire().await?;
            let limit = 41 + i64::try_from(index)?;
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "PRAGMA analysis_limit = {limit}"
            )))
            .execute(&mut *conn)
            .await?;
            expected.push(limit);
            seeded_conns.push(conn);
        }
        drop(seeded_conns);
        while db.pool().num_idle() < pool_capacity {
            tokio::task::yield_now().await;
        }

        db.analyze_catalog().await?;

        let described: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM sqlite_stat1 WHERE tbl = 'media_items'")
                .fetch_one(db.pool())
                .await?;
        assert!(described > 0, "ANALYZE must populate sqlite_stat1");

        while db.pool().num_idle() < pool_capacity {
            tokio::task::yield_now().await;
        }
        let mut conns = Vec::with_capacity(pool_capacity);
        let mut observed = Vec::with_capacity(pool_capacity);
        for _ in 0..pool_capacity {
            let mut conn = db.pool().acquire().await?;
            let limit: i64 = sqlx::query_scalar("PRAGMA analysis_limit")
                .fetch_one(&mut *conn)
                .await?;
            observed.push(limit);
            conns.push(conn);
        }
        drop(conns);

        observed.sort_unstable();
        assert_eq!(
            observed, expected,
            "analyze_catalog must restore the acquired connection's analysis_limit without leaking 0 or 1000"
        );
        Ok(())
    }

    #[tokio::test]
    async fn sqlite_optimize_respects_timeout_when_pool_is_exhausted()
    -> Result<(), Box<dyn std::error::Error>> {
        let (_dir, db) = crate::storage::test_database().await?;
        assert!(
            db.run_sqlite_optimize_with_timeout(SQLITE_OPTIMIZE_TIMEOUT)
                .await?,
            "PRAGMA optimize should complete on an idle pool"
        );

        let pool_capacity = usize::try_from(db.pool().options().get_max_connections())?;
        let mut held = Vec::with_capacity(pool_capacity);
        for _ in 0..pool_capacity {
            held.push(db.pool().acquire().await?);
        }

        let completed = db
            .run_sqlite_optimize_with_timeout(Duration::from_millis(20))
            .await?;
        drop(held);

        assert!(
            !completed,
            "PRAGMA optimize must time out cleanly rather than hanging when the pool is saturated"
        );
        Ok(())
    }
}
