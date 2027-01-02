//! Admin job endpoints expose media progress independently of the retired event
//! streams. Moved here from `admin_events.rs` when LUX-897 deleted that module's
//! SSE cases; the assertions are unchanged.

use crate::test_http::cookie_value;
use luxd::{
    api::{AppState, app_with_state},
    application::{libraries::LibraryService, setup::SetupService},
    auth::{emby::EmbyAuthService, sessions::WebAuthService},
    config::Config,
    library::LibraryKind,
    storage::Database,
};
use reqwest::header::COOKIE;
use serde_json::json;
use tokio::net::TcpListener;

#[tokio::test]
async fn admin_scan_job_endpoints_expose_media_progress_without_changing_file_counts()
-> Result<(), Box<dyn std::error::Error>> {
    let temp_dir = tempfile::tempdir()?;
    let config = Config {
        http_addr: "127.0.0.1:8097".parse()?,
        config_dir: temp_dir.path().join("config"),
    };
    let database = Database::connect(&config).await?;
    let setup = SetupService::new(database.clone())?;
    setup.complete("Admin", "Admin", "correct password").await?;
    let library = LibraryService::new(database.clone())
        .create_library("Movies", LibraryKind::Movie, false)
        .await?;
    let job_id = "media-progress-api-job";
    sqlx::query(
        "INSERT INTO scan_jobs (
            id, library_id, job_type, status, generation,
            processed_count, total_count, processed_media_count
         ) VALUES (?, ?, 'RECONCILE_LIBRARY', 'PENDING', 'media-progress-api-generation', 2, 99, 6)",
    )
    .bind(job_id)
    .bind(library.id.to_string())
    .execute(database.pool())
    .await?;

    let auth = WebAuthService::new(database.clone())?;
    let emby_auth = EmbyAuthService::new(database.clone())?;
    let app = app_with_state(AppState::ready(
        config,
        database.clone(),
        setup,
        auth,
        emby_auth,
    ));
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let server = tokio::spawn(async move { axum::serve(listener, app).await });
    let client = reqwest::Client::builder().no_proxy().build()?;
    let login = client
        .post(format!("http://{address}/api/v1/auth/login"))
        .json(&json!({ "username": "admin", "password": "correct password" }))
        .send()
        .await?;
    assert_eq!(login.status(), reqwest::StatusCode::OK);
    let cookies = format!(
        "lux_session={}; lux_csrf={}",
        cookie_value(login.headers(), "lux_session"),
        cookie_value(login.headers(), "lux_csrf")
    );

    let list = client
        .get(format!("http://{address}/api/v1/admin/jobs"))
        .header(COOKIE, &cookies)
        .send()
        .await?
        .json::<serde_json::Value>()
        .await?;
    let listed_job = list["jobs"]
        .as_array()
        .and_then(|jobs| jobs.iter().find(|job| job["id"] == job_id))
        .ok_or("scan job missing from admin list")?;
    assert_eq!(listed_job["processedMediaCount"], 6);
    assert_eq!(listed_job["processedCount"], 2);
    assert_eq!(listed_job["totalCount"], 99);

    let detail = client
        .get(format!("http://{address}/api/v1/admin/jobs/{job_id}"))
        .header(COOKIE, &cookies)
        .send()
        .await?
        .json::<serde_json::Value>()
        .await?;
    assert_eq!(detail["job"]["processedMediaCount"], 6);
    assert_eq!(detail["job"]["processedCount"], 2);
    assert_eq!(detail["job"]["totalCount"], 99);

    let activity = client
        .get(format!("http://{address}/api/v1/admin/task-activity"))
        .header(COOKIE, &cookies)
        .send()
        .await?
        .json::<serde_json::Value>()
        .await?;
    let active_job = activity["activities"]
        .as_array()
        .and_then(|activities| activities.iter().find(|job| job["id"] == job_id))
        .ok_or("scan job missing from admin activity")?;
    assert_eq!(active_job["processedMediaCount"], 6);
    assert_eq!(active_job["processedCount"], 2);
    assert_eq!(active_job["totalCount"], 99);

    assert_job_attention(
        &database,
        &library.id.to_string(),
        &client,
        &format!("http://{address}"),
        &cookies,
    )
    .await?;
    server.abort();
    Ok(())
}

