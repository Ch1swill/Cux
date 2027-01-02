use super::*;
use crate::{
    application::{
        metadata::{MetadataField, MetadataSource},
        nfo::{MetadataWriteRequest, MetadataWriteService, NfoWriteService},
        plugin_protocol::{HostTaskReportProgressRequest, PluginManifest},
        scraper::{ScraperGetRequest, ScraperItemType, provider_id_for_key},
    },
    storage::StoredTextRepairItem,
};
use std::collections::{BTreeMap, BTreeSet};
mod episodes;
mod translation;
use translation::{Translator, chinese, english};
const TASK: &str = "PLUGIN_TASK:text-repair";
const CURSOR: &str = "cursor";
const ID: &str = TEXT_REPAIR_ID;

pub(super) fn plugin() -> Option<DiscoveredPlugin> {
    let manifest = PluginManifest::from_value(json!({
        "formatVersion":1,"id":ID,"name":"中文简介与集名补全",
        "description":"自动为已启用媒体库中的电影和单集补中文简介，修复占位集名。按库内刮削器顺序查找，跳过锁定字段，写回本地 NFO。默认每天 03:00 执行。",
        "version":env!("CARGO_PKG_VERSION"),"apiVersion":PLUGIN_API_VERSION_V2,
        "runtime":{"kind":"builtin","entrypoint":"builtin"},
        "type":PLUGIN_TYPE_GENERAL,"category":"AUTOMATION","capabilities":[TASKS_RUN_CAPABILITY],
        "scheduledTasks":[{"taskType":TASK,"ownerType":"GLOBAL","name":"中文简介与集名补全",
        "description":"仅补缺失或英文简介及占位集名，结果见内置插件日志。","scheduleConfigKey":"schedule","defaultSchedule":"0 3 * * *"}],
        "configFields":[
            {"key":"schedule","type":"text","label":"执行计划（Cron）","required":true,"defaultValue":"0 3 * * *"},
            {"key":"batchSize","type":"number","minimum":1,"maximum":500,"label":"每次最多处理条目","required":true,"defaultValue":100},
            {"key":"translationKey","type":"password","sensitive":true,"required":false,"label":"OpenAI API Key（可选）",
             "description":"留空时只使用媒体库刮削器。配置后，找不到中文简介时会将英文简介发给 OpenAI 翻译，可能产生费用。沿用服务器代理。"},
            {"key":"model","type":"text","label":"翻译模型","required":true,"defaultValue":"gpt-4o-mini"}
        ],
        "permissions":{"network":["api.openai.com"],"filesystem":[]},"files":[]
    })).map_err(|error|tracing::error!(%error,"invalid built-in text repair manifest")).ok()?;
    let path = PathBuf::from(format!("builtin://{ID}"));
    Some(DiscoveredPlugin {
        manifest,
        source_path: path.clone(),
        root_path: path,
        entrypoint: PathBuf::from("builtin"),
        icon_path: None,
        is_archive: false,
        builtin: true,
    })
}

pub(crate) fn placeholder(title: &str) -> bool {
    let lower = title.trim().to_ascii_lowercase();
    let digits = lower
        .strip_prefix('第')
        .and_then(|s| s.strip_suffix('集'))
        .or_else(|| lower.strip_prefix("episode"))
        .or_else(|| lower.strip_prefix("ep"))
        .or_else(|| lower.strip_prefix('e'))
        .or_else(|| lower.strip_prefix('#'))
        .unwrap_or(&lower)
        .trim();
    !digits.is_empty() && digits.len() <= 6 && digits.bytes().all(|b| b.is_ascii_digit())
}

#[derive(Default)]
struct Patch {
    title: Option<String>,
    overview: Option<String>,
    error: bool,
}
struct Needs {
    title: bool,
    overview: bool,
    locks: BTreeSet<MetadataField>,
}

impl Needs {
    fn for_item(item: &StoredTextRepairItem) -> Option<Self> {
        let locks: BTreeSet<MetadataField> =
            serde_json::from_str(item.locked_fields_json.as_deref().unwrap_or("[]")).ok()?;
        let title = item.item_type == "EPISODE"
            && (item.title.trim().is_empty() || placeholder(&item.title))
            && !locks.contains(&MetadataField::Title);
        let overview = item
            .overview
            .as_deref()
            .is_none_or(|s| s.trim().is_empty() || english(s))
            && !locks.contains(&MetadataField::Overview);
        (title || overview).then_some(Self {
            title,
            overview,
            locks,
        })
    }
    fn satisfied(&self, patch: &Patch) -> bool {
        (!self.title || patch.title.is_some()) && (!self.overview || patch.overview.is_some())
    }
}

