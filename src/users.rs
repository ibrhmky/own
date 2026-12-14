use std::fs;

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::profile::{now, root};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct User {
    pub name: String,
    /// owner | admin | user
    pub role: String,
    pub token: String,
    /// Plan name; empty = default limits.
    #[serde(default)]
    pub plan: String,
    #[serde(default)]
    pub created: String,
}

fn file() -> std::path::PathBuf {
    root().join("users.json")
}

pub fn load() -> Vec<User> {
    let mut list: Vec<User> = fs::read_to_string(file())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    // always keep at least one owner
    if list.is_empty() {
        list.push(User {
            name: "owner".into(),
            role: "owner".into(),
            token: crate::settings::random_token(),
            plan: String::new(),
            created: now(),
        });
        let _ = save(&list);
    }
    list
}

pub fn save(list: &[User]) -> Result<()> {
    fs::create_dir_all(root())?;
    fs::write(file(), serde_json::to_vec_pretty(list)?)?;
    Ok(())
}

pub fn add(name: &str, role: &str) -> Result<User> {
    let mut list = load();
    let user = User {
        name: name.to_string(),
        role: if role.is_empty() { "user".into() } else { role.to_string() },
        token: crate::settings::random_token(),
        plan: String::new(),
        created: now(),
    };
    list.retain(|u| u.name != name);
    list.push(user.clone());
    save(&list)?;
    Ok(user)
}

pub fn remove(name: &str) -> Result<()> {
    let mut list = load();
    if list.iter().any(|u| u.name == name && u.role == "owner") && list.iter().filter(|u| u.role == "owner").count() == 1 {
        anyhow::bail!("cannot remove the last owner");
    }
    list.retain(|u| u.name != name);
    save(&list)
}

pub fn set_role(name: &str, role: &str) -> Result<()> {
    let mut list = load();
    if let Some(u) = list.iter_mut().find(|u| u.name == name) {
        u.role = role.to_string();
    }
    save(&list)
}

/// Resolve a bearer token to a user; None when unknown.
pub fn by_token(token: &str) -> Option<User> {
    load().into_iter().find(|u| u.token == token)
}

pub fn can_admin(role: &str) -> bool {
    role == "owner" || role == "admin"
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Plan {
    pub name: String,
    #[serde(default)]
    pub max_profiles: u32,
    /// Seconds of proxy time per user; 0 = unlimited.
    #[serde(default)]
    pub traffic_seconds: u64,
}

fn plans_file() -> std::path::PathBuf {
    root().join("plans.json")
}

pub fn plans() -> Vec<Plan> {
    let mut list: Vec<Plan> = fs::read_to_string(plans_file())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    if list.is_empty() {
        list = vec![
            Plan { name: "free".into(), max_profiles: 100, traffic_seconds: 0 },
            Plan { name: "pro".into(), max_profiles: 50, traffic_seconds: 0 },
        ];
        let _ = save_plans(&list);
    }
    list
}

pub fn save_plans(list: &[Plan]) -> Result<()> {
    fs::create_dir_all(root())?;
    fs::write(plans_file(), serde_json::to_vec_pretty(list)?)?;
    Ok(())
}

pub fn set_plan(user: &str, plan: &str) -> Result<()> {
    let mut list = load();
    if let Some(u) = list.iter_mut().find(|u| u.name == user) {
        u.plan = plan.to_string();
    }
    save(&list)
}

/// Effective plan for a user name (falls back to the global settings).
pub fn plan_for(user: &str) -> Option<Plan> {
    let user = load().into_iter().find(|u| u.name == user)?;
    plans().into_iter().find(|p| p.name == user.plan)
}
