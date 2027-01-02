//! Index-driven episode repair is independent of the optional translation task.
use super::*;
use crate::application::{
    candidates::{EpisodeImagePolicy, ImageSelectionPolicy, candidate_image_targets},
    episode_frame,
    images::{ImageWriteService, is_fallback_image_source},
    scraper::{ScraperError, ScraperFailureCause, ScraperImageRequest, ScraperMetadata},
    settings::{EpisodeRepairSettings, read_media_strategy_settings},
};
use crate::storage::StorageError;

const HOUR: i64 = 3600;
const DAY: i64 = 24 * HOUR;
fn now() -> i64 {
    time::OffsetDateTime::now_utc().unix_timestamp()
}

fn next_check(first: i64, at: i64) -> i64 {
    [
        6 * HOUR,
        DAY,
        3 * DAY,
        7 * DAY,
        14 * DAY,
        21 * DAY,
        28 * DAY,
    ]
    .into_iter()
    .map(|delay| first.saturating_add(delay))
    .find(|&t| t > at)
    .unwrap_or_else(|| at.saturating_add(30 * DAY))
}

#[derive(Debug, PartialEq)]
enum Outcome {
    Done,
    Missing,
    RetryFrame,
    Transient,
    RateLimited,
    Configuration,
    Waiting,
    Deferred,
}
impl From<ScraperError> for Outcome {
    fn from(error: ScraperError) -> Self {
        match ScraperFailureCause::from_error(&error) {
            ScraperFailureCause::UpstreamRateLimited => Self::RateLimited,
            ScraperFailureCause::UpstreamAuthFailed
            | ScraperFailureCause::PluginConfigInvalid
            | ScraperFailureCause::PluginDisabled
            | ScraperFailureCause::PluginNotInstalled => Self::Configuration,
            ScraperFailureCause::UpstreamNotFound => Self::Missing,
            _ => Self::Transient,
        }
    }
}
impl From<StorageError> for Outcome {
    fn from(_: StorageError) -> Self {
        Self::Transient
    }
}

fn episode_patch(needs: &Needs, data: &ScraperMetadata) -> Patch {
    let title = data
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| {
            needs.title
                && !s.is_empty()
                && s.len() <= 512
                && !placeholder(s)
                && !s.chars().any(char::is_control)
        })
        .map(str::to_owned);
    let overview = data
        .overview
        .as_deref()
        .map(str::trim)
        .filter(|s| {
            needs.overview
                && chinese(s)
                && s.len() <= 32768
                && !s
                    .chars()
                    .any(|c| c.is_control() && !matches!(c, '\t' | '\n' | '\r'))
        })
        .map(str::to_owned);
    Patch {
        title,
        overview,
        error: false,
    }
}

const IDLE_SECONDS: u64 = 30;

// A batch owns at most eight jobs. Free the lookup slot before queueing for
// capture so a slow mount never consumes the metadata concurrency budget.
struct RepairBatch {
    queries: Semaphore,
    frames: Arc<Semaphore>,
    cooldown: Duration,
}

impl RepairBatch {
    fn new(settings: EpisodeRepairSettings) -> Self {
        Self {
            queries: Semaphore::new(usize::from(settings.tmdb_concurrency)),
            frames: Arc::new(Semaphore::new(usize::from(settings.frame_concurrency))),
            cooldown: Duration::from_secs(u64::from(settings.frame_cooldown_seconds)),
        }
    }

    fn stop(&self) {
        self.queries.close();
        self.frames.close();
    }
}

struct FrameAttempt {
    after: i64,
    slot: Option<tokio::sync::OwnedSemaphorePermit>,
}

impl FrameAttempt {
    fn new(after: i64) -> Self {
        Self { after, slot: None }
    }

    async fn cool_down(self, cooldown: Duration, mut shutdown: tokio::sync::watch::Receiver<bool>) {
        if let Some(_slot) = self.slot
            && !cooldown.is_zero()
            && !*shutdown.borrow()
        {
            tokio::select! {
                _ = shutdown.changed() => {},
                _ = tokio::time::sleep(cooldown) => {}
            }
        }
    }
}

