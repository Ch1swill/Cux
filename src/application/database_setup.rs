use crate::{
    config::{Config, DatabaseBackend, DatabaseConfiguration, DatabaseConfigurationError},
    storage::{Database, StorageError},
};

#[derive(Clone)]
pub struct DatabaseSetupService {
    config: Config,
    database: Database,
}

impl DatabaseSetupService {
    pub fn new(config: Config, database: Database) -> Self {
        Self { config, database }
    }

    pub async fn status(&self) -> Result<DatabaseSetupStatus, DatabaseSetupError> {
        let selected = self.config.load_explicit_database_configuration().await?;
        Ok(DatabaseSetupStatus {
            configured: selected.is_some(),
            backend: selected.as_ref().map(DatabaseConfiguration::backend),
            current_backend: self.database.backend(),
            restart_required: false,
        })
    }

    pub async fn test(&self) -> Result<(), DatabaseSetupError> {
        self.database
            .probe_write()
            .await
            .map_err(DatabaseSetupError::Storage)
    }

    pub async fn select(
        &self,
        configuration: &DatabaseConfiguration,
    ) -> Result<DatabaseSelectionResult, DatabaseSetupError> {
        self.test().await?;
        self.config
            .save_database_configuration(configuration)
            .await?;
        Ok(DatabaseSelectionResult {
            backend: configuration.backend(),
            restart_required: false,
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DatabaseSetupStatus {
    pub configured: bool,
    pub backend: Option<DatabaseBackend>,
    pub current_backend: DatabaseBackend,
    pub restart_required: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DatabaseSelectionResult {
    pub backend: DatabaseBackend,
    pub restart_required: bool,
}

#[derive(Debug)]
pub enum DatabaseSetupError {
    Configuration(DatabaseConfigurationError),
    Storage(StorageError),
}

impl From<DatabaseConfigurationError> for DatabaseSetupError {
    fn from(error: DatabaseConfigurationError) -> Self {
        Self::Configuration(error)
    }
}

impl std::fmt::Display for DatabaseSetupError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Configuration(error) => error.fmt(formatter),
            Self::Storage(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for DatabaseSetupError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Configuration(error) => Some(error),
            Self::Storage(error) => Some(error),
        }
    }
}
