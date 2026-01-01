use std::{collections::HashMap, sync::Arc};

use clap::Args;
use futures::StreamExt;
use indicatif::{MultiProgress, ProgressBar, ProgressStyle};
use rootcause::{Report, prelude::ResultExt, report};
use serde::{Deserialize, Serialize};
use tokio::io::AsyncWriteExt;

use crate::utils::{config::CFG, request::CLIENT};

#[derive(Args)]
pub struct ExportArgs {
    /// Output file path
    #[arg(short, long, default_value = "exported")]
    pub output: String,
}

#[derive(Deserialize, Debug, Serialize)]
struct Team {
    pub name: String,
    pub display_name: Option<String>,
    pub id: String,
    pub hidden: bool,
}

#[derive(Deserialize, Debug)]
struct SubmissionFile {
    pub href: String,
}

#[derive(Deserialize, Debug)]
struct Submission {
    pub contest_time: String,
    pub id: String,
    pub files: Vec<SubmissionFile>,
    pub team_id: String,
}

#[derive(Debug, Serialize, Clone)]
struct ExportSubmission {
    pub contest_time: String,
    pub problem: String,
    pub result: String,
    pub id: String,
}

pub async fn run(args: &ExportArgs) -> Result<(), Report> {
    let target = std::env::current_dir()?.join(args.output.clone());
    println!("Fetching teams and submissions...");
    let teams = CLIENT
        .get(format!(
            "{}/api/v4/contests/{}/teams",
            CFG.url, CFG.contest_id
        ))
        .send()
        .await
        .and_then(|resp| resp.error_for_status())
        .context("Failed to fetch accounts from DOMjudge API.")?
        .json::<Vec<Team>>()
        .await
        .context("Failed to parse accounts from DOMjudge API response.")?;
    let teams = Arc::new(
        teams
            .iter()
            .filter(|team| !team.hidden)
            .map(|v| (v.id.clone(), v))
            .collect::<HashMap<_, _>>(),
    );
    let total_submissions = Arc::new(tokio::sync::Mutex::new(HashMap::<
        String,
        Vec<ExportSubmission>,
    >::new()));
    let submissions = CLIENT
        .get(format!(
            "{}/api/v4/contests/{}/submissions",
            CFG.url, CFG.contest_id
        ))
        .send()
        .await
        .and_then(|resp| resp.error_for_status())
        .context("Failed to fetch submissions from DOMjudge API.")?
        .json::<Vec<Submission>>()
        .await
        .context("Failed to parse submissions from DOMjudge API response.")?;

    let multi_progress = MultiProgress::new();
    let progress_bar = multi_progress.add(ProgressBar::new(submissions.len() as u64));
    progress_bar.set_style(
        ProgressStyle::with_template("[{elapsed_precise}] {bar:40.cyan/blue} {pos:>7}/{len:7}")
            .unwrap()
            .progress_chars("##-"),
    );
    let progress_bar_arc = Arc::new(progress_bar);
    futures::stream::iter(submissions)
        .for_each_concurrent(10, |submission| async {
            let teams = Arc::clone(&teams);
            let target = target.clone();
            let total_submissions = Arc::clone(&total_submissions);
            let submission_id = submission.id.clone();
            let progress_bar = Arc::clone(&progress_bar_arc);
            let res: Result<(), Report> = async move {
                let html = CLIENT
                    .get(format!("{}/jury/submissions/{}", CFG.url, submission.id))
                    .send()
                    .await
                    .and_then(|resp| resp.error_for_status())
                    .context("Failed to get submission page.")?
                    .text()
                    .await
                    .context("Failed to read submission page body.")?;
                let doc = scraper::Html::parse_document(&html);
                let select_sol = scraper::Selector::parse(".sol").unwrap();
                let select_problem = scraper::Selector::parse(".problem-badge").unwrap();
                let result = doc
                    .select(&select_sol)
                    .next()
                    .ok_or(report!("Unable to get submission result."))
                    .attach(html.clone())?;
                let result = result.inner_html().trim().to_string();
                let problem = doc
                    .select(&select_problem)
                    .next()
                    .ok_or(report!("Unable to get submission problem."))
                    .attach(html.clone())?;
                let problem = problem.text().collect::<String>().trim().to_string();
                let team = teams
                    .get(&submission.team_id)
                    .ok_or(report!("Unable to find team info for submission."))
                    .attach(format!("Team id: {}", submission.team_id))?;
                // Only download the first file
                let submission_file_url = submission
                    .files.first()
                    .ok_or(report!("Submission has no files."))?
                    .href
                    .clone();
                let submission_file_data = CLIENT
                    .get(format!("{}/api/v4/{}", CFG.url, submission_file_url))
                    .send()
                    .await
                    .and_then(|resp| resp.error_for_status())
                    .context("Failed to download submission file.")
                    .attach(format!("Submission file url: {}", submission_file_url))?
                    .bytes()
                    .await
                    .context("Failed to get submission file bytes.")
                    .attach(format!("Submission file url: {}", submission_file_url))?;
                let path = target.join(team.name.replace("/", "_"));
                if !path.exists() {
                    tokio::fs::create_dir_all(&path)
                        .await
                        .context("Failed to create team output directory.")?;
                }
                let path = path.join(format!("{}.zip", submission.id));
                let mut submission_file = tokio::fs::File::create(path)
                    .await
                    .context("Failed to create submission output file.")?;
                submission_file
                    .write_all(&submission_file_data)
                    .await
                    .context("Failed to write submission file data to output file.")?;
                total_submissions
                    .lock()
                    .await
                    .entry(team.name.clone())
                    .or_default()
                    .push(ExportSubmission {
                        contest_time: submission.contest_time.clone(),
                        problem,
                        result,
                        id: submission.id.clone(),
                    });
                progress_bar.inc(1);
                Ok::<(), Report>(())
            }
            .await
            .attach(format!("Submission id: {}", submission_id));
            if let Err(report) = res {
                eprintln!("{}", report);
            }
        })
        .await;
    multi_progress.clear().unwrap();

    println!("Writing summary file...");
    tokio::fs::File::create(target.join("index.json"))
        .await
        .context("Failed to create summary output file.")?
        .write_all(
            serde_json::to_string_pretty(&teams.values().collect::<Vec<_>>())
                .context("Failed to serialize summary data to JSON.")?
                .as_bytes(),
        )
        .await
        .context("Failed to write summary data to output file.")?;
    let total_submissions = total_submissions.lock().await;
    for team in teams.values() {
        let path = target.join(team.name.replace("/", "_"));
        if !path.exists() {
            tokio::fs::create_dir_all(&path)
                .await
                .context("Failed to create team output directory.")?;
        }
        let mut submissions = total_submissions
            .get(&team.name)
            .map(|v| (*v).clone())
            .unwrap_or_default();
        submissions.sort_by(|sa, sb| sa.contest_time.cmp(&sb.contest_time));
        let path = path.join("index.json");
        let mut file = tokio::fs::File::create(&path)
            .await
            .context("Failed to create summary output file.")
            .attach(format!("Path: {}", path.display()))
            .attach(format!("Team: {:?}", team))?;
        file.write_all(
            serde_json::to_string_pretty(&submissions)
                .context("Failed to serialize summary data to JSON.")
                .attach(format!("Team: {:?}", team))?
                .as_bytes(),
        )
        .await
        .context("Failed to write summary data to output file.")
        .attach(format!("Path: {}", path.display()))
        .attach(format!("Team: {:?}", team))?;
    }

    println!("Exported all submissions successfully");
    Ok(())
}