fn request(item: &StoredTextRepairItem, id: &str, language: &str) -> Option<ScraperGetRequest> {
    if item.item_type == "MOVIE" {
        return Some(ScraperGetRequest::new(ScraperItemType::Movie, id, language));
    }
    let season = i32::try_from(item.season_number?).ok()?;
    let episode = i32::try_from(item.episode_number?).ok()?;
    (season >= 0 && episode > 0)
        .then(|| ScraperGetRequest::for_episode(id, season, episode, language))
}

#[derive(Default)]
struct Stats {
    attempted: u64,
    changed: u64,
    titles: u64,
    overviews: u64,
    errors: u64,
    conflicts: u64,
}
impl Stats {
    fn summary(&self) -> String {
        let percent = self.changed * 100 / self.attempted.max(1);
        format!(
            "已更新 {}/{} 条（{}%），集名 {}，简介 {}，冲突跳过 {}，遇到错误 {} 条",
            self.changed,
            self.attempted,
            percent,
            self.titles,
            self.overviews,
            self.conflicts,
            self.errors
        )
    }
}

impl PluginService {
    pub(super) async fn spawn_text_repair(&self, run_id: String) {
        *self.text_repair_run.lock().await = Some(run_id.clone());
        let service = self.clone();
        tokio::spawn(async move {
            let mut stats = Stats::default();
            let result = service.repair_batch(&run_id, &mut stats).await;
            let active = service
                .text_repair_run
                .lock()
                .await
                .take_if(|id| id == &run_id)
                .is_some();
            let status = if result.is_err() {
                "任务中断，请检查配置和数据库"
            } else if !active {
                "已取消"
            } else {
                "已完成"
            };
            let message = format!("{status}，{}", stats.summary());
            service
                .builtin_logs
                .record(
                    ID,
                    if result.is_err() { "stderr" } else { "info" },
                    message.clone(),
                )
                .await;
            service
                .repair_progress(&run_id, stats.attempted, message, Some(100))
                .await;
            service
                .task_tracker
                .finish(ID, TASK, "global", &run_id)
                .await;
        });
    }

    async fn repair_progress(
        &self,
        run_id: &str,
        count: u64,
        message: String,
        progress: Option<u8>,
    ) {
        let _ = self
            .task_tracker
            .report_progress(
                ID,
                &HostTaskReportProgressRequest {
                    run_id: run_id.to_owned(),
                    progress,
                    processed: Some(count),
                    total: None,
                    message: Some(message),
                },
            )
            .await;
    }

    async fn repairing(&self, run_id: &str) -> bool {
        self.text_repair_run.lock().await.as_deref() == Some(run_id)
    }

