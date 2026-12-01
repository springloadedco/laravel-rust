//! How long the deployment that put this process live took, read from Laravel Cloud's API.
//!
//! Cloud starts the new process partway through its deployment, so the deployment this process
//! belongs to is the newest one that had begun when it booted. Until that deployment finishes,
//! the lookup tries again every so often. Cargo's own timing comes from the deployment's build
//! log: the `Finished ... in 0.20s` line.
//!
//! It needs `LARAVEL_CLOUD_API_TOKEN`, a token that may only view this environment, and
//! `LARAVEL_CLOUD_ENVIRONMENT_ID`. Without them the gallery leaves the deploy out.

use std::sync::{LazyLock, OnceLock};
use std::time::Duration;

use laravel::http::client;
use laravel::time::Timestamp;
use serde::Deserialize;
use serde_json::{Value, json};

const API: &str = "https://cloud.laravel.com/api";
const RETRY_EVERY: Duration = Duration::from_secs(20);
const TRIES: u32 = 60;

static BOOTED: OnceLock<Timestamp> = OnceLock::new();
static FOUND: OnceLock<Value> = OnceLock::new();

/// Looks once, on first use, so the servers started for single visits never ask Cloud.
static LOOKING: LazyLock<()> = LazyLock::new(|| {
    let (Ok(token), Ok(environment)) = (std::env::var("LARAVEL_CLOUD_API_TOKEN"), std::env::var("LARAVEL_CLOUD_ENVIRONMENT_ID")) else {
        return;
    };

    laravel::task::spawn(async move {
        for _ in 0..TRIES {
            match find(&token, &environment).await {
                Ok(Some(deploy)) => {
                    let _ = FOUND.set(deploy);
                    return;
                }
                Ok(None) => {}
                Err(error) => tracing::warn!("couldn't read this deployment from Laravel Cloud: {error}"),
            }
            tokio::time::sleep(RETRY_EVERY).await;
        }
    });
});

/// Call when the application has booted.
pub fn begin() {
    BOOTED.get_or_init(Timestamp::now);
}

/// The deployment, once it has finished and been found, or null.
pub fn glance() -> Value {
    LazyLock::force(&LOOKING);
    FOUND.get().cloned().unwrap_or(Value::Null)
}

#[derive(Deserialize)]
struct List<T> {
    data: T,
}

#[derive(Deserialize)]
struct Deployment {
    id: String,
    attributes: Attributes,
}

#[derive(Deserialize)]
struct Attributes {
    slug: String,
    status: String,
    commit_hash: String,
    started_at: Option<Timestamp>,
    finished_at: Option<Timestamp>,
}

#[derive(Deserialize)]
struct Logs {
    build: Phase,
}

#[derive(Deserialize)]
struct Phase {
    #[serde(default)]
    steps: Vec<Step>,
}

#[derive(Deserialize)]
struct Step {
    output: Option<String>,
}

async fn get<T: serde::de::DeserializeOwned>(token: &str, path: &str) -> Result<T, String> {
    let response = client::get(format!("{API}{path}"))
        .header("Authorization", format!("Bearer {token}"))
        .accept_json()
        .timeout(Duration::from_secs(10))
        .await
        .map_err(|error| error.to_string())?;

    if !response.successful() {
        return Err(format!("{path} answered {}", response.status()));
    }

    response.json::<List<T>>().map(|list| list.data).map_err(|error| error.to_string())
}

/// The finished deployment this process belongs to, or `None` while it's still going.
async fn find(token: &str, environment: &str) -> Result<Option<Value>, String> {
    let booted = *BOOTED.get().ok_or("the application hasn't booted")?;
    let deployments: Vec<Deployment> = get(token, &format!("/environments/{environment}/deployments")).await?;

    let Some(ours) = deployments
        .into_iter()
        .filter(|deployment| deployment.attributes.started_at.is_some_and(|started| started <= booted))
        .filter(|deployment| !deployment.attributes.status.ends_with("failed"))
        .max_by_key(|deployment| deployment.attributes.started_at)
    else {
        return Err("no deployment had begun when this process booted".into());
    };

    let Attributes { slug, status, commit_hash, started_at: Some(started), finished_at } = ours.attributes else {
        unreachable!("filtered on started_at");
    };
    let Some(finished) = finished_at.filter(|_| status == "deployment.succeeded") else {
        return Ok(None);
    };

    let logs: Logs = get(token, &format!("/deployments/{}/logs", ours.id)).await?;
    let compile = logs.build.steps.iter().filter_map(|step| step.output.as_deref()).find_map(cargo_seconds);

    Ok(Some(json!({
        "number": slug,
        "commit": commit_hash,
        "seconds": finished.as_second() - started.as_second(),
        "compile": compile,
    })))
}

/// Cargo's time from its `Finished` line, which reads `in 0.20s`, or `in 1m 05s` past a minute.
fn cargo_seconds(output: &str) -> Option<f64> {
    let line = output.lines().find(|line| line.trim_start().starts_with("Finished `"))?;
    let (_, took) = line.rsplit_once(" in ")?;
    let took = took.trim().strip_suffix('s')?;

    match took.split_once("m ") {
        Some((minutes, seconds)) => Some(minutes.parse::<f64>().ok()? * 60.0 + seconds.parse::<f64>().ok()?),
        None => took.parse().ok(),
    }
}

#[cfg(test)]
mod tests {
    use super::cargo_seconds;

    #[test]
    fn reads_cargos_time_under_and_over_a_minute() {
        let log = "Running the build command\n    Finished `release` profile [optimized + debuginfo] target(s) in 0.20s\nRelease binaries";
        assert_eq!(cargo_seconds(log), Some(0.2));
        assert_eq!(cargo_seconds("    Finished `release` profile [optimized] target(s) in 1m 05s"), Some(65.0));
        assert_eq!(cargo_seconds("added 51 packages in 3s"), None);
    }
}
