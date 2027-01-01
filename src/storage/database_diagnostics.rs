use super::*;
use serde_json::{Value, json};
use std::time::Duration;

const MAX_DIAGNOSTIC_RELATIONS: i64 = 10_000;

/// Row of the SQLite `dbstat` size aggregation.
///
/// `dbstat.name` is NULL for pages that belong to no table or index (freelist and overflow
/// pages), which the previous lenient read collapsed into the empty object name; it stays
/// optional here so the report is unchanged.
#[derive(Debug, sqlx::FromRow)]
struct SqliteDbstatObjectRow {
    name: Option<String>,
    bytes: i64,
    payload_bytes: i64,
    unused_bytes: i64,
    pages: i64,
}

/// Row of the SQLite `sqlite_master` index listing.
#[derive(Debug, sqlx::FromRow)]
struct SqliteSchemaIndexRow {
    name: String,
    tbl_name: String,
}

#[derive(Clone, Debug)]
pub struct DatabaseDiagnosticsSnapshot {
    pub collected_at: i64,
    pub details: Value,
}

impl Database {
    pub async fn collect_database_diagnostics(
        &self,
        include_relation_sizes: bool,
    ) -> Result<DatabaseDiagnosticsSnapshot, StorageError> {
        let details = self
            .collect_sqlite_diagnostics(include_relation_sizes)
            .await?;
        Ok(DatabaseDiagnosticsSnapshot {
            collected_at: current_unix_timestamp(),
            details,
        })
    }