    async fn repair_batch(
        &self,
        run_id: &str,
        stats: &mut Stats,
    ) -> Result<(), PluginServiceError> {
        if !self.plugin_state(ID).await?.1 {
            return Ok(());
        }
        let config = self.plugin_config_values(ID).await?;
        let translator = Translator::new(&config, self.proxy_url.as_deref())?;
        let limit = config
            .get("batchSize")
            .and_then(Value::as_u64)
            .unwrap_or(100)
            .clamp(1, 500);
        let mut after = self
            .database
            .plugin_kv_get(ID, CURSOR)
            .await?
            .and_then(|v| serde_json::from_str::<String>(&v.value_json).ok())
            .unwrap_or_default();
        let mut libraries = HashMap::new();
        let started = Instant::now();
        // Cap both the candidate lookups and the amount of local index work per run.
        for _ in 0..80 {
            if !self.repairing(run_id).await {
                break;
            }
            let page = self.database.text_repair_page(&after, None).await?;
            let last_id = page.last().map(|item| item.id.clone());
            let final_page = page.len() < 128;
            for item in page {
                if !self.repairing(run_id).await
                    || stats.attempted >= limit
                    || started.elapsed() >= Duration::from_secs(3600)
                {
                    break;
                }
                after.clone_from(&item.id);
                let Some(needs) = Needs::for_item(&item) else {
                    continue;
                };
                if !libraries.contains_key(&item.library_id) {
                    let mut scrapers: Vec<_> = self
                        .database
                        .list_library_scrapers(&item.library_id)
                        .await?
                        .into_iter()
                        .map(|s| s.scraper_id)
                        .collect();
                    if scrapers.is_empty() {
                        scrapers.extend(item.scraper_id.iter().cloned());
                    }
                    libraries.insert(item.library_id.clone(), scrapers);
                }
                let Some(scrapers) = libraries.get(&item.library_id) else {
                    continue;
                };
                if item.tmdb_expired != 0
                    && !scrapers.is_empty()
                    && scrapers
                        .iter()
                        .all(|s| matches!(s.as_str(), TMDB_PLUGIN_ID | "tmdb"))
                {
                    continue;
                }
                if scrapers.is_empty() && translator.is_none() {
                    continue;
                }
                let patch = self
                    .lookup_text(run_id, &item, &needs, scrapers, translator.as_ref())
                    .await;
                if !self.repairing(run_id).await {
                    break;
                }
                stats.attempted += 1;
                let mut error = patch.error;
                if patch.title.is_some() || patch.overview.is_some() {
                    match self.apply_text(Some(run_id), &item, &needs, &patch).await {
                        Ok(true) => {
                            stats.changed += 1;
                            stats.titles += u64::from(patch.title.is_some());
                            stats.overviews += u64::from(patch.overview.is_some());
                        }
                        Ok(false) => stats.conflicts += 1,
                        Err(()) => error = true,
                    }
                }
                stats.errors += u64::from(error);
                if stats.attempted == 1 || stats.attempted.is_multiple_of(10) {
                    self.repair_progress(run_id, stats.attempted, stats.summary(), None)
                        .await;
                }
            }
            if final_page && last_id.as_ref().is_none_or(|id| id == &after) {
                self.database.plugin_kv_delete(ID, CURSOR).await?;
                break;
            }
            self.database
                .plugin_kv_set(ID, CURSOR, &json!(after).to_string(), 4096)
                .await?;
            if stats.attempted >= limit || started.elapsed() >= Duration::from_secs(3600) {
                break;
            }
        }
        Ok(())
    }

    async fn lookup_text(
        &self,
        run_id: &str,
        item: &StoredTextRepairItem,
        needs: &Needs,
        scrapers: &[String],
        translator: Option<&Translator>,
    ) -> Patch {
        let ids: BTreeMap<String, String> = item
            .provider_ids_json
            .as_deref()
            .and_then(|s| serde_json::from_str(s).ok())
            .unwrap_or_default();
        let mut patch = Patch::default();
        let mut source = item
            .overview
            .as_deref()
            .filter(|s| english(s))
            .map(str::to_owned);
        let mut fallback_title = None;
        // Prefer localized metadata from every configured provider before falling back to English.
        for language in ["zh-CN", "en-US"] {
            for scraper in scrapers {
                if needs.satisfied(&patch) || !self.repairing(run_id).await {
                    return patch;
                }
                if language == "en-US"
                    && (!needs.title || patch.title.is_some() || fallback_title.is_some())
                    && (!needs.overview
                        || patch.overview.is_some()
                        || translator.is_none()
                        || source.is_some())
                {
                    break;
                }
                if item.tmdb_expired != 0 && matches!(scraper.as_str(), TMDB_PLUGIN_ID | "tmdb") {
                    continue;
                }
                let Ok(client) = self.scraper_client(scraper).await else {
                    patch.error = true;
                    continue;
                };
                if !client.supports_item_type(&item.item_type) {
                    continue;
                }
                let Some(id) = provider_id_for_key(&ids, client.provider_key())
                    .map(str::trim)
                    .filter(|id| id.len() <= 256 && !id.chars().any(char::is_control))
                else {
                    continue;
                };
                let Some(req) = request(item, id, language) else {
                    continue;
                };
                let Ok(data) = client.get(req).await else {
                    patch.error = true;
                    continue;
                };
                if needs.title
                    && patch.title.is_none()
                    && let Some(title) = data.title.as_deref().map(str::trim).filter(|s| {
                        !s.is_empty()
                            && s.len() <= 512
                            && !placeholder(s)
                            && !s.chars().any(char::is_control)
                    })
                {
                    if chinese(title) {
                        patch.title = Some(title.to_owned());
                    } else if fallback_title.is_none() {
                        fallback_title = Some(title.to_owned());
                    }
                }
                if needs.overview
                    && patch.overview.is_none()
                    && let Some(plot) = data.overview.as_deref().map(str::trim).filter(|s| {
                        s.len() <= 32768
                            && !s
                                .chars()
                                .any(|c| c.is_control() && !matches!(c, '\t' | '\n' | '\r'))
                    })
                {
                    if chinese(plot) {
                        patch.overview = Some(plot.to_owned());
                    } else if english(plot) && source.is_none() {
                        source = Some(plot.to_owned());
                    }
                }
            }
        }
        patch.title = patch.title.or(fallback_title);
        if needs.overview
            && patch.overview.is_none()
            && let (Some(translator), Some(source)) = (translator, source)
            && self.repairing(run_id).await
        {
            patch.overview = translator.translate(&source).await;
            patch.error |= patch.overview.is_none();
        }
        patch
    }

