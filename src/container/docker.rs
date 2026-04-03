use anyhow::{bail, Context, Result};
use bollard::container::{
    Config, CreateContainerOptions, RemoveContainerOptions, StartContainerOptions,
};
use bollard::exec::{CreateExecOptions, StartExecResults};
use bollard::models::HostConfig;
use bollard::Docker;
use std::path::Path;

const DOCKERFILE: &str = include_str!("../../Dockerfile");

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
        let client =
            Docker::connect_with_local_defaults().context("failed to connect to Docker daemon")?;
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
        tokio::fs::create_dir_all(&build_dir).await?;
        tokio::fs::write(build_dir.join("Dockerfile"), DOCKERFILE).await?;

        let output = tokio::process::Command::new("docker")
            .args(["build", "-t", image, "."])
            .current_dir(&build_dir)
            .output()
            .await
            .context("failed to run docker build")?;

        let _ = tokio::fs::remove_dir_all(&build_dir).await;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            bail!("docker build failed:\n{stderr}");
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
            .context("project root path is not valid UTF-8")?;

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
            .context("failed to create container")?;

        self.client
            .start_container(&response.id, None::<StartContainerOptions<String>>)
            .await
            .context("failed to start container")?;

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
            .context("failed to create exec")?;

        let start_result = self
            .client
            .start_exec(&exec_instance.id, None)
            .await
            .context("failed to start exec")?;

        let mut stdout = String::new();
        let mut stderr = String::new();

        match start_result {
            StartExecResults::Attached { mut output, .. } => {
                use bollard::container::LogOutput;
                use futures_util::StreamExt as _;

                while let Some(msg) = output.next().await {
                    match msg? {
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
            .context("failed to inspect exec")?;

        let exit_code = inspect.exit_code.unwrap_or(-1);

        Ok(ExecOutput {
            stdout,
            stderr,
            exit_code,
        })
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
            .context("failed to remove container")?;

        Ok(())
    }
}
