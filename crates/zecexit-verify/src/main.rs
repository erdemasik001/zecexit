//! Exit Dossier verifier: re-derives the path of the funds from a dossier alone.
//! See `docs/VERIFIER.md`.

mod canonical;
mod checks;
mod dossier;
mod evidence;
mod report;
mod serve;
#[cfg(test)]
mod tamper;
#[cfg(test)]
mod testing;

use std::{io::Read, path::PathBuf, process::ExitCode};

use clap::{Parser, Subcommand};
use tempfile::TempDir;

use evidence::{Endpoints, Unavailable};
use report::Report;

/// No verdict: wrong usage, or a server that could not be asked. The verdicts use 0, 1 and 2.
const EXIT_NO_VERDICT: u8 = 3;

#[derive(Parser)]
#[command(
    about = "Independent verifier for ZecExit Exit Dossiers",
    version,
    after_help = "Exit codes: 0 PASS, 1 FAIL, 2 SIMULATED, 3 no verdict"
)]
struct Args {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Verify one dossier.
    Verify {
        /// Path of the dossier, or "-" for standard input.
        dossier: PathBuf,
        #[command(flatten)]
        endpoints: Endpoints,
        /// Print the report as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Serve POST /verify on 127.0.0.1.
    Serve {
        #[arg(long, default_value_t = 7392)]
        port: u16,
        #[command(flatten)]
        endpoints: Endpoints,
    },
}

#[tokio::main]
async fn main() -> ExitCode {
    let args = match Args::try_parse() {
        Ok(args) => args,
        Err(e) => {
            let _ = e.print();
            // clap's own code for wrong usage is 2, which means SIMULATED here.
            return ExitCode::from(if e.use_stderr() { EXIT_NO_VERDICT } else { 0 });
        }
    };
    // Holds the wallet databases of all runs, and with them the viewing keys. Dropping it at the
    // end or on a signal removes it.
    let work_dir = match TempDir::with_prefix("zecexit-verify-") {
        Ok(dir) => dir,
        Err(e) => return ExitCode::from(no_verdict(&e)),
    };
    let code = tokio::select! {
        code = run(args.command, work_dir.path().into()) => code,
        () = stop_signal() => no_verdict(&"interrupted"),
    };
    if let Err(e) = work_dir.close() {
        eprintln!("warning: could not remove the temporary wallet database: {e}");
    }
    // Returning would wait for a scan that is still running.
    std::process::exit(code.into())
}

async fn run(command: Command, work_dir: PathBuf) -> u8 {
    match command {
        Command::Verify {
            dossier,
            endpoints,
            json,
        } => {
            let text = match read(&dossier) {
                Ok(text) => text,
                Err(e) => return no_verdict(&format!("{}: {e}", dossier.display())),
            };
            match verify(text, endpoints, work_dir).await {
                Ok(report) => {
                    match serde_json::to_string_pretty(&report) {
                        Ok(report) if json => println!("{report}"),
                        _ => println!("{report}"),
                    }
                    report.verdict.exit_code()
                }
                Err(e) => no_verdict(&e),
            }
        }
        Command::Serve { port, endpoints } => match serve::serve(port, endpoints, work_dir).await {
            Ok(()) => 0,
            Err(e) => no_verdict(&e),
        },
    }
}

fn no_verdict(error: &dyn std::fmt::Display) -> u8 {
    eprintln!("error: {error}");
    EXIT_NO_VERDICT
}

fn read(path: &std::path::Path) -> std::io::Result<String> {
    if path.as_os_str() == "-" {
        let mut text = String::new();
        std::io::stdin().read_to_string(&mut text)?;
        Ok(text)
    } else {
        std::fs::read_to_string(path)
    }
}

async fn stop_signal() {
    use tokio::signal::unix::{SignalKind, signal};
    match signal(SignalKind::terminate()) {
        Ok(mut terminate) => tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = terminate.recv() => {}
        },
        Err(_) => {
            let _ = tokio::signal::ctrl_c().await;
        }
    }
}

/// Verifies a dossier given as text. The run uses its own directory in `work_dir`, which is
/// removed before this returns.
async fn verify(
    text: String,
    endpoints: Endpoints,
    work_dir: PathBuf,
) -> Result<Report, Unavailable> {
    let value = match serde_json::from_str(&text) {
        Ok(value) => value,
        Err(e) => return Ok(checks::not_json(&e.to_string())),
    };
    let dossier = match dossier::parse(&value) {
        Ok(dossier) => dossier,
        Err(issues) => return Ok(checks::invalid(&value, &issues)),
    };
    // The scan holds a database connection and blocks, so it gets its own thread.
    let runtime = tokio::runtime::Handle::current();
    let run = tokio::task::spawn_blocking(move || {
        let dir = TempDir::new_in(work_dir).map_err(|e| Unavailable(e.to_string()))?;
        let evidence = runtime.block_on(evidence::collect(&dossier, &endpoints, dir.path()))?;
        Ok(checks::run(&value, &dossier, &evidence))
    });
    run.await
        // The panic message is not passed on: it could quote the dossier.
        .unwrap_or_else(|_| Err(Unavailable("the run crashed".into())))
}
