#![allow(unused_imports)]
use super::super::*;
use super::*;

#[test]
fn database_pool_max_connections_uses_backend_defaults() {
    assert_eq!(
        resolve_database_pool_max_connections(None).expect("SQLite default pool size"),
        8
    );
}

#[test]
fn database_pool_max_connections_accepts_a_bounded_override() {
    assert_eq!(
        resolve_database_pool_max_connections(Some(""))
            .expect("empty pool override uses the default"),
        8
    );
    assert_eq!(
        resolve_database_pool_max_connections(Some("12")).expect("configured pool size"),
        12
    );
    assert_eq!(
        resolve_database_pool_max_connections(Some(" 24 ")).expect("trimmed configured pool size"),
        24
    );
}

#[test]
fn database_pool_max_connections_rejects_invalid_overrides() {
    for value in ["0", "101", "not-a-number"] {
        assert!(resolve_database_pool_max_connections(Some(value)).is_err());
    }
}

#[tokio::test]
async fn write_probe_reports_a_query_only_sqlite_connection() {
    sqlx::any::install_default_drivers();
    let pool = AnyPoolOptions::new()
        .max_connections(1)
        .connect_with(
            AnyConnectOptions::from_str("sqlite://?mode=memory").expect("in-memory SQLite options"),
        )
        .await
        .expect("in-memory SQLite connection");
    sqlx::query("CREATE TABLE lux_meta (key TEXT PRIMARY KEY, value TEXT NOT NULL)")
        .execute(&pool)
        .await
        .expect("create probe table");
    sqlx::query("PRAGMA query_only = ON")
        .execute(&pool)
        .await
        .expect("enable query-only mode");

    let database = Database {
        read_pool: pool.clone(),
        has_dedicated_read_pool: false,
        pool,
        log_store: LogStore::new(Path::new("unused-query-only-test")),
        pool_max_connections: 1,
        path: PathBuf::from("query-only-test.db"),
        server_id: "test".to_owned(),
        backend: DatabaseBackend::Sqlite,
        person_credits_write_lock: Arc::new(AsyncMutex::new(())),
        metadata_write_lock: Arc::new(AsyncMutex::new(())),
        recommendation_stats_refresh_lock: Arc::new(AsyncMutex::new(())),
        statistics_refresh_lock: Arc::new(AsyncMutex::new(())),
        recommendation_rating_median_cache: Arc::new(AsyncMutex::new(
            RecommendationRatingMedianCache::default(),
        )),
        dashboard_stats_cache: Arc::new(AsyncMutex::new(None)),
        write_probe: Arc::new(AsyncMutex::new(None)),
        filesystem_path_templates: Arc::new(SqlTemplateCache::default()),
        access_changes: Arc::new(AccessChangeEpochs::default()),
        auth_cache: Arc::new(AuthCacheEpochs::default()),
        server_settings_cache: Arc::new(server_settings::ServerSettingsCache::default()),
        library_version: Arc::new(AtomicU64::new(0)),
        outbox_signals: Arc::new(OutboxSignals::default()),
        mail_outbox_appended: Arc::new(tokio::sync::Notify::new()),
        query_count: Arc::new(AtomicUsize::new(0)),
    };
    assert!(database.probe_write().await.is_err());
    database.close().await;
}

#[test]
fn sqlite_sql_adapter_preserves_static_owned_and_arc_storage() {
    let static_sql = "SELECT 1";
    let adapted = static_sql.into_sql_str();
    assert!(std::ptr::eq(static_sql.as_ptr(), adapted.as_str().as_ptr()));

    let owned_sql = String::from("SELECT 2");
    let owned_pointer = owned_sql.as_ptr();
    let adapted = sqlx::AssertSqlSafe(owned_sql).into_sql_str();
    assert!(std::ptr::eq(owned_pointer, adapted.as_str().as_ptr()));

    let shared_sql: std::sync::Arc<str> = std::sync::Arc::from("SELECT 3");
    let shared_pointer = shared_sql.as_ptr();
    let adapted = sqlx::AssertSqlSafe(shared_sql).into_sql_str();
    assert!(std::ptr::eq(shared_pointer, adapted.as_str().as_ptr()));
}