    async fn collect_sqlite_diagnostics(
        &self,
        include_relation_sizes: bool,
    ) -> Result<Value, StorageError> {
        let page_size: i64 = self
            .query_scalar("PRAGMA page_size")
            .fetch_one(&self.pool)
            .await
            .map_err(|source| self.diagnostics_error(source))?;
        let page_count: i64 = self
            .query_scalar("PRAGMA page_count")
            .fetch_one(&self.pool)
            .await
            .map_err(|source| self.diagnostics_error(source))?;
        let freelist_count: i64 = self
            .query_scalar("PRAGMA freelist_count")
            .fetch_one(&self.pool)
            .await
            .map_err(|source| self.diagnostics_error(source))?;
        let engine_version: String = self
            .query_scalar("SELECT sqlite_version()")
            .fetch_one(&self.pool)
            .await
            .map_err(|source| self.diagnostics_error(source))?;
        let database_bytes = fs::metadata(&self.path)
            .await
            .map(|metadata| metadata.len())
            .unwrap_or(0);
        let wal_path = PathBuf::from(format!("{}-wal", self.path.display()));
        let wal_bytes = fs::metadata(wal_path)
            .await
            .map(|metadata| metadata.len())
            .unwrap_or(0);
        let mut relations = Vec::new();
        let tables: Vec<String> = self
            .query_scalar(
                "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name LIMIT ?",
            )
            .bind(MAX_DIAGNOSTIC_RELATIONS)
            .fetch_all(&self.pool)
            .await
            .map_err(|source| self.diagnostics_error(source))?;
        let indexes = self
            .query_as::<SqliteSchemaIndexRow>(
                "SELECT name, tbl_name FROM sqlite_master
             WHERE type = 'index' AND tbl_name NOT LIKE 'sqlite_%'
             ORDER BY name LIMIT ?",
            )
            .bind(MAX_DIAGNOSTIC_RELATIONS)
            .fetch_all(&self.pool)
            .await
            .map_err(|source| self.diagnostics_error(source))?;

        let (dbstat_available, mut object_sizes) = if include_relation_sizes {
            let dbstat_rows = tokio::time::timeout(
                Duration::from_secs(90),
                self.query_as::<SqliteDbstatObjectRow>(
                    "SELECT name, SUM(pgsize) AS bytes, SUM(payload) AS payload_bytes,
                        SUM(unused) AS unused_bytes, COUNT(*) AS pages
                 FROM dbstat GROUP BY name ORDER BY SUM(pgsize) DESC LIMIT ?",
                )
                .bind(MAX_DIAGNOSTIC_RELATIONS)
                .fetch_all(&self.pool),
            )
            .await;
            match dbstat_rows {
                Ok(Ok(rows)) => {
                    let mut sizes = HashMap::new();
                    for row in rows {
                        sizes.insert(
                            row.name.unwrap_or_default(),
                            json!({
                                "bytes": row.bytes,
                                "payloadBytes": row.payload_bytes,
                                "unusedBytes": row.unused_bytes,
                                "pages": row.pages,
                            }),
                        );
                    }
                    (true, sizes)
                }
                _ => (false, HashMap::new()),
            }
        } else {
            (false, HashMap::new())
        };

        let mut index_details = Vec::new();
        let mut index_bytes_by_table = HashMap::<String, i64>::new();
        for row in indexes {
            let size = object_sizes.remove(&row.name).unwrap_or(Value::Null);
            let index_bytes = size["bytes"].as_i64().unwrap_or_default();
            *index_bytes_by_table
                .entry(row.tbl_name.clone())
                .or_default() += index_bytes;
            index_details.push(json!({ "name": row.name, "table": row.tbl_name, "size": size }));
        }
        for name in tables {
            let table_size = object_sizes.remove(&name).unwrap_or(Value::Null);
            let table_bytes = table_size["bytes"].as_i64();
            let index_bytes = index_bytes_by_table.get(&name).copied().unwrap_or_default();
            let total_bytes = table_bytes.map(|bytes| bytes.saturating_add(index_bytes));
            relations.push(json!({
                "schema": "main", "name": name, "kind": "TABLE",
                "size": {
                    "tableBytes": table_bytes,
                    "indexBytes": if dbstat_available { Some(index_bytes) } else { None },
                    "totalBytes": total_bytes,
                    "payloadBytes": table_size["payloadBytes"],
                    "unusedBytes": table_size["unusedBytes"],
                    "pages": table_size["pages"],
                },
                "rowCountEstimate": null, "rowCountKind": "UNAVAILABLE",
                "liveTupleEstimate": null, "deadTupleEstimate": null,
            }));
        }
        relations.sort_by(|left, right| {
            right["size"]["totalBytes"]
                .as_i64()
                .unwrap_or_default()
                .cmp(&left["size"]["totalBytes"].as_i64().unwrap_or_default())
        });
        index_details.sort_by(|left, right| {
            right["size"]["bytes"]
                .as_i64()
                .unwrap_or_default()
                .cmp(&left["size"]["bytes"].as_i64().unwrap_or_default())
        });
        let relations_truncated = relations.len() as i64 >= MAX_DIAGNOSTIC_RELATIONS;
        let indexes_truncated = index_details.len() as i64 >= MAX_DIAGNOSTIC_RELATIONS;
        let schema_sizes = json!([{ "schema": "main", "totalBytes": relations.iter()
            .filter_map(|relation| relation["size"]["totalBytes"].as_i64())
            .fold(0_i64, i64::saturating_add) }]);

        Ok(json!({
            "backend": "SQLITE", "engineVersion": engine_version,
            "databaseName": "embedded", "databaseBytes": database_bytes,
            "databaseBytesKind": "EXACT_FILE_SIZE", "walBytes": wal_bytes,
            "pageSizeBytes": page_size, "pageCount": page_count,
            "freelistPages": freelist_count, "relations": relations,
            "indexes": index_details, "schemaSizes": schema_sizes,
            "queryStatistics": { "status": "NOT_APPLICABLE", "topStatements": [] },
            "relationSizesAvailable": dbstat_available,
            "relationSizesNote": if dbstat_available {
                "SQLite dbstat"
            } else if include_relation_sizes {
                "SQLite dbstat unavailable"
            } else {
                "SQLite dbstat skipped for automatic collection"
            },
            "relationsTruncated": relations_truncated,
            "indexesTruncated": indexes_truncated,
        }))
    }