    async fn apply_text(
        &self,
        run_id: Option<&str>,
        item: &StoredTextRepairItem,
        needs: &Needs,
        patch: &Patch,
    ) -> Result<bool, ()> {
        let _guard =
            crate::application::candidates::acquire_metadata_selection_lock(&item.id).await;
        let db = &self.database;
        // Recheck the series identity, availability, locks and text after slow provider calls.
        if db
            .text_repair_page("", Some(&item.id))
            .await
            .map_err(|_| ())?
            .first()
            != Some(item)
        {
            return Ok(false);
        }
        let current = db
            .find_media_item_metadata(&item.id)
            .await
            .map_err(|_| ())?
            .ok_or(())?;
        let year = current
            .production_year
            .map(i32::try_from)
            .transpose()
            .map_err(|_| ())?;
        if let Some(local) =
            NfoWriteService::new_with_config_dir(db.clone(), self.config_dir.clone())
                .read_item_projection(&item.id)
                .await
                .map_err(|_| ())?
        {
            let nfo = local.metadata;
            if nfo.title.as_ref().is_some_and(|v| v != &item.title)
                || nfo.overview.is_some() && nfo.overview != item.overview
                || nfo.original_title.is_some() && nfo.original_title != current.original_title
                || nfo.production_year.is_some() && nfo.production_year != year
            {
                return Ok(false);
            }
        }
        let allowed = match run_id {
            Some(id) => self.repairing(id).await,
            None => db.episode_repair_enabled(&item.id).await.map_err(|_| ())?,
        };
        if !allowed {
            return Ok(false);
        }
        let request = MetadataWriteRequest {
            title: patch.title.clone().unwrap_or_else(|| item.title.clone()),
            overview: patch.overview.clone().or_else(|| item.overview.clone()),
            production_year: year,
            original_title: current.original_title,
            locked_fields: needs.locks.clone(),
        };
        MetadataWriteService::new_with_config_dir(db.clone(), self.config_dir.clone())
            .write_metadata_under_selection_lock(&item.id, request, true, MetadataSource::Fallback)
            .await
            .map_err(|_| ())?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_only_placeholder_episode_titles_and_replaceable_plots() {
        for title in ["第 1 集", "Episode 2", "e03", "EP 4", "#5", "6"] {
            assert!(placeholder(title));
        }
        for title in ["第1集 开端", "Episode Zero", "E9回家", "最后一天", "EP"] {
            assert!(!placeholder(title));
        }
        let mut item = StoredTextRepairItem {
            id: "i".into(),
            library_id: "l".into(),
            scraper_id: None,
            item_type: "MOVIE".into(),
            title: "1917".into(),
            overview: Some("The family is back.".into()),
            locked_fields_json: None,
            provider_ids_json: None,
            season_number: None,
            episode_number: None,
            tmdb_expired: 0,
            tmdb_empty: 0,
        };
        assert!(Needs::for_item(&item).is_some_and(|n| !n.title && n.overview));
        item.overview = Some("已有中文简介".into());
        assert!(Needs::for_item(&item).is_none());
        item.item_type = "EPISODE".into();
        item.title = "第 1 集".into();
        item.locked_fields_json = Some(r#"["title"]"#.into());
        assert!(Needs::for_item(&item).is_none());
        item.locked_fields_json = Some("bad JSON".into());
        assert!(Needs::for_item(&item).is_none());
        assert!(request(&item, "123", "zh-CN").is_none());
    }
}