#[test]
fn sqlite_auto_vacuum_opt_in_parses_conservatively() {
    use super::parse_sqlite_auto_vacuum_request;

    assert!(!parse_sqlite_auto_vacuum_request(None));
    assert!(parse_sqlite_auto_vacuum_request(Some("incremental")));
    assert!(parse_sqlite_auto_vacuum_request(Some(" ON ")));
    assert!(parse_sqlite_auto_vacuum_request(Some("true")));
    assert!(!parse_sqlite_auto_vacuum_request(Some("0")));
    assert!(!parse_sqlite_auto_vacuum_request(Some("off")));
    assert!(!parse_sqlite_auto_vacuum_request(Some("full")));
    assert!(!parse_sqlite_auto_vacuum_request(Some("  ")));
}

#[test]
fn database_pool_options_bound_waits_and_connection_age() {
    let options = super::database_pool_options(4);
    assert_eq!(options.get_max_connections(), 4);
    assert_eq!(
        options.get_acquire_timeout(),
        std::time::Duration::from_secs(10)
    );
    assert!(options.get_idle_timeout().is_some());
    assert!(options.get_max_lifetime().is_some());
}

#[tokio::test]
async fn write_lock_waits_for_the_current_writer_instead_of_failing() {
    let lock = Arc::new(AsyncMutex::new(()));
    let holder_lock = lock.clone();
    let holder = tokio::spawn(async move {
        let _guard = holder_lock.lock().await;
        tokio::time::sleep(Duration::from_millis(50)).await;
    });
    // Let the holder take the lock before the acquisition under test starts waiting.
    tokio::time::sleep(Duration::from_millis(10)).await;

    let started = Instant::now();
    let guard = acquire_write_lock_after(
        &lock,
        "test",
        Duration::from_millis(1),
        std::panic::Location::caller(),
        Some(Arc::new(OutboxSignals::default())),
    )
    .await;
    let waited = started.elapsed();
    drop(guard);
    holder.await.expect("holder task");

    // The holder keeps the lock for 50 ms and the acquisition starts after 10 ms, so a correct wait
    // is about 40 ms. Timers fire a little early on a busy machine, so the bound leaves headroom;
    // returning immediately (the failure this test guards against) would be near zero.
    assert!(
        waited >= Duration::from_millis(25),
        "the acquisition returned while another writer still held the lock, after {waited:?}"
    );
}

#[test]
fn sqlite_synchronous_setting_defaults_to_full_and_parses_overrides() {
    use super::{SqliteSynchronous, parse_sqlite_synchronous_request};

    let unset = parse_sqlite_synchronous_request(None);
    assert_eq!(
        unset.synchronous,
        SqliteSynchronous::Full,
        "the default must stay FULL until the owner accepts the NAS A/B result"
    );
    assert!(unset.rejected.is_none());

    for blank in ["", "   "] {
        let parsed = parse_sqlite_synchronous_request(Some(blank));
        assert_eq!(parsed.synchronous, SqliteSynchronous::Full);
        assert!(
            parsed.rejected.is_none(),
            "blank input means unset, not invalid"
        );
    }

    for normal in ["normal", "NORMAL", " Normal "] {
        let parsed = parse_sqlite_synchronous_request(Some(normal));
        assert_eq!(parsed.synchronous, SqliteSynchronous::Normal);
        assert!(parsed.rejected.is_none());
    }

    for full in ["full", "FULL", " full "] {
        let parsed = parse_sqlite_synchronous_request(Some(full));
        assert_eq!(parsed.synchronous, SqliteSynchronous::Full);
        assert!(parsed.rejected.is_none());
    }

    let invalid = parse_sqlite_synchronous_request(Some(" fastish "));
    assert_eq!(
        invalid.synchronous,
        SqliteSynchronous::Full,
        "an unparseable value falls back to FULL"
    );
    assert_eq!(invalid.rejected.as_deref(), Some("fastish"));
}

