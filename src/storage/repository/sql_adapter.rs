use super::*;

#[derive(Debug)]
pub enum StorageError {
    Configuration(DatabaseConfigurationError),
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    Sqlx {
        path: PathBuf,
        source: sqlx::Error,
    },
    Migration {
        path: PathBuf,
        source: MigrateError,
    },
    Conflict(String),
    Serialization(String),
    LastManager,
    /// The configuration directory belongs to a server that has been set up before, but the
    /// database it points at is missing or empty.
    ///
    /// Refusing here is the difference between a loud failure and a silent one: opening a missing
    /// SQLite file creates it, migrations then build an empty schema, and the next request shows a
    /// setup wizard over data the operator believes still exists.
    EmptyDatabase {
        path: PathBuf,
    },
}

impl StorageError {
    pub(crate) fn is_unique_violation(&self) -> bool {
        matches!(
            self,
            Self::Sqlx { source, .. }
                if source
                    .as_database_error()
                    .is_some_and(|error| error.is_unique_violation())
        )
    }
}

impl std::fmt::Display for StorageError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Configuration(source) => write!(formatter, "数据库配置无效: {source}"),
            Self::Io { path, source } => {
                write!(formatter, "database path '{}': {source}", path.display())
            }
            Self::Sqlx { path, source } => {
                write!(formatter, "database '{}': {source}", path.display())
            }
            Self::Migration { path, source } => {
                write!(
                    formatter,
                    "database migration '{}': {source}",
                    path.display()
                )
            }
            Self::Conflict(source) => write!(formatter, "database conflict: {source}"),
            Self::Serialization(source) => {
                write!(formatter, "database serialization failed: {source}")
            }
            Self::LastManager => {
                formatter.write_str("at least one active server manager is required")
            }
            Self::EmptyDatabase { path } => write!(
                formatter,
                "配置目录已初始化但数据库为空: '{}'。请确认数据卷已正确挂载并恢复该数据库；如果确实要从空库重新开始，删除配置目录中的 server-state.json 后再启动",
                path.display()
            ),
        }
    }
}

/// The SQL text types the `Database::query*` entry points accept.
pub(in crate::storage) trait AdaptSqlText {
    /// Hands the text back untouched, with no rewriting and no allocation.
    fn into_sql_str(self) -> sqlx::SqlStr;
}

impl AdaptSqlText for &'static str {
    #[inline]
    fn into_sql_str(self) -> sqlx::SqlStr {
        sqlx::SqlStr::from_static(self)
    }
}

/// A `SqlStr` of unknown provenance is never memoized: it may own a heap buffer.
impl AdaptSqlText for sqlx::SqlStr {
    #[inline]
    fn into_sql_str(self) -> sqlx::SqlStr {
        self
    }
}

/// `AssertSqlSafe(..)` marks dynamically built SQL, so it always takes the uncached path.
impl<T> AdaptSqlText for sqlx::AssertSqlSafe<T>
where
    sqlx::AssertSqlSafe<T>: sqlx::SqlSafeStr,
{
    #[inline]
    fn into_sql_str(self) -> sqlx::SqlStr {
        sqlx::SqlSafeStr::into_sql_str(self)
    }
}

impl std::error::Error for StorageError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Configuration(source) => Some(source),
            Self::Io { source, .. } => Some(source),
            Self::Sqlx { source, .. } => Some(source),
            Self::Migration { source, .. } => Some(source),
            Self::Conflict(_)
            | Self::LastManager
            | Self::Serialization(_)
            | Self::EmptyDatabase { .. } => None,
        }
    }
}
