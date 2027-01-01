use super::{people::PeopleService, strm_probe::StrmProbeService};
use crate::storage::{IntegrityIssue, IntegrityRow};

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct IntegrityPage {
    items: Vec<IntegrityRow>,
    has_next: bool,
    checked: usize,
    total_sources: i64,
    indexed_sources: i64,
    auto_new: bool,
    selected_libraries: usize,
}

impl StrmProbeService {
    pub(crate) async fn integrity_page(
        &self,
        people: &PeopleService,
        issue: IntegrityIssue,
        library: &str,
        offset: i64,
        limit: i64,
    ) -> Result<IntegrityPage, ()> {
        let limit = limit.clamp(1, 100);
        let (total_sources, indexed_sources) = self
            .database
            .integrity_coverage(library)
            .await
            .map_err(|_| ())?;
        let mut items = self
            .database
            .integrity_rows(issue, library, offset, limit + 1)
            .await
            .map_err(|_| ())?;
        let has_next = items.len() > limit as usize;
        items.truncate(limit as usize);
        let checked = items.len();
        if matches!(issue, IntegrityIssue::Title) {
            items.retain(|item| {
                item.title.trim().is_empty()
                    || super::plugins::text_repair::placeholder(&item.title)
            });
        }
        if matches!(issue, IntegrityIssue::Avatar) {
            let ids = items.iter().map(|item| item.id.clone()).collect::<Vec<_>>();
            let actors = people.list_items_actors(&ids).await.map_err(|_| ())?;
            items.retain(|item| {
                actors
                    .get(&item.id)
                    .is_some_and(|cast| cast.iter().any(|a| a.image_url.is_none()))
            });
        }
        let settings = self
            .plugins
            .enabled_media_info_settings()
            .await
            .map_err(|_| ())?;
        let auto_new = settings.as_ref().is_some_and(|s| {
            s.auto_new
                && s.media_info_enabled
                && (library.is_empty()
                    || s.library_ids.is_empty()
                    || s.library_ids.iter().any(|id| id.to_string() == library))
        });
        let selected_libraries = settings.map_or(0, |s| s.library_ids.len());
        Ok(IntegrityPage {
            items,
            has_next,
            checked,
            total_sources,
            indexed_sources,
            auto_new,
            selected_libraries,
        })
    }
}
