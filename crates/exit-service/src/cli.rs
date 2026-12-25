//! Debugging commands. They call the same core functions as the HTTP API and print JSON.

use std::{io, str::FromStr};

use clap::Subcommand;
use serde::Serialize;
use serde_json::json;
use uuid::Uuid;
use zecexit_core::{Amount, Config, ExitAccount, ViewOnlyAccount};

use crate::run_blocking;

#[derive(Subcommand)]
pub(crate) enum Command {
    /// Exit Accounts
    #[command(subcommand)]
    Account(AccountCommand),
    /// View-only imports
    #[command(subcommand)]
    Viewonly(ViewOnlyCommand),
}

#[derive(Subcommand)]
pub(crate) enum AccountCommand {
    /// Create an account with a new seed
    Create,
    /// Scan to the chain tip
    Sync { id: Uuid },
    /// Print the balance as of the last sync, in zatoshis
    Balance { id: Uuid },
    /// Print what `send --amount max` would deliver, or null if it is not possible yet
    MaxSendable { id: Uuid },
    /// Print the transactions as of the last sync
    History { id: Uuid },
    /// Print the full viewing key, which reveals all activity of the account
    Ufvk { id: Uuid },
    /// Move the transparent balance into the Ironwood pool
    Shield { id: Uuid },
    /// Pay a transparent address from the shielded balance
    Send {
        id: Uuid,
        #[arg(long)]
        to: String,
        /// Zatoshis, or "max"
        #[arg(long, value_parser = parse_amount)]
        amount: Amount,
    },
}

#[derive(Subcommand)]
pub(crate) enum ViewOnlyCommand {
    /// Import a unified full viewing key, read from standard input
    Import {
        #[arg(long)]
        birthday: u32,
    },
    /// Scan to the chain tip
    Sync { id: Uuid },
    /// Print the received notes and where each was spent
    Notes { id: Uuid },
}

fn parse_amount(s: &str) -> Result<Amount, String> {
    if s == "max" {
        return Ok(Amount::Max);
    }
    u64::from_str(s)
        .map(Amount::Zatoshis)
        .map_err(|e| e.to_string())
}

type CliResult = Result<(), Box<dyn std::error::Error>>;

pub(crate) async fn run(command: Command) -> CliResult {
    let config = Config::from_env()?;
    match command {
        Command::Account(command) => account(config, command).await,
        Command::Viewonly(command) => view_only(config, command).await,
    }
}

async fn account(config: Config, command: AccountCommand) -> CliResult {
    let open = |id| ExitAccount::open(&config, id);
    match command {
        AccountCommand::Create => {
            let account =
                run_blocking(move || async move { ExitAccount::create(&config).await }).await?;
            print(account.meta())
        }
        AccountCommand::Sync { id } => {
            let account = open(id)?;
            print(&run_blocking(move || async move { account.sync().await }).await?)
        }
        AccountCommand::Balance { id } => print(&open(id)?.balance()?),
        AccountCommand::MaxSendable { id } => print(&open(id)?.max_sendable()?),
        AccountCommand::History { id } => print(&open(id)?.history()?),
        AccountCommand::Ufvk { id } => {
            println!("{}", open(id)?.ufvk()?);
            Ok(())
        }
        AccountCommand::Shield { id } => {
            let account = open(id)?;
            let txid = run_blocking(move || async move { account.shield().await }).await?;
            print(&json!({ "txid": txid }))
        }
        AccountCommand::Send { id, to, amount } => {
            let account = open(id)?;
            let txid =
                run_blocking(move || async move { account.send_transparent(&to, amount).await })
                    .await?;
            print(&json!({ "txid": txid }))
        }
    }
}

async fn view_only(config: Config, command: ViewOnlyCommand) -> CliResult {
    let open = |id| ViewOnlyAccount::open(&config, id);
    match command {
        ViewOnlyCommand::Import { birthday } => {
            // Not an argument, so that the key stays out of the shell history.
            let ufvk = io::read_to_string(io::stdin())?;
            let account = run_blocking(move || async move {
                ViewOnlyAccount::import(&config, &ufvk, birthday).await
            })
            .await?;
            print(account.meta())
        }
        ViewOnlyCommand::Sync { id } => {
            let account = open(id)?;
            print(&run_blocking(move || async move { account.sync().await }).await?)
        }
        ViewOnlyCommand::Notes { id } => print(&open(id)?.notes()?),
    }
}

fn print(value: &impl Serialize) -> CliResult {
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}