#[tokio::test]
async fn sqlite_synchronous_level_reaches_the_connection_pragma()
-> Result<(), Box<dyn std::error::Error>> {
    use super::{DatabaseConfiguration, SqliteSynchronous};
    use crate::config::Config;

    // SQLite's numeric `synchronous` levels: 1 = NORMAL, 2 = FULL.
    for (level, expected) in [
        (SqliteSynchronous::Full, 2_i64),
        (SqliteSynchronous::Normal, 1_i64),
    ] {
        let temp_dir = tempfile::tempdir()?;
        let database = Database::connect_with_sqlite_synchronous(
            &Config {
                http_addr: "127.0.0.1:8097".parse()?,
                config_dir: temp_dir.path().join("config"),
            },
            &DatabaseConfiguration::Sqlite,
            level,
        )
        .await?;
        let applied: i64 = sqlx::query_scalar("PRAGMA synchronous")
            .fetch_one(database.pool())
            .await?;
        assert_eq!(
            applied, expected,
            "every pooled connection must apply the configured synchronous level"
        );
        // The synchronous pragma shares one script with the other connection pragmas, so the
        // neighbours prove the configured string still runs as a whole.
        let foreign_keys: i64 = sqlx::query_scalar("PRAGMA foreign_keys")
            .fetch_one(database.pool())
            .await?;
        assert_eq!(foreign_keys, 1, "foreign keys stay enabled");
        let journal_mode: String = sqlx::query_scalar("PRAGMA journal_mode")
            .fetch_one(database.pool())
            .await?;
        assert_eq!(journal_mode.to_ascii_lowercase(), "wal");
        let busy_timeout: i64 = sqlx::query_scalar("PRAGMA busy_timeout")
            .fetch_one(database.pool())
            .await?;
        assert_eq!(
            busy_timeout, 5000,
            "the busy timeout survives the new pragma"
        );
        let cache_size: i64 = sqlx::query_scalar("PRAGMA cache_size")
            .fetch_one(database.pool())
            .await?;
        assert_eq!(cache_size, -32768, "32 MiB per-connection RW page cache");
        let wal_autocheckpoint: i64 = sqlx::query_scalar("PRAGMA wal_autocheckpoint")
            .fetch_one(database.pool())
            .await?;
        assert_eq!(wal_autocheckpoint, 2000, "2000-page WAL autocheckpoint");
        let temp_store: i64 = sqlx::query_scalar("PRAGMA temp_store")
            .fetch_one(database.pool())
            .await?;
        assert_eq!(temp_store, 2, "temp_store = MEMORY (2)");
        let mmap_size: i64 = sqlx::query_scalar("PRAGMA mmap_size")
            .fetch_one(database.pool())
            .await?;
        assert_eq!(mmap_size, 268_435_456, "256 MiB bounded mmap");
        let journal_size_limit: i64 = sqlx::query_scalar("PRAGMA journal_size_limit")
            .fetch_one(database.pool())
            .await?;
        assert_eq!(journal_size_limit, 67_108_864);
    }
    Ok(())
}

#[test]
fn sqlite_after_connect_sql_includes_expected_runtime_pragmas() {
    use super::{SqliteSynchronous, sqlite_after_connect_sql};

    let sql = sqlite_after_connect_sql(SqliteSynchronous::Full);
    for expected in [
        "PRAGMA foreign_keys = ON;",
        "PRAGMA journal_mode = WAL;",
        "PRAGMA synchronous = FULL;",
        "PRAGMA busy_timeout = 5000;",
        "PRAGMA journal_size_limit = 67108864;",
        "PRAGMA wal_autocheckpoint = 2000;",
        "PRAGMA cache_size = -32768;",
        "PRAGMA temp_store = MEMORY;",
        "PRAGMA mmap_size = 268435456;",
    ] {
        assert!(
            sql.contains(expected),
            "sqlite_after_connect_sql missing {expected:?}: {sql}"
        );
    }
}