impl PluginService {
    pub(crate) async fn run_episode_repairs(
        &self,
        images: ImageWriteService,
        mut shutdown: tokio::sync::watch::Receiver<bool>,
    ) {
        let mut cursor = (now() - 60, String::new());
        let mut delay = 0;
        let mut discover_at = Instant::now();
        while !*shutdown.borrow() {
            if delay > 0 {
                tokio::select! {
                    _ = shutdown.changed() => return,
                    _ = tokio::time::sleep(Duration::from_secs(delay)) => {}
                }
            }
            delay = IDLE_SECONDS;
            let at = now();
            if Instant::now() >= discover_at {
                discover_at = Instant::now() + Duration::from_secs(IDLE_SECONDS);
                // An index page always advances, even if every title is locked or already complete.
                match self
                    .database
                    .discover_episode_repairs((cursor.0, &cursor.1), at)
                    .await
                {
                    Ok(rows) => {
                        cursor = if rows.len() == 256 {
                            rows.last().map(|r| (r.0, r.1.clone())).unwrap_or_default()
                        } else {
                            (at - 60, String::new())
                        };
                        let ids: Vec<_> = rows
                            .into_iter()
                            .filter(|(_, _, title, state)| {
                                *state == 2
                                    || *state == 1
                                        && (title.trim().is_empty() || placeholder(title))
                            })
                            .map(|r| r.1)
                            .collect();
                        if self.database.queue_episode_repairs(&ids, at).await.is_err() {
                            tracing::warn!("could not queue missing episode artwork and text");
                        }
                    }
                    Err(_) => tracing::warn!("could not check episode index"),
                }
            }
            let Ok(batch) = self.database.due_episode_repairs(at).await else {
                continue;
            };
            if batch.is_empty() {
                continue;
            }
            let Ok(strategy) = read_media_strategy_settings(&self.database).await else {
                continue;
            };
            if !strategy.episode_repair.is_valid() {
                continue;
            }
            let limits = Arc::new(RepairBatch::new(strategy.episode_repair));
            let mut workers = tokio::task::JoinSet::new();
            for (id, first, failures, frame_after) in batch {
                let service = self.clone();
                let images = images.clone();
                let gate = limits.clone();
                let stop = shutdown.clone();
                workers.spawn(async move {
                    let mut frame = FrameAttempt::new(frame_after);
                    let result = service
                        .repair_episode(&id, &images, &gate, &mut frame)
                        .await
                        .unwrap_or_else(|e| e);
                    if matches!(result, Outcome::RateLimited | Outcome::Configuration) {
                        gate.stop();
                    }
                    let pause = service
                        .schedule_episode_result(&id, first, failures, frame.after, result)
                        .await;
                    // Persist first, then hold only this capture slot through the cooldown.
                    frame.cool_down(gate.cooldown, stop).await;
                    pause
                });
            }
            // Wait for every writer before re-selecting due IDs. On shutdown stop
            // admitting work but let active writes finish before closing SQLite.
            delay = 0;
            while !workers.is_empty() {
                tokio::select! {
                    _ = shutdown.changed(), if !limits.queries.is_closed() => limits.stop(),
                    result = workers.join_next() => {
                        match result {
                            Some(Ok(pause)) => delay = delay.max(pause),
                            Some(Err(_)) => {
                                tracing::warn!("episode repair task stopped unexpectedly");
                                delay = delay.max(IDLE_SECONDS);
                            }
                            None => break,
                        }
                    }
                }
            }
        }
    }

    async fn schedule_episode_result(
        &self,
        id: &str,
        first: i64,
        failures: i64,
        frame_after: i64,
        result: Outcome,
    ) -> u64 {
        let mut delay = 0;
        let at = now();
        let mut errors = 0;
        let next = match result {
            Outcome::Deferred => return 0,
            Outcome::Done => None,
            Outcome::Waiting => Some(at + 6 * HOUR),
            Outcome::Missing => Some(next_check(first, at)),
            Outcome::RetryFrame => Some(frame_after),
            Outcome::Transient => {
                errors = (failures + 1).min(7);
                Some(at + (300_i64 << errors.saturating_sub(1)).min(6 * HOUR))
            }
            Outcome::RateLimited => {
                delay = 900;
                Some(at + 900)
            }
            Outcome::Configuration => {
                tracing::warn!(
                    "episode repair paused: check TMDb plugin availability and credentials"
                );
                delay = 3600;
                Some(at + HOUR)
            }
        };
        if self
            .database
            .finish_episode_repair(id, next, errors, frame_after)
            .await
            .is_err()
        {
            tracing::warn!("could not update episode repair schedule");
            delay = delay.max(IDLE_SECONDS);
        }
        delay
    }

