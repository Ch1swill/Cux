-- Match the unfiltered history window in the operations console. Only expand
-- failed items of those metadata jobs, never hydrate entire successful batches.
WITH
metadata AS (
    SELECT id, library_id, mode, status, error, created_at, finished_at
    FROM metadata_reidentify_jobs ORDER BY created_at DESC, id DESC LIMIT 50
),
probes AS (
    SELECT id, library_id, target_source_id, target_scan_job_id, media_info_enabled,
           thumbnail_enabled, write_sidecars, status, created_at, finished_at
    FROM strm_probe_jobs ORDER BY created_at DESC, id DESC LIMIT 50
),
scans AS (
    SELECT id, library_id, job_type, status, error, created_at, finished_at
    FROM scan_jobs ORDER BY created_at DESC, id DESC LIMIT 50
),
covers AS (
    SELECT id, library_id, status, created_at, finished_at
    FROM library_cover_jobs ORDER BY created_at DESC, id DESC LIMIT 50
),
-- A successful item in a partially failed batch also resolves its earlier failures.
-- An unrelated update to media_items, cancellation or a pending retry does not.
results(kind, job_id, scope, library_id, item_id, status, event_at, error, candidates, job_type) AS (
    SELECT 'metadata', j.id, i.item_id, m.library_id, i.item_id, j.status,
           i.updated_at, i.error, i.candidate_count, j.mode
    FROM metadata j
    JOIN metadata_reidentify_job_items i ON i.job_id=j.id AND i.status='FAILED'
    JOIN media_items m ON m.id=i.item_id
    WHERE j.status IN ('DEFERRED','FAILED','COMPLETED_WITH_ISSUES')
      AND m.removed_at IS NULL AND m.merged_into_item_id IS NULL
      AND NOT EXISTS (
          SELECT 1 FROM metadata_reidentify_job_items ok
          WHERE ok.item_id=i.item_id AND ok.status='COMPLETED'
            AND (ok.updated_at,ok.job_id) > (i.updated_at,i.job_id)
      )
    UNION ALL
    -- Worker-level failures may not have reached an individual item.
    SELECT 'metadata', j.id, j.id, j.library_id, NULL, j.status,
           coalesce(j.finished_at,j.created_at), j.error, 0, j.mode
    FROM metadata j WHERE j.status='FAILED'
      AND NOT EXISTS (SELECT 1 FROM metadata_reidentify_job_items i WHERE i.job_id=j.id AND i.status='FAILED')
    UNION ALL
    SELECT 'strm', j.id, json_array(j.target_source_id,j.target_scan_job_id,
           j.media_info_enabled,j.thumbnail_enabled,j.write_sidecars),
           j.library_id, s.item_id, j.status, coalesce(j.finished_at,j.created_at),
           CASE WHEN s.probe_error LIKE 'media info was saved but the mediainfo.json sidecar could not be written:%'
                THEN 'MEDIA_INFO_WRITE_FAILED' ELSE 'PROBE_FAILED' END, 0, 'STRM_MEDIA_INFO'
    FROM probes j LEFT JOIN media_sources s ON s.id=j.target_source_id
    WHERE j.status IN ('FAILED','COMPLETED')
      AND (j.target_source_id IS NULL OR s.id IS NOT NULL)
      AND NOT (j.status='FAILED' AND j.thumbnail_enabled=0 AND j.media_info_enabled=1
               AND s.probe_status IS 'READY' AND s.updated_at>coalesce(j.finished_at,j.created_at))
    UNION ALL
    SELECT 'cover', id, library_id, library_id, NULL, status,
           coalesce(finished_at,created_at), NULL, 0, 'AUTO_LIBRARY_COVER'
    FROM covers WHERE status IN ('FAILED','COMPLETED')
    UNION ALL
    -- Incremental scans only cover their own paths. If those are unavailable
    -- never let a successful scan of another folder clear an unknown target.
    SELECT 'scan', j.id, CASE WHEN j.job_type='RECONCILE_LIBRARY' THEN j.job_type
             ELSE coalesce((SELECT json_group_array(json_array(library_root_id,relative_path))
                 FROM (SELECT library_root_id,relative_path FROM scan_job_paths
                       WHERE job_id=j.id ORDER BY library_root_id,relative_path)
                 HAVING count(*)>0), j.id) END,
           j.library_id, NULL, j.status, coalesce(j.finished_at,j.created_at), j.error, 0, j.job_type
    FROM scans j WHERE j.status IN ('FAILED','COMPLETED')
      AND coalesce(j.error,'')<>'POSTPROCESSING_FAILED'
),
ranked AS (
    SELECT *, row_number() OVER target AS position,
           sum(status='COMPLETED') OVER target AS successes
    FROM results
    WINDOW target AS (PARTITION BY kind, library_id, scope ORDER BY event_at DESC, job_id DESC)
),
unresolved AS (
    SELECT *, count(*) OVER (PARTITION BY kind, library_id, scope) AS occurrences
    FROM ranked WHERE successes=0
),
page AS (
    SELECT kind, job_id, library_id, item_id, error, candidates, occurrences, status, job_type,
           event_at, count(*) OVER () AS total
    FROM unresolved u WHERE position=1
      -- Check the latest failure only, so fixing the NFO cannot resurrect an
      -- earlier scraper error for the same item.
      AND NOT (u.error IS 'METADATA_NFO_WRITE_FAILED' AND EXISTS (
          SELECT 1 FROM media_items x LEFT JOIN media_item_nfo_cache n ON n.item_id=x.id
          WHERE x.id=u.item_id AND (
              (n.updated_at>u.event_at AND n.fingerprint IS NOT NULL)
              OR (x.updated_at>u.event_at AND x.metadata_fingerprint IS NOT NULL
                  AND json_valid(x.metadata_provenance_json)
                  AND json_extract(x.metadata_provenance_json,'$.title')='LOCAL_NFO')
          )
      ))
    ORDER BY event_at DESC, job_id DESC, item_id LIMIT ? OFFSET ?
)
SELECT page.*, m.title, series.title AS series, m.season_number, m.episode_number
FROM page LEFT JOIN media_items m ON m.id=page.item_id
LEFT JOIN media_items series ON series.id=m.series_id
ORDER BY page.event_at DESC, page.job_id DESC, page.item_id