    fn diagnostics_error(&self, source: sqlx::Error) -> StorageError {
        StorageError::Sqlx {
            path: self.path.clone(),
            source,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[tokio::test]
    async fn sqlite_diagnostics_can_skip_dbstat_for_automatic_collection() {
        let temp_dir = tempfile::tempdir().expect("temp dir");
        let config = Config {
            http_addr: "127.0.0.1:8097".parse().expect("address"),
            config_dir: temp_dir.path().join("config"),
        };
        let database = Database::connect(&config).await.expect("database");
        let report = database
            .collect_database_diagnostics(false)
            .await
            .expect("diagnostics");
        assert_eq!(report.details["relationSizesAvailable"], false);
        assert_eq!(
            report.details["relationSizesNote"],
            "SQLite dbstat skipped for automatic collection"
        );
    }

    #[tokio::test]
    async fn sqlite_database_diagnostics_report_file_and_relation_sizes_without_row_data() {
        let temp_dir = tempfile::tempdir().expect("temp dir");
        let config = Config {
            http_addr: "127.0.0.1:8097".parse().expect("address"),
            config_dir: temp_dir.path().join("config"),
        };
        let database = Database::connect(&config).await.expect("database");
        let report = database
            .collect_database_diagnostics(true)
            .await
            .expect("diagnostics");

        assert_eq!(report.details["backend"], "SQLITE");
        assert_eq!(
            report.details["queryStatistics"]["status"],
            "NOT_APPLICABLE"
        );
        assert!(report.details["databaseBytes"].as_u64().unwrap_or_default() > 0);
        assert!(report.details["pageCount"].as_i64().unwrap_or_default() > 0);
        assert!(
            report.details["relations"]
                .as_array()
                .is_some_and(|items| !items.is_empty())
        );
        assert!(
            report.details["relations"]
                .to_string()
                .contains("media_items")
        );
        assert!(
            report.details["relations"]
                .to_string()
                .contains("rowCountKind")
        );
        if report.details["relationSizesAvailable"] == true {
            assert!(
                report.details["relations"]
                    .to_string()
                    .contains("totalBytes")
            );
            assert!(report.details["indexes"].as_array().is_some());
        } else {
            assert_eq!(
                report.details["relationSizesNote"],
                "SQLite dbstat unavailable"
            );
        }
        assert!(
            !report
                .details
                .to_string()
                .contains(config.config_dir.to_string_lossy().as_ref())
        );
        database.close().await;
    }

    /// The diagnostic projections are decoded through named row structs, so a projection that
    /// drifts from its struct is a `ColumnNotFound` instead of a silently defaulted field.
    #[tokio::test]
    async fn diagnostic_row_structs_decode_their_columns_and_reject_a_missing_one() {
        use sqlx::FromRow;

        let temp_dir = tempfile::tempdir().expect("temp dir");
        let config = Config {
            http_addr: "127.0.0.1:8097".parse().expect("address"),
            config_dir: temp_dir.path().join("config"),
        };
        let database = Database::connect(&config).await.expect("database");

        let dbstat = sqlx::query(
            "SELECT NULL AS name, 4096 AS bytes, 1024 AS payload_bytes,
                    2048 AS unused_bytes, 3 AS pages",
        )
        .fetch_one(database.pool())
        .await
        .expect("dbstat projection");
        let dbstat = SqliteDbstatObjectRow::from_row(&dbstat).expect("dbstat row");
        assert_eq!(dbstat.name, None);
        assert_eq!(dbstat.bytes, 4096);
        assert_eq!(dbstat.payload_bytes, 1024);
        assert_eq!(dbstat.unused_bytes, 2048);
        assert_eq!(dbstat.pages, 3);

        let index = sqlx::query("SELECT 'idx_a' AS name, 'table_a' AS tbl_name")
            .fetch_one(database.pool())
            .await
            .expect("index projection");
        let index = SqliteSchemaIndexRow::from_row(&index).expect("index row");
        assert_eq!(index.name, "idx_a");
        assert_eq!(index.tbl_name, "table_a");

        let missing = sqlx::query("SELECT 1 AS other")
            .fetch_one(database.pool())
            .await
            .expect("placeholder row");
        let errors = [
            SqliteDbstatObjectRow::from_row(&missing).expect_err("dbstat columns must not decode"),
            SqliteSchemaIndexRow::from_row(&missing)
                .expect_err("schema index columns must not decode"),
        ];
        for error in errors {
            assert!(
                matches!(error, sqlx::Error::ColumnNotFound(_)),
                "unexpected decode error: {error}"
            );
        }
        database.close().await;
    }
}
