use std::fs;
use std::path::PathBuf;

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::activity;

/// Cookie robot: apply one jar to many profiles (GoLogin "cookies auto-import").
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Job {
    pub source: String,
    pub targets: Vec<String>,
}

fn file() -> PathBuf {
    crate::profile::root().join("robot.json")
}

pub fn save(job: &Job) -> Result<()> {
    fs::write(file(), serde_json::to_vec_pretty(job)?)?;
    Ok(())
}

pub fn load() -> Option<Job> {
    fs::read_to_string(file()).ok().and_then(|t| serde_json::from_str(&t).ok())
}

/// Push the jar from `source` into every target profile that is currently running.
pub async fn run(job: &Job) -> Result<Vec<(String, usize, String)>> {
    let jar: serde_json::Value = serde_json::from_str(&fs::read_to_string(&job.source)?)?;
    let mut out = Vec::new();
    for id in &job.targets {
        let port = fs::read_to_string(crate::profile::dir_for(id).join("port"))
            .ok()
            .and_then(|p| p.trim().parse::<u16>().ok());
        match port {
            Some(port) => match crate::session::cookies_import(port, &jar).await {
                Ok(n) => {
                    activity::log("robot", id, &format!("imported {n} cookies"));
                    out.push((id.clone(), n, String::new()));
                }
                Err(e) => out.push((id.clone(), 0, e.to_string())),
            },
            None => out.push((id.clone(), 0, "not running".into())),
        }
    }
    Ok(out)
}