async fn assert_job_attention(
    database: &Database,
    library: &str,
    client: &reqwest::Client,
    base: &str,
    cookies: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let pool = database.pool();
    for id in ["a", "b", "c"] {
        sqlx::query("INSERT INTO media_items(id,library_id,item_type,title,sort_title,identification_status)
            VALUES (?,?,'MOVIE',?,?,'LOCAL_CONFIRMED')")
            .bind(id).bind(library).bind(id).bind(id).execute(pool).await?;
    }
    sqlx::query(
        "INSERT INTO metadata_reidentify_jobs(id,status,created_at) VALUES
        ('first','DEFERRED',10),('second','COMPLETED_WITH_ISSUES',20),
        ('third','COMPLETED_WITH_ISSUES',30),('cancel','CANCELLED',40)",
    )
    .execute(pool)
    .await?;
    sqlx::query(
        "INSERT INTO metadata_reidentify_job_items(job_id,item_id,status,error,updated_at) VALUES
        ('first','a','FAILED','SCRAPER_UNAVAILABLE',10),
        ('first','b','FAILED','SCRAPER_UNAVAILABLE',10),
        ('second','a','FAILED','METADATA_NFO_WRITE_FAILED',20),
        ('second','b','COMPLETED',NULL,20),
        ('third','a','FAILED','METADATA_NFO_WRITE_FAILED',30),
        ('third','c','FAILED','NO_CANDIDATE',30),
        ('cancel','c','FAILED','JOB_CANCELLED',40)",
    )
    .execute(pool)
    .await?;
    let url = format!("{base}/api/v1/admin/job-attention");
    let page = |number| {
        client
            .get(format!("{url}?page={number}&pageSize=1"))
            .header(COOKIE, cookies)
    };
    assert_eq!(
        page(0).send().await?.status(),
        reqwest::StatusCode::BAD_REQUEST
    );
    let first = page(1)
        .send()
        .await?
        .error_for_status()?
        .json::<serde_json::Value>()
        .await?;
    assert_eq!(first["total"], 2);
    assert_eq!(first["items"][0]["title"], "a");
    assert_eq!(first["items"][0]["jobId"], "third");
    assert_eq!(first["items"][0]["occurrences"], 3);
    assert_eq!(first["items"][0]["error"], "METADATA_NFO_WRITE_FAILED");
    let second = page(2)
        .send()
        .await?
        .error_for_status()?
        .json::<serde_json::Value>()
        .await?;
    assert_eq!(second["items"][0]["title"], "c");
    sqlx::query("INSERT INTO metadata_reidentify_jobs(id,status,created_at) VALUES ('fixed','COMPLETED',50)").execute(pool).await?;
    sqlx::query("INSERT INTO metadata_reidentify_job_items(job_id,item_id,status,updated_at) VALUES ('fixed','a','COMPLETED',50)").execute(pool).await?;
    let after = page(1)
        .send()
        .await?
        .error_for_status()?
        .json::<serde_json::Value>()
        .await?;
    assert_eq!(after["total"], 1);
    assert_eq!(after["items"][0]["title"], "c");
    let failures = sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM metadata_reidentify_job_items
         WHERE status='FAILED' AND error<>'JOB_CANCELLED'",
    )
    .fetch_one(pool)
    .await?;
    assert_eq!(failures, 5);

    // A new failure after a successful retry starts a new series. Only new
    // local NFO evidence, not a generic update, should then retire the warning.
    sqlx::query(
        "INSERT INTO metadata_reidentify_jobs(id,status,created_at)
                 VALUES ('new','COMPLETED_WITH_ISSUES',60)",
    )
    .execute(pool)
    .await?;
    sqlx::query(
        "INSERT INTO metadata_reidentify_job_items(job_id,item_id,status,error,updated_at)
                 VALUES ('new','a','FAILED','METADATA_NFO_WRITE_FAILED',60)",
    )
    .execute(pool)
    .await?;
    sqlx::query("UPDATE media_items SET updated_at=70 WHERE id='a'")
        .execute(pool)
        .await?;
    let reopened = page(1)
        .send()
        .await?
        .error_for_status()?
        .json::<serde_json::Value>()
        .await?;
    assert_eq!(reopened["total"], 2);
    assert_eq!(reopened["items"][0]["occurrences"], 1);
    sqlx::query(
        "INSERT INTO media_item_nfo_cache(item_id,fingerprint,json,bytes,updated_at)
                 VALUES ('a',X'0102','{}',2,75)",
    )
    .execute(pool)
    .await?;
    let cleared = page(2)
        .send()
        .await?
        .error_for_status()?
        .json::<serde_json::Value>()
        .await?;
    assert_eq!(cleared["total"], 1);
    assert_eq!(cleared["items"], json!([]));

    // Successful work on another source, or a different task on the same
    // source, must not clear a failed media-info write.
    sqlx::query(
        "INSERT INTO media_sources(id,item_id,source_kind,probe_status)
                 VALUES ('s1','a','STRM_URL','FAILED'),('s2','b','STRM_URL','READY')",
    )
    .execute(pool)
    .await?;
    for (id, source, status, write, at) in [
        ("p1", "s1", "FAILED", 1, 80),
        ("p2", "s1", "FAILED", 1, 81),
        ("p3", "s2", "COMPLETED", 1, 82),
        ("p4", "s1", "COMPLETED", 0, 83),
    ] {
        sqlx::query("INSERT INTO strm_probe_jobs(id,operation_id,library_id,status,concurrency,target_source_id,write_sidecars,created_at)
                     VALUES (?, 'operation', ?, ?, 1, ?, ?, ?)")
            .bind(id).bind(library).bind(status).bind(source).bind(write).bind(at).execute(pool).await?;
    }
    let probes = page(1)
        .send()
        .await?
        .error_for_status()?
        .json::<serde_json::Value>()
        .await?;
    assert_eq!(probes["total"], 2);
    assert_eq!(probes["items"][0]["jobId"], "p2");
    assert_eq!(probes["items"][0]["occurrences"], 2);
    sqlx::query("INSERT INTO strm_probe_jobs(id,operation_id,library_id,status,concurrency,target_source_id,write_sidecars,created_at)
                 VALUES ('p5','operation',?,'COMPLETED',1,'s1',1,84)")
        .bind(library).execute(pool).await?;
    for (id, status, at) in [
        ("old", "FAILED", 90),
        ("next", "FAILED", 91),
        ("ok", "COMPLETED", 92),
    ] {
        sqlx::query(
            "INSERT INTO library_cover_jobs(id,library_id,status,created_at) VALUES (?,?,?,?)",
        )
        .bind(id)
        .bind(library)
        .bind(status)
        .bind(at)
        .execute(pool)
        .await?;
        sqlx::query(
            "INSERT INTO scan_jobs(id,library_id,job_type,generation,status,created_at)
                     VALUES (?,?,'RECONCILE_LIBRARY','test',?,?)",
        )
        .bind(id)
        .bind(library)
        .bind(status)
        .bind(at)
        .execute(pool)
        .await?;
        let summary = page(1)
            .send()
            .await?
            .error_for_status()?
            .json::<serde_json::Value>()
            .await?;
        assert_eq!(summary["total"], if status == "COMPLETED" { 1 } else { 3 });
    }
    Ok(())
}
