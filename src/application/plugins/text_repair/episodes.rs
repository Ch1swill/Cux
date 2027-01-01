//! Index-driven episode repair is independent of the optional translation task.
use super::*;
use crate::application::{
    candidates::{EpisodeImagePolicy, ImageSelectionPolicy, candidate_image_targets},
    episode_frame,
    images::{ImageWriteService, is_fallback_image_source},
    scraper::{ScraperError, ScraperFailureCause, ScraperImageRequest, ScraperMetadata},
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
    Transient,
    RateLimited,
    Configuration,
    Waiting,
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

impl PluginService {
    pub(crate) async fn run_episode_repairs(
        &self,
        images: ImageWriteService,
        mut shutdown: tokio::sync::watch::Receiver<bool>,
    ) {
        let mut cursor = (now() - 60, String::new());
        let mut delay = 60;
        loop {
            tokio::select! {
                _=shutdown.changed()=>return,
                _=tokio::time::sleep(Duration::from_secs(delay))=>{}
            }
            let at = now();
            // An index page always advances, even if every title is locked or already complete.
            match self
                .database
                .discover_episode_repairs((cursor.0, &cursor.1))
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
                                || *state == 1 && (title.trim().is_empty() || placeholder(title))
                        })
                        .map(|r| r.1)
                        .collect();
                    if self.database.queue_episode_repairs(&ids, at).await.is_err() {
                        tracing::warn!("could not queue missing episode artwork and text");
                    }
                }
                Err(_) => tracing::warn!("could not check episode index"),
            }
            delay = 60;
            let Ok(batch) = self.database.due_episode_repairs(at).await else {
                continue;
            };
            for (id, first, failures, mut frame_after) in batch {
                if *shutdown.borrow() {
                    return;
                }
                let previous_frame_after = frame_after;
                let result = self
                    .repair_episode(&id, &images, &mut frame_after)
                    .await
                    .unwrap_or_else(|e| e);
                let at = now();
                let mut errors = 0;
                let next = match result {
                    Outcome::Done => None,
                    Outcome::Waiting => Some(at + 6 * HOUR),
                    Outcome::Missing => Some(next_check(first, at)),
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
                    .finish_episode_repair(&id, next, errors, frame_after)
                    .await
                    .is_err()
                {
                    tracing::warn!("could not update episode repair schedule");
                }
                // Limit even a deep backlog to one video read per round.
                if delay > 60 || previous_frame_after != frame_after {
                    break;
                }
                // Serial dispatch bounds both the plugin rate and concurrent frame decoding.
                tokio::select! {_=shutdown.changed()=>return,_=tokio::time::sleep(Duration::from_secs(2))=>{}}
            }
        }
    }

    async fn repair_episode(
        &self,
        id: &str,
        images: &ImageWriteService,
        frame_after: &mut i64,
    ) -> Result<Outcome, Outcome> {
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
        let mut online =
            missing && cell.sources.scraper && mode == EpisodeImagePolicy::ScraperStill;
        let needs = Needs::for_item(&item).and_then(|mut needs| {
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
            if !online && !pending_text {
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
            }
        }
        if missing && (url.is_some() || screenshot && confirmed_empty && now() >= *frame_after) {
            if !db.episode_repair_enabled(id).await?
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
                *frame_after = now() + 7 * DAY;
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
                return Ok(Outcome::Missing);
            }
        }
        Ok(if text_failed {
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
    let item = db
        .text_repair_page("", None)
        .await?
        .pop()
        .ok_or("episode")?;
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
for line in sys.stdin:
    r=json.loads(line)
    p=r.get("params",{})
    result={}
    if r["method"]=="plugin.hello":
        result={"id":"org.lux.tmdb","apiVersion":1,"capabilities":["metadata.search","metadata.get","metadata.images"],"supportedItemTypes":["Episode","Series"]}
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
    let mut after = i64::MAX;
    assert_eq!(
        plugins.repair_episode(&item.id, &images, &mut after).await,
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
        plugins.repair_episode(&item.id, &images, &mut after).await,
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
