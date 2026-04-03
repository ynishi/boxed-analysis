use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::RwLock;

use super::docker::{self, DockerClient, DockerError, ExecOutput};

const MAX_SESSIONS: usize = 5;

/// Errors from session management operations.
#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    #[error("max sessions ({MAX_SESSIONS}) reached — stop an existing session first")]
    MaxSessionsReached,

    #[error("session not found: {0}")]
    SessionNotFound(String),

    #[error("root path does not exist: {0}")]
    RootNotFound(PathBuf),

    #[error("root path is not a directory: {0}")]
    RootNotDirectory(PathBuf),

    #[error(transparent)]
    Docker(#[from] DockerError),

    #[error("failed to resolve root path: {0}")]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, SessionError>;

/// Information about an active session.
#[derive(Debug, Clone)]
pub struct SessionInfo {
    pub session_id: String,
    pub container_id: String,
    pub engine: String,
    pub root: PathBuf,
    pub created_at: Instant,
}

/// Manages container sessions.
#[derive(Clone)]
pub struct ContainerManager {
    docker: Arc<DockerClient>,
    sessions: Arc<RwLock<HashMap<String, SessionInfo>>>,
}

impl ContainerManager {
    pub fn new() -> Result<Self> {
        let docker = DockerClient::new()?;
        Ok(Self {
            docker: Arc::new(docker),
            sessions: Arc::new(RwLock::new(HashMap::new())),
        })
    }

    /// Start a new container session.
    pub async fn session_start(&self, root: &Path, engine: Option<&str>) -> Result<SessionInfo> {
        let sessions = self.sessions.read().await;
        if sessions.len() >= MAX_SESSIONS {
            return Err(SessionError::MaxSessionsReached);
        }
        drop(sessions);

        let canonical_root = tokio::fs::canonicalize(root)
            .await
            .map_err(|_| SessionError::RootNotFound(root.to_path_buf()))?;

        if !canonical_root.is_dir() {
            return Err(SessionError::RootNotDirectory(canonical_root));
        }

        let session_id = uuid::Uuid::new_v4().to_string();
        let default_image = docker::default_image();
        let engine = engine.unwrap_or(&default_image);
        let container_name = format!("boxed-{}", &session_id[..8]);

        self.docker.ensure_image(engine).await?;

        let container_id = self
            .docker
            .spawn(&container_name, engine, &canonical_root)
            .await?;

        let info = SessionInfo {
            session_id: session_id.clone(),
            container_id: container_id[..12].to_string(),
            engine: engine.to_string(),
            root: canonical_root,
            created_at: Instant::now(),
        };

        self.sessions.write().await.insert(session_id, info.clone());

        Ok(info)
    }

    /// Execute a command in a session's container.
    pub async fn exec(
        &self,
        session_id: &str,
        command: &str,
        working_dir: Option<&str>,
    ) -> Result<ExecOutput> {
        let sessions = self.sessions.read().await;
        let info = sessions
            .get(session_id)
            .ok_or_else(|| SessionError::SessionNotFound(session_id.to_string()))?;
        let container_id = info.container_id.clone();
        drop(sessions);

        Ok(self
            .docker
            .exec(&container_id, command, working_dir)
            .await?)
    }

    /// Stop a session and remove its container.
    pub async fn session_stop(&self, session_id: &str) -> Result<()> {
        let info = self
            .sessions
            .write()
            .await
            .remove(session_id)
            .ok_or_else(|| SessionError::SessionNotFound(session_id.to_string()))?;

        self.docker.remove(&info.container_id).await?;
        Ok(())
    }

    /// List all active sessions.
    pub async fn session_list(&self) -> Vec<SessionInfo> {
        self.sessions.read().await.values().cloned().collect()
    }

    /// Remove old boxed-analysis images, keeping only the current hash.
    pub async fn prune_images(&self) -> Result<Vec<String>> {
        Ok(self.docker.prune_images().await?)
    }

    /// Return the default image name (hash-tagged).
    pub fn default_image() -> String {
        docker::default_image()
    }
}
