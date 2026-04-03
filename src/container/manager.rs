use anyhow::{bail, Context, Result};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::RwLock;

use super::docker::{DockerClient, ExecOutput};

const DEFAULT_ENGINE: &str = "boxed-analysis:default";
const MAX_SESSIONS: usize = 5;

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
            bail!("max sessions ({MAX_SESSIONS}) reached. Stop an existing session first.");
        }
        drop(sessions);

        let canonical_root = tokio::fs::canonicalize(root)
            .await
            .with_context(|| format!("root path does not exist: {}", root.display()))?;

        if !canonical_root.is_dir() {
            bail!("root path is not a directory: {}", canonical_root.display());
        }

        let session_id = uuid::Uuid::new_v4().to_string();
        let engine = engine.unwrap_or(DEFAULT_ENGINE);
        let container_name = format!("boxed-{}", &session_id[..8]);

        self.docker
            .ensure_image(engine)
            .await
            .context("failed to ensure image")?;

        let container_id = self
            .docker
            .spawn(&container_name, engine, &canonical_root)
            .await
            .context("failed to spawn container")?;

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
            .with_context(|| format!("session not found: {session_id}"))?;
        let container_id = info.container_id.clone();
        drop(sessions);

        self.docker.exec(&container_id, command, working_dir).await
    }

    /// Stop a session and remove its container.
    pub async fn session_stop(&self, session_id: &str) -> Result<()> {
        let info = self
            .sessions
            .write()
            .await
            .remove(session_id)
            .with_context(|| format!("session not found: {session_id}"))?;

        self.docker.remove(&info.container_id).await?;
        Ok(())
    }

    /// List all active sessions.
    pub async fn session_list(&self) -> Vec<SessionInfo> {
        self.sessions.read().await.values().cloned().collect()
    }
}
