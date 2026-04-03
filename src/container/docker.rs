use bollard::container::{
    Config, CreateContainerOptions, RemoveContainerOptions, StartContainerOptions,
};
use bollard::exec::{CreateExecOptions, StartExecResults};
use bollard::models::HostConfig;
use bollard::Docker;
use std::path::Path;

/// Errors from low-level Docker operations.
#[derive(Debug, thiserror::Error)]
pub enum DockerError {
    #[error("failed to connect to Docker daemon: {0}")]
    Connect(bollard::errors::Error),

    #[error("failed to run docker build: {0}")]
    BuildExec(std::io::Error),

    #[error("docker build failed:\n{0}")]
    BuildFailed(String),

    #[error("failed to ensure image: {0}")]
    BuildIo(std::io::Error),

    #[error("failed to create container: {0}")]
    ContainerCreate(bollard::errors::Error),

    #[error("failed to start container: {0}")]
    ContainerStart(bollard::errors::Error),

    #[error("failed to remove container: {0}")]
    ContainerRemove(bollard::errors::Error),

    #[error("failed to create exec: {0}")]
    ExecCreate(bollard::errors::Error),

    #[error("failed to start exec: {0}")]
    ExecStart(bollard::errors::Error),

    #[error("failed to inspect exec: {0}")]
    ExecInspect(bollard::errors::Error),

    #[error("exec output stream error: {0}")]
    ExecStream(bollard::errors::Error),

    #[error("failed to list images: {0}")]
    ImageList(bollard::errors::Error),

    #[error("project root path is not valid UTF-8: {0}")]
    InvalidPath(std::path::PathBuf),
}

pub type Result<T> = std::result::Result<T, DockerError>;

const DOCKERFILE: &str = include_str!("../../Dockerfile");
const DOCKERFILE_HASH: &str = env!("DOCKERFILE_HASH");

/// Image name prefix for pruning old images.
pub const IMAGE_PREFIX: &str = "boxed-analysis:";

/// Default image name with hash-based tag.
pub fn default_image() -> String {
    format!("{IMAGE_PREFIX}{DOCKERFILE_HASH}")
}

/// Low-level Docker API wrapper.
pub struct DockerClient {
    client: Docker,
}

/// Result of a command execution inside a container.
pub struct ExecOutput {
    pub stdout: String,
    pub stderr: String,
    pub exit_code: i64,
}

impl DockerClient {
    pub fn new() -> Result<Self> {
        let client = Docker::connect_with_local_defaults().map_err(DockerError::Connect)?;
        Ok(Self { client })
    }

    /// Check if a Docker image exists locally.
    async fn image_exists(&self, image: &str) -> bool {
        self.client.inspect_image(image).await.is_ok()
    }

    /// Ensure the image exists, building it from the embedded Dockerfile if needed.
    pub async fn ensure_image(&self, image: &str) -> Result<()> {
        if self.image_exists(image).await {
            return Ok(());
        }

        tracing::info!(image, "image not found locally, building...");

        let build_dir = std::env::temp_dir().join("boxed-analysis-build");
        tokio::fs::create_dir_all(&build_dir)
            .await
            .map_err(DockerError::BuildIo)?;
        tokio::fs::write(build_dir.join("Dockerfile"), DOCKERFILE)
            .await
            .map_err(DockerError::BuildIo)?;

        let output = tokio::process::Command::new("docker")
            .args(["build", "-t", image, "."])
            .current_dir(&build_dir)
            .output()
            .await
            .map_err(DockerError::BuildExec)?;

        let _ = tokio::fs::remove_dir_all(&build_dir).await;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(DockerError::BuildFailed(stderr.into_owned()));
        }

