use clap::{Parser, Subcommand};
use tracing_subscriber::EnvFilter;

#[derive(Parser)]
#[command(
    name = "boxed-analysis",
    about = "Container-sandboxed code analysis MCP server"
)]
struct Cli {
    /// Log level filter (e.g. "info", "debug", "boxed_analysis=trace")
    #[arg(long, env = "RUST_LOG", default_value = "warn")]
    log_level: String,

    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// Remove old boxed-analysis Docker images, keeping only the current version
    Prune,
    /// Print the current Docker image name (hash-tagged)
    ImageInfo,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();

    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::new(&cli.log_level))
        .with_writer(std::io::stderr)
        .init();

    match cli.command {
        None => {
            tracing::info!("boxed-analysis starting");
            boxed_analysis::interface::mcp::run()
                .await
                .map_err(|e| anyhow::anyhow!(e))
        }
        Some(Commands::ImageInfo) => {
            let image = boxed_analysis::container::ContainerManager::default_image();
            println!("{image}");
            Ok(())
        }
        Some(Commands::Prune) => {
            let manager = boxed_analysis::container::ContainerManager::new()?;
            let removed = manager.prune_images().await?;
            if removed.is_empty() {
                println!("No old images to remove.");
            } else {
                for tag in &removed {
                    println!("Removed: {tag}");
                }
                println!("{} image(s) removed.", removed.len());
            }
            Ok(())
        }
    }
}