    async fn repair_episode(
        &self,
        id: &str,
        images: &ImageWriteService,
        limits: &RepairBatch,
        frame: &mut FrameAttempt,
    ) -> Result<Outcome, Outcome> {
        let query = limits
            .queries
            .acquire()
            .await
            .map_err(|_| Outcome::Deferred)?;
        let db = &self.database;
        if !db.episode_repair_enabled(id).await? {
            return Ok(Outcome::Waiting);
        }
        let Some(item) = db.text_repair_page("", Some(id)).await?.pop() else {
            return Ok(Outcome::Waiting);
        };
        let Some((library, global)) = db.find_item_media_strategy_settings(id).await? else {
            return Ok(Outcome::Waiting);
        };
        let policy = ImageSelectionPolicy::from_json(library.as_deref(), global.as_deref());
        let cell = policy.type_policy_for_item_type("EPISODE", "FANART");
        let indexed = db.list_item_images(id).await?;
        let mut artwork = indexed
            .iter()
            .filter(|i| matches!(i.image_type.as_str(), "POSTER" | "THUMB" | "FANART"));
        let has_frame = artwork.clone().any(|i| is_fallback_image_source(&i.source));
        let has_art = artwork.any(|i| !is_fallback_image_source(&i.source));
        let mode = policy.episode_image_policy();
        let missing =
            cell.enabled && cell.max_count > 0 && mode != EpisodeImagePolicy::None && !has_art;
        let screenshot = missing && !has_frame && cell.sources.screenshot;
        let at = now();
        let expired = item.tmdb_expired != 0;
        if expired && (has_frame || has_art) {
            return Ok(Outcome::Done);
        }
        // A failed frame must never cause another TMDb lookup for an old episode.
        let checked = expired && (item.tmdb_empty != 0 || frame.after > 0);
        if checked && screenshot && at < frame.after {
            return Ok(Outcome::RetryFrame);
        }
        let mut online =
            !checked && missing && cell.sources.scraper && mode == EpisodeImagePolicy::ScraperStill;
        let needs = Needs::for_item(&item)
            // For an old episode, text may only piggyback on its single still lookup.
            .filter(|_| !expired || online)
            .and_then(|mut needs| {
                // The optional translation plugin alone may replace an existing English plot.
                needs.overview &= item.overview.as_deref().is_none_or(|s| s.trim().is_empty());
                (needs.title || needs.overview).then_some(needs)
            });
        if !online && !screenshot && needs.is_none() {
            return Ok(
                if !has_art
                    || item.overview.as_deref().is_none_or(|s| s.trim().is_empty())
                    || placeholder(&item.title)
                    || item.title.trim().is_empty()
                {
                    Outcome::Waiting
                } else {
                    Outcome::Done
                },
            );
        }
        let mut pending_text = needs.is_some();
        let mut url = None;
        let mut crop = None;
        let mut text_failed = false;
        let mut confirmed_empty = !online;
        if online || pending_text {
            let scrapers = db.list_library_scrapers(&item.library_id).await?;
            let role = scrapers
                .iter()
                .find(|s| matches!(s.scraper_id.as_str(), TMDB_PLUGIN_ID | "tmdb"))
                .map(|s| s.role.as_str());
            if role.is_none()
                && !matches!(item.scraper_id.as_deref(), Some(TMDB_PLUGIN_ID | "tmdb"))
            {
                return Ok(Outcome::Waiting);
            }
            online &= cell.scraper_roles.allows(role.unwrap_or("PRIMARY"));
            if !online && (expired || !pending_text) {
                return Ok(Outcome::Waiting);
            }
            let ids: BTreeMap<String, String> = item
                .provider_ids_json
                .as_deref()
                .and_then(|s| serde_json::from_str(s).ok())
                .unwrap_or_default();
            let Some(show) =
                provider_id_for_key(&ids, "tmdb").filter(|s| s.parse::<u64>().is_ok_and(|n| n > 0))
            else {
                return Ok(Outcome::Waiting);
            };
            let Some(req) = request(&item, show, "zh-CN") else {
                return Ok(Outcome::Waiting);
            };
            let client = self
                .scraper_client(TMDB_PLUGIN_ID)
                .await
                .map_err(|_| Outcome::Configuration)?
                .for_episode_recheck();
            let data = match client.get(req.clone()).await {
                Ok(data) => data,
                Err(e)
                    if ScraperFailureCause::from_error(&e)
                        == ScraperFailureCause::UpstreamNotFound =>
                {
                    ScraperMetadata::default()
                }
                Err(e) => return Err(e.into()),
            };
            if let Some(needs) = needs {
                let patch = episode_patch(&needs, &data);
                if patch.title.is_some() || patch.overview.is_some() {
                    text_failed =
                        !matches!(self.apply_text(None, &item, &needs, &patch).await, Ok(true));
                    pending_text = text_failed || !needs.satisfied(&patch);
                }
            }
            if online {
                url = data.backdrop_url.filter(|s| !s.trim().is_empty());
                if url.is_none() {
                    let mut request =
                        ScraperImageRequest::new(ScraperItemType::Episode, show, "zh-CN");
                    request.season_number = req.season_number;
                    request.episode_number = req.episode_number;
                    let stills = match client.images(request).await {
                        Ok(data) => data.images,
                        Err(e)
                            if ScraperFailureCause::from_error(&e)
                                == ScraperFailureCause::UpstreamNotFound =>
                        {
                            Vec::new()
                        }
                        Err(e) => return Err(e.into()),
                    };
                    if let Some(image) = stills.into_iter().find(|i| {
                        candidate_image_targets(&i.image_type, ScraperItemType::Episode)
                            .contains(&"FANART")
                            && !i.url.trim().is_empty()
                    }) {
                        url = Some(image.url);
                        crop = image.crop;
                    }
                }
                confirmed_empty = url.is_none();
                if confirmed_empty && item.tmdb_empty == 0 {
                    // Persist before waiting for the capture slot. A crash or shutdown
                    // must not turn a confirmed miss into another provider lookup.
                    db.mark_episode_tmdb_empty(id).await?;
                }
            }
        }
        if missing && (url.is_some() || screenshot && confirmed_empty && now() >= frame.after) {
            if url.is_none() {
                drop(query);
                frame.slot = Some(
                    limits
                        .frames
                        .clone()
                        .acquire_owned()
                        .await
                        .map_err(|_| Outcome::Deferred)?,
                );
            }
            if !db.episode_repair_enabled(id).await?
                || db.find_item_media_strategy_settings(id).await?
                    != Some((library.clone(), global.clone()))
                || images
                    .has_local_image(id, "FANART")
                    .await
                    .map_err(|_| Outcome::Transient)?
                || images
                    .has_local_image(id, "THUMB")
                    .await
                    .map_err(|_| Outcome::Transient)?
            {
                return Ok(Outcome::Waiting);
            }
            let frame = if url.is_none() {
                frame.after = now() + 7 * DAY;
                episode_frame::capture(db, id, &self.config_dir, policy.episode_frame_percent).await
            } else {
                None
            };
            let _guard = crate::application::candidates::acquire_metadata_selection_lock(id).await;
            let current = db
                .text_repair_page("", Some(id))
                .await?
                .pop()
                .ok_or(Outcome::Waiting)?;
            if current.provider_ids_json != item.provider_ids_json
                || current.season_number != item.season_number
                || current.episode_number != item.episode_number
                || !db.episode_repair_enabled(id).await?
                || db.find_item_media_strategy_settings(id).await? != Some((library, global))
            {
                return Ok(Outcome::Waiting);
            }
            if let Some(url) = url {
                images
                    .download_episode_still(id, &url, crop)
                    .await
                    .map_err(|e| match e {
                        crate::application::images::ImageWriteError::UpstreamStatus {
                            status: 429,
                        } => Outcome::RateLimited,
                        _ => Outcome::Transient,
                    })?;
                online = false;
            } else if let Some(bytes) = frame {
                images
                    .store_episode_frame(id, bytes)
                    .await
                    .map_err(|_| Outcome::Transient)?;
            } else {
                tracing::debug!(
                    item_id = id,
                    "episode frame unavailable within capture limits"
                );
                return Ok(if expired {
                    Outcome::RetryFrame
                } else {
                    Outcome::Missing
                });
            }
        }
        Ok(if expired {
            if missing && online && !screenshot {
                Outcome::Waiting
            } else {
                Outcome::Done
            }
        } else if text_failed {
            Outcome::Transient
        } else if online || pending_text {
            Outcome::Missing
        } else {
            Outcome::Done
        })
    }
}

