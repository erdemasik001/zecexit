//! Local, non-custodial HTTP service and debugging CLI over `zecexit-core`.
//!
//! Without a subcommand it serves HTTP on 127.0.0.1. See `docs/WALLET.md`.

mod cli;
mod http;
mod token;

use std::{future::Future, net::Ipv4Addr, process::ExitCode};

use clap::Parser;
use zecexit_core::Config;

pub(crate) const DEFAULT_PORT: u16 = 7391;

#[derive(Parser)]
#[command(about = "Local Exit Account wallet service", version)]
struct Args {
    /// Port to listen on. The service always binds to 127.0.0.1.
    #[arg(long, default_value_t = DEFAULT_PORT)]
    port: u16,
    #[command(subcommand)]
    command: Option<cli::Command>,
}

#[tokio::main]
async fn main() -> ExitCode {
    let args = Args::parse();
    let result = match args.command {
        Some(command) => cli::run(command).await,
        None => serve(args.port).await,
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

async fn serve(port: u16) -> Result<(), Box<dyn std::error::Error>> {
    let config = Config::from_env()?;
    let token = token::load_or_create(&config.data_dir)?;
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await?;
    println!(
        "exit-service on http://{} ({} network, {}); bearer token in {}",
        listener.local_addr()?,
        config.network,
        config.lightwalletd_url,
        token::path(&config.data_dir).display(),
    );
    axum::serve(listener, http::router(config, token)).await?;
    Ok(())
}

/// Runs a wallet operation on a blocking thread: it holds a database connection and proves
/// transactions. The operation finishes even if the caller stops waiting, which matters for a
/// transaction that is being broadcast.
pub(crate) async fn run_blocking<T, F>(operation: impl FnOnce() -> F + Send + 'static) -> T
where
    T: Send + 'static,
    F: Future<Output = T>,
{
    let runtime = tokio::runtime::Handle::current();
    match tokio::task::spawn_blocking(move || runtime.block_on(operation())).await {
        Ok(result) => result,
        Err(e) => std::panic::resume_unwind(e.into_panic()),
    }
}