        tracing::info!(image, "image built successfully");
        Ok(())
    }

    /// Spawn a new container with the project root mounted read-only.
    pub async fn spawn(
        &self,
        container_name: &str,
        image: &str,
        project_root: &Path,
    ) -> Result<String> {
        let root_str = project_root
            .to_str()
            .ok_or_else(|| DockerError::InvalidPath(project_root.to_path_buf()))?;

        let host_config = HostConfig {
            binds: Some(vec![format!("{root_str}:/workspace:ro")]),
            network_mode: Some("none".to_string()),
            memory: Some(1_073_741_824),    // 1GB
            nano_cpus: Some(2_000_000_000), // 2 CPUs
            pids_limit: Some(100),
            // NOTE: rootfs is writable to allow tree-sitter grammar cache (dlopen).
            // Host FS protection is guaranteed by bind mount :ro.
            tmpfs: Some(
                [("/tmp".to_string(), "rw,exec,size=256m".to_string())]
                    .into_iter()
                    .collect(),
            ),
            security_opt: Some(vec!["no-new-privileges".to_string()]),
            ..Default::default()
        };

        let config = Config {
            image: Some(image.to_string()),
            cmd: Some(vec!["sleep".to_string(), "infinity".to_string()]),
            working_dir: Some("/workspace".to_string()),
            host_config: Some(host_config),
            ..Default::default()
        };

        let options = CreateContainerOptions {
            name: container_name,
            ..Default::default()
        };

        let response = self
            .client
            .create_container(Some(options), config)
            .await
            .map_err(DockerError::ContainerCreate)?;

        self.client
            .start_container(&response.id, None::<StartContainerOptions<String>>)
            .await
            .map_err(DockerError::ContainerStart)?;

        Ok(response.id)
    }

    /// Execute a command inside a running container.
    pub async fn exec(
        &self,
        container_id: &str,
        command: &str,
        working_dir: Option<&str>,
    ) -> Result<ExecOutput> {
        let exec_config = CreateExecOptions {
            cmd: Some(vec!["sh", "-c", command]),
            attach_stdout: Some(true),
            attach_stderr: Some(true),
            working_dir: working_dir.or(Some("/workspace")),
            ..Default::default()
        };

        let exec_instance = self
            .client
            .create_exec(container_id, exec_config)
            .await
            .map_err(DockerError::ExecCreate)?;

        let start_result = self
            .client
            .start_exec(&exec_instance.id, None)
            .await
            .map_err(DockerError::ExecStart)?;

        let mut stdout = String::new();
        let mut stderr = String::new();

        match start_result {
            StartExecResults::Attached { mut output, .. } => {
                use bollard::container::LogOutput;
                use futures_util::StreamExt as _;

                while let Some(msg) = output.next().await {
                    match msg.map_err(DockerError::ExecStream)? {
                        LogOutput::StdOut { message } => {
                            stdout.push_str(&String::from_utf8_lossy(&message));
                        }
                        LogOutput::StdErr { message } => {
                            stderr.push_str(&String::from_utf8_lossy(&message));
                        }
                        _ => {}
                    }
                }
            }
            StartExecResults::Detached => {}
        }

        let inspect = self
            .client
            .inspect_exec(&exec_instance.id)
            .await
            .map_err(DockerError::ExecInspect)?;

        let exit_code = inspect.exit_code.unwrap_or(-1);

        Ok(ExecOutput {
            stdout,
            stderr,
            exit_code,
        })
    }

    /// Remove old boxed-analysis images, keeping only the current hash.
    pub async fn prune_images(&self) -> Result<Vec<String>> {
        use bollard::image::{ListImagesOptions, RemoveImageOptions};
        use std::collections::HashMap;

        let filters: HashMap<String, Vec<String>> =
            [("reference".to_string(), vec![format!("{IMAGE_PREFIX}*")])]
                .into_iter()
                .collect();

        let images = self
            .client
            .list_images(Some(ListImagesOptions {
                filters,
                ..Default::default()
            }))
            .await
            .map_err(DockerError::ImageList)?;

        let current = default_image();
        let mut removed = Vec::new();

        for image in images {
            for tag in &image.repo_tags {
                if tag.starts_with(IMAGE_PREFIX) && *tag != current {
                    let options = RemoveImageOptions {
                        force: false,
                        noprune: false,
                    };
                    match self.client.remove_image(tag, Some(options), None).await {
                        Ok(_) => {
                            tracing::info!(tag, "removed old image");
                            removed.push(tag.clone());
                        }
                        Err(e) => {
                            tracing::warn!(tag, error = %e, "failed to remove old image");
                        }
                    }
                }
            }
        }

        Ok(removed)
    }

    /// Remove a container forcefully.
    pub async fn remove(&self, container_id: &str) -> Result<()> {
        let options = RemoveContainerOptions {
            force: true,
            ..Default::default()
        };

        self.client
            .remove_container(container_id, Some(options))
            .await
            .map_err(DockerError::ContainerRemove)?;

        Ok(())
    }
}
