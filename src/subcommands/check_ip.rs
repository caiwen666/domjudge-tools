use std::{net::IpAddr, str::FromStr};

use clap::Args;
use ipnetwork::IpNetwork;
use regex::Regex;
use rootcause::{Report, bail, prelude::ResultExt, report};
use scraper::Selector;

use crate::utils::{config::CFG, request::CLIENT};

#[derive(Args)]
pub struct CheckIpArgs {
    #[arg(short, long)]
    /// Allowed IP segments in CIDR format, separated by commas.
    allow_ip: String,
}

pub async fn run(args: &CheckIpArgs) -> Result<(), Report> {
    let allow_ip = args
        .allow_ip
        .split(',')
        .map(IpNetwork::from_str)
        .collect::<Result<Vec<IpNetwork>, _>>()
        .context("")
        .context("Failed to parse allowed IP segments from command line arguments.")?;
    if allow_ip.is_empty() {
        bail!("No allowed IP segments provided.");
    }
    println!("Fetching audit log...");
    let html = CLIENT
        .get(format!("{}/jury/auditlog?showAll=1", CFG.url))
        .send()
        .await
        .and_then(|resp| resp.error_for_status())
        .context("Failed to get /jury/auditlog")?
        .text()
        .await
        .context("Failed to read /jury/auditlog response body.")?;
    println!("Fetched /jury/auditlog page successfully.");
    let select_tr = Selector::parse("tr").unwrap();
    let logs = scraper::Html::parse_document(&html);
    let logs = logs
        .select(&Selector::parse("tbody").unwrap())
        .next()
        .ok_or(report!("Unable to find tbody in the auditlog page."))
        .attach(html)?
        .select(&select_tr);
    let pattern = r"user\s+(\d+)\s+logged\s+on\s+on\s+((?:(?:25[0-5]|2[0-4][0-9]|[01]?[0-9][0-9]?)\.){3}(?:25[0-5]|2[0-4][0-9]|[01]?[0-9][0-9]?))";
    let re = Regex::new(pattern)?;
    println!("Checking login IP addresses...");
    for log in logs {
        let cols: Vec<_> = log.select(&Selector::parse("td").unwrap()).collect();
        let content = cols
            .get(4)
            .ok_or(report!("Unable to find content column in auditlog table."))?
            .inner_html();
        let content = content.trim();
        let Some(captures) = re.captures(content) else {
            continue;
        };
        let Some(ip_str) = captures.get(2) else {
            continue;
        };
        let ip: IpAddr = ip_str
            .as_str()
            .parse()
            .context("Failed to parse IP address from audit log content.")
            .attach(format!("ip: {}", ip_str.as_str()))?;
        let log_id = cols.first()
            .ok_or(report!("Unable to find log ID column in auditlog table."))?
            .inner_html();
        let log_id = log_id.trim();
        let time = cols
            .get(1)
            .ok_or(report!("Unable to find time column in auditlog table."))?
            .inner_html();
        let time = time.trim();
        let user = cols
            .get(2)
            .ok_or(report!("Unable to find user column in auditlog table."))?
            .inner_html();
        let user = user.trim();
        if allow_ip.iter().all(|net| !net.contains(ip)) {
            println!(
                "Log ID {}: User {} logged in at {} from IP {} which is outside the allowed IP segments.",
                log_id, user, time, ip
            );
        }
    }
    Ok(())
}