#[cfg(all(test, unix))]
#[tokio::test]
async fn episode_repair_replaces_only_a_fallback_after_tmdb_updates()
-> Result<(), Box<dyn std::error::Error>> {
    check_episode_repairs(None).await
}

#[cfg(all(test, unix))]
#[tokio::test]
#[ignore = "requires CUX_FRAME_FFMPEG and a Vulkan software device"]
async fn episode_repair_old_strm_recovers_without_repeating_tmdb()
-> Result<(), Box<dyn std::error::Error>> {
    let binary = std::env::var_os("CUX_FRAME_FFMPEG").ok_or("missing ffmpeg")?;
    check_episode_repairs(Some(binary)).await
}

#[cfg(all(test, unix))]
async fn check_episode_repairs(
    ffmpeg: Option<std::ffi::OsString>,
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::{
        application::{
            images::ImageDownloadConfig, libraries::LibraryService, scanner::LibraryScanner,
        },
        config::Config,
        library::LibraryKind,
    };
    use std::os::unix::fs::PermissionsExt;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let temp = tempfile::tempdir()?;
    let config = Config {
        http_addr: "127.0.0.1:8097".parse()?,
        config_dir: temp.path().join("config"),
    };
    let db = crate::storage::Database::connect(&config).await?;
    let root = temp.path().join("Series");
    let season = root.join("Test/Season 01");
    std::fs::create_dir_all(&season)?;
    std::fs::write(
        root.join("Test/tvshow.nfo"),
        "<tvshow><title>Test</title><tmdbid>435</tmdbid></tvshow>",
    )?;
    std::fs::write(
        season.join("Test.S01E11.strm"),
        "https://example.invalid/fixture.mkv",
    )?;
    std::fs::write(
        season.join("Test.S01E11.nfo"),
        r#"<episodedetails><title>第 11 集</title><season>1</season><episode>11</episode><uniqueid type="tmdb">911</uniqueid><custom>keep</custom></episodedetails>"#,
    )?;
    // This older episode must attempt capture even with a missing title and overview.
    // A broken local target gives a deterministic failure without any network reads.
    std::fs::write(season.join("Test.S01E10.strm"), "missing.mp4")?;
    std::fs::write(
        season.join("Test.S01E10.nfo"),
        r#"<episodedetails><title>第 10 集</title><season>1</season><episode>10</episode><aired>2000-01-01</aired></episodedetails>"#,
    )?;
    let libraries = LibraryService::new(db.clone());
    let library = libraries
        .create_library_with_scraper(
            "Series",
            LibraryKind::Series,
            false,
            Some("org.lux.tmdb"),
            true,
        )
        .await?;
    libraries
        .add_root(library.id, root.to_str().ok_or("root")?)
        .await?;
    LibraryScanner::new(db.clone())
        .scan_series_library(library.id)
        .await?;
    crate::application::metadata::MetadataEnricher::new(db.clone())
        .with_nfo_store(crate::application::nfo::LocalNfoMetadataStore::new(
            db.clone(),
        ))
        .enrich_series_library(library.id)
        .await?;
    let episodes = db.text_repair_page("", None).await?;
    let item = episodes
        .iter()
        .find(|e| e.episode_number == Some(11))
        .ok_or("episode")?;
    let old = episodes
        .iter()
        .find(|e| e.episode_number == Some(10))
        .ok_or("old episode")?;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let dir = config.config_dir.join("plugins/org.lux.tmdb");
    std::fs::create_dir_all(&dir)?;
    std::fs::write(
        dir.join("manifest.json"),
        serde_json::to_vec(&json!({
            "formatVersion":1,"id":"org.lux.tmdb","name":"Fixture","version":"1.0.0","apiVersion":1,
            "runtime":{"kind":"process","entrypoint":"fixture"},"type":"metadata","category":"SCRAPER",
            "providerKey":"tmdb","aliases":["tmdb"],"supportedItemTypes":["Episode","Series"],
            "capabilities":["metadata.search","metadata.get","metadata.images"],"permissions":{"network":[]},"files":[]
        }))?,
    )?;
    std::fs::write(dir.join("fixture"),r#"#!/usr/bin/env python3
import json,sys
attempt=0
old_calls=set()
for line in sys.stdin:
    r=json.loads(line)
    p=r.get("params",{})
    result={}
    if r["method"]=="plugin.hello":
        result={"id":"org.lux.tmdb","apiVersion":1,"capabilities":["metadata.search","metadata.get","metadata.images"],"supportedItemTypes":["Episode","Series"]}
    if r["method"] in ("metadata.get","metadata.images") and p.get("episodeNumber")==10:
        assert r["method"] not in old_calls
        old_calls.add(r["method"])
        if r["method"]=="metadata.get":
            result={"metadata":{"Name":"旧集首查","Overview":None}}
    if r["method"]=="metadata.get" and p.get("providerId")=="435" and p.get("seasonNumber")==1 and p.get("episodeNumber")==11:
        attempt+=1
        result={"metadata":{"Name":"重逢","Overview":None}}
        if attempt>1:
            result={"metadata":{"Name":"不可覆盖","Overview":"中文简介","BackdropUrl":"http://ADDRESS/still.jpg"}}
    if r["method"]=="metadata.images":
        result={"images":[]}
    print(json.dumps({"id":r["id"],"result":result}),flush=True)
"#.replace("ADDRESS",&address.to_string()))?;
    std::fs::set_permissions(dir.join("fixture"), std::fs::Permissions::from_mode(0o755))?;
    let plugins = PluginService::new_without_login_background_worker_for_test(
        db.clone(),
        config.config_dir.clone(),
    );
    plugins.install("org.lux.tmdb").await?;
    plugins.set_enabled("org.lux.tmdb", true).await?;
    let images = ImageWriteService::with_config_and_config_dir(
        db.clone(),
        ImageDownloadConfig {
            allow_loopback_http: true,
            direct_connection_only: true,
            ..Default::default()
        },
        config.config_dir,
    )?;
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new(&mut jpeg).encode(
        &[40, 80, 140],
        1,
        1,
        image::ExtendedColorType::Rgb8,
    )?;
    let mut after = FrameAttempt::new(i64::MAX);
    let limits = RepairBatch::new(EpisodeRepairSettings::default());
    let mut stale = FrameAttempt::new(0);
    let before = now();
    db.queue_episode_repairs(std::slice::from_ref(&old.id), before)
        .await?;
    assert_eq!(
        plugins
            .repair_episode(&old.id, &images, &limits, &mut stale)
            .await,
        Ok(Outcome::RetryFrame)
    );
    assert!(stale.after >= before + 7 * DAY);
    let retry = stale.after;
    drop(stale);
    let checked = db
        .text_repair_page("", Some(&old.id))
        .await?
        .pop()
        .ok_or("old episode")?;
    assert_eq!(checked.tmdb_empty, 1);
    assert_eq!(checked.title, "旧集首查");
    let mut stale = FrameAttempt::new(retry);
    assert_eq!(
        plugins
            .repair_episode(&old.id, &images, &limits, &mut stale)
            .await,
        Ok(Outcome::RetryFrame)
    );
    assert_eq!(stale.after, retry);
    assert!(stale.slot.is_none());
    // Simulate a restart after the provider miss but before saving the frame cooldown.
    let mut resumed = FrameAttempt::new(0);
    assert_eq!(
        plugins
            .repair_episode(&old.id, &images, &limits, &mut resumed)
            .await,
        Ok(Outcome::RetryFrame)
    );
    assert!(resumed.slot.is_some());
    drop(resumed);
    plugins
        .schedule_episode_result(&old.id, before, 0, retry, Outcome::RetryFrame)
        .await;
    assert!(db.due_episode_repairs(retry - 1).await?.is_empty());
    assert_eq!(db.due_episode_repairs(retry).await?.len(), 1);
    if let Some(binary) = ffmpeg {
        // Restore the local STRM target and simulate the end of the seven-day cooldown.
        let status = tokio::process::Command::new(binary)
            .args([
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=640x360:rate=15:duration=12",
                "-threads",
                "2",
                "-c:v",
                "mpeg4",
                "-q:v",
                "4",
                "-g",
                "15",
            ])
            .arg(season.join("missing.mp4"))
            .status()
            .await?;
        assert!(status.success());
        let mut due = FrameAttempt::new(1);
        assert_eq!(
            plugins
                .repair_episode(&old.id, &images, &limits, &mut due)
                .await,
            Ok(Outcome::Done)
        );
        assert!(due.slot.is_some());
    } else {
        images.store_episode_frame(&old.id, jpeg.clone()).await?;
    }
    db.finish_episode_repair(&old.id, None, 0, 0).await?;
    assert_eq!(
        plugins
            .repair_episode(&old.id, &images, &limits, &mut stale)
            .await,
        Ok(Outcome::Done)
    );
    assert_eq!(
        db.list_item_images(&old.id).await?[0].source,
        "FFMPEG_FALLBACK"
    );
    let unchanged = db
        .text_repair_page("", Some(&old.id))
        .await?
        .pop()
        .ok_or("old episode")?;
    assert_eq!(unchanged.title, "旧集首查");
    assert_eq!(unchanged.overview, old.overview);
    let page = db.discover_episode_repairs((now() + 1, ""), now()).await?;
    assert_eq!(page.iter().find(|r| r.1 == old.id).map(|r| r.3), Some(0));

    assert_eq!(
        plugins
            .repair_episode(&item.id, &images, &limits, &mut after)
            .await,
        Ok(Outcome::Missing)
    );
    assert_eq!(
        db.text_repair_page("", Some(&item.id)).await?[0].title,
        "重逢"
    );
    images.store_episode_frame(&item.id, jpeg.clone()).await?;
    assert_eq!(
        db.list_item_images(&item.id).await?[0].source,
        "FFMPEG_FALLBACK"
    );
    let cached = PathBuf::from(&db.list_item_images(&item.id).await?[0].local_path);
    assert!(cached.is_file());
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut request = [0; 4096];
        assert!(socket.read(&mut request).await.unwrap() > 0);
        socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: image/jpeg\r\nConnection: close\r\n\r\n",jpeg.len()).as_bytes()).await.unwrap();
        socket.write_all(&jpeg).await.unwrap();
    });
    assert_eq!(
        plugins
            .repair_episode(&item.id, &images, &limits, &mut after)
            .await,
        Ok(Outcome::Done)
    );
    server.await?;
    assert!(!cached.exists());
    assert_eq!(db.list_item_images(&item.id).await?[0].source, "tmdb");
    let result = db
        .text_repair_page("", Some(&item.id))
        .await?
        .pop()
        .ok_or("episode")?;
    assert_eq!(result.title, "重逢");
    assert_eq!(result.overview.as_deref(), Some("中文简介"));
    assert!(std::fs::read_to_string(season.join("Test.S01E11.nfo"))?.contains("keep"));
    plugins.stop_all().await;
    db.close().await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn episode_repair_resumes_and_drains_two_batches_before_idle_poll()
    -> Result<(), Box<dyn std::error::Error>> {
        use crate::{
            application::{libraries::LibraryService, scanner::LibraryScanner},
            config::Config,
            library::LibraryKind,
        };
        let dir = tempfile::tempdir()?;
        let config = Config {
            http_addr: "127.0.0.1:8097".parse()?,
            config_dir: dir.path().join("config"),
        };
        let db = crate::storage::Database::connect(&config).await?;
        let root = dir.path().join("Series");
        let season = root.join("Fixture/Season 01");
        fs::create_dir_all(&season).await?;
        for number in 1..=9 {
            fs::write(
                season.join(format!("Fixture.S01E{number:02}.strm")),
                "https://example.invalid/test.mkv",
            )
            .await?;
        }
        let libraries = LibraryService::new(db.clone());
        let library = libraries
            .create_library_with_scraper(
                "test",
                LibraryKind::Series,
                false,
                Some("org.lux.tmdb"),
                true,
            )
            .await?;
        libraries
            .add_root(library.id, root.to_str().ok_or("bad root")?)
            .await?;
        LibraryScanner::new(db.clone())
            .scan_series_library(library.id)
            .await?;
        let ids = db
            .text_repair_page("", None)
            .await?
            .into_iter()
            .map(|row| row.id)
            .collect::<Vec<_>>();
        assert_eq!(ids.len(), 9);
        db.queue_episode_repairs(&ids, now() - 1).await?;
        assert_eq!(db.due_episode_repairs(now()).await?.len(), 8);
        // Missing show IDs defer these jobs without contacting any external service.
        let images = ImageWriteService::new_with_config_dir(db.clone(), config.config_dir.clone())?;
        let plugins = PluginService::new_without_login_background_worker_for_test(
            db.clone(),
            config.config_dir,
        );
        let (shutdown, rx) = tokio::sync::watch::channel(false);
        let task = tokio::spawn(async move {
            plugins.run_episode_repairs(images, rx).await;
        });
        tokio::time::timeout(Duration::from_secs(10), async {
            while !db.due_episode_repairs(now()).await?.is_empty() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            Ok::<(), StorageError>(())
        })
        .await??;
        shutdown.send_replace(true);
        tokio::time::timeout(Duration::from_secs(2), task).await??;
        assert_eq!(db.due_episode_repairs(now() + 7 * HOUR).await?.len(), 8);
        db.close().await;
        Ok(())
    }

    #[tokio::test]
    async fn episode_repair_gates_are_independent_and_cooldown_holds_only_a_frame_slot() {
        let limits = RepairBatch::new(EpisodeRepairSettings::default());
        let _query1 = limits.queries.try_acquire().unwrap();
        let _query2 = limits.queries.try_acquire().unwrap();
        assert!(limits.queries.try_acquire().is_err());
        let frame = FrameAttempt {
            after: 0,
            slot: Some(limits.frames.clone().try_acquire_owned().unwrap()),
        };
        assert!(limits.frames.try_acquire().is_err());
        let (shutdown, rx) = tokio::sync::watch::channel(false);
        let wait = tokio::spawn(frame.cool_down(limits.cooldown, rx));
        tokio::task::yield_now().await;
        assert!(limits.frames.try_acquire().is_err());
        shutdown.send_replace(true);
        wait.await.unwrap();
        assert!(limits.frames.try_acquire().is_ok());
        limits.stop();
        assert!(limits.queries.acquire().await.is_err());
        assert!(limits.frames.acquire().await.is_err());
    }

    #[test]
    fn episode_frame_percent_uses_the_library_setting_before_global() {
        let library = r#"{"images":{"episodeFramePercent":73}}"#;
        let global = r#"{"images":{"episodeFramePercent":25}}"#;
        let position =
            |local, global| ImageSelectionPolicy::from_json(local, global).episode_frame_percent;
        assert_eq!(position(None, None), 10);
        assert_eq!(position(None, Some(global)), 25);
        assert_eq!(position(Some(library), Some(global)), 73);
        assert_eq!(
            position(Some(r#"{"images":{"episodeFramePercent":0}}"#), None),
            10
        );
    }

    #[test]
    fn episode_repair_schedule_skips_missed_slots_and_keeps_checking() {
        let mut at = 100;
        for offset in [
            6 * HOUR,
            DAY,
            3 * DAY,
            7 * DAY,
            14 * DAY,
            21 * DAY,
            28 * DAY,
            58 * DAY,
            88 * DAY,
        ] {
            at = next_check(100, at);
            assert_eq!(at, 100 + offset);
        }
        assert_eq!(next_check(0, 4 * DAY), 7 * DAY);
    }
    #[test]
    fn episode_repair_keeps_real_titles_and_checks_fields_independently() {
        let mut needs = Needs {
            title: true,
            overview: true,
            locks: BTreeSet::new(),
        };
        let mut data = ScraperMetadata {
            title: Some("Episode 12".into()),
            overview: Some("新的简介".into()),
            ..Default::default()
        };
        let patch = episode_patch(&needs, &data);
        assert!(patch.title.is_none() && patch.overview.is_some());
        needs.overview = false;
        data.title = Some("冬日重逢".into());
        let patch = episode_patch(&needs, &data);
        assert!(patch.title.is_some() && patch.overview.is_none());
    }
}
