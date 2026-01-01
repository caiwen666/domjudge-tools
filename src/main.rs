mod subcommands;
mod utils;

use clap::{Parser, Subcommand};
use rootcause::prelude::*;

#[derive(Parser)]
#[command(version, about, long_about = None)]
#[command(propagate_version = true)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Check whether the IP addresses used during login for all accounts meet the requirements.
    CheckIp(subcommands::check_ip::CheckIpArgs),
    /// Export all submission results and codes to local.
    Export(subcommands::export::ExportArgs),
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();

    let res = match &cli.command {
        Commands::CheckIp(args) => subcommands::check_ip::run(args).await,
        Commands::Export(args) => subcommands::export::run(args).await,
    };

    if let Err(report) = res.context("An error occurred during execution") {
        eprintln!("{}", report);
        std::process::exit(1);
    }
}
