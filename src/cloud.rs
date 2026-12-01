//! What Laravel Cloud's API says about where this process runs: the compute its App cluster has,
//! and how long the deployment that put this process live took.
//!
//! Cloud starts the new process partway through its deployment, so the deployment this process
//! belongs to is the newest one that had begun when it booted. Until that deployment finishes,
//! the lookup tries again every so often. Cargo's own timing comes from the deployment's build
//! log: the `Finished ... in 0.20s` line.
//!
//! It needs `LARAVEL_CLOUD_API_TOKEN`, a token that may only view this environment, and
//! `LARAVEL_CLOUD_ENVIRONMENT_ID`. Without them the gallery leaves both out.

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
static DEPLOYMENT: OnceLock<Value> = OnceLock::new();
static COMPUTE: OnceLock<Value> = OnceLock::new();

/// Looks once, on first use, so the servers started for single visits never ask Cloud.
static LOOKING: LazyLock<()> = LazyLock::new(|| {
    let (Ok(token), Ok(environment)) = (std::env::var("LARAVEL_CLOUD_API_TOKEN"), std::env::var("LARAVEL_CLOUD_ENVIRONMENT_ID")) else {
        return;
    };

    laravel::task::spawn(async move {
        for _ in 0..TRIES {
            if COMPUTE.get().is_none() {
                match read_compute(&token, &environment).await {
                    Ok(compute) => drop(COMPUTE.set(compute)),
                    Err(error) => tracing::warn!("couldn't read this environment's compute from Laravel Cloud: {error}"),
                }
            }
            if DEPLOYMENT.get().is_none() {
                match find(&token, &environment).await {
                    Ok(Some(deploy)) => drop(DEPLOYMENT.set(deploy)),
                    Ok(None) => {}
                    Err(error) => tracing::warn!("couldn't read this deployment from Laravel Cloud: {error}"),
                }
            }
            if COMPUTE.get().is_some() && DEPLOYMENT.get().is_some() {
                return;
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
pub fn deployment() -> Value {
    LazyLock::force(&LOOKING);
    DEPLOYMENT.get().cloned().unwrap_or(Value::Null)
}

/// The App cluster's compute, once it has been read, or null.
pub fn compute() -> Value {
    LazyLock::force(&LOOKING);
    COMPUTE.get().cloned().unwrap_or(Value::Null)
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

#[derive(Deserialize)]
struct Instance {
    attributes: InstanceAttributes,
}

#[derive(Deserialize)]
struct InstanceAttributes {
    r#type: String,
    size: String,
    scaling_type: String,
    min_replicas: u32,
    max_replicas: u32,
}

#[derive(Deserialize)]
struct Sizes {
    general: Vec<Size>,
}

#[derive(Deserialize)]
struct Size {
    name: String,
    label: String,
    cpu_count: u32,
    memory_mib: u32,
}

#[derive(Deserialize)]
struct Region {
    region: String,
    label: String,
}

/// An environment with its application included, which says the region.
#[derive(Deserialize)]
struct WithApplication {
    included: Vec<Application>,
}

#[derive(Deserialize)]
struct Application {
    attributes: ApplicationAttributes,
}

#[derive(Deserialize)]
struct ApplicationAttributes {
    region: String,
}

/// The whole body of a response from Cloud's API.
async fn fetch<T: serde::de::DeserializeOwned>(token: &str, path: &str) -> Result<T, String> {
    let response = client::get(format!("{API}{path}"))
        .header("Authorization", format!("Bearer {token}"))
        .accept_json()
        .timeout(Duration::from_secs(10))
        .await
        .map_err(|error| error.to_string())?;

    if !response.successful() {
        return Err(format!("{path} answered {}", response.status()));
    }

    response.json::<T>().map_err(|error| error.to_string())
}

/// The `data` of a response from Cloud's API.
async fn get<T: serde::de::DeserializeOwned>(token: &str, path: &str) -> Result<T, String> {
    fetch::<List<T>>(token, path).await.map(|list| list.data)
}

/// The size, replicas and region of the environment's App cluster, the one that serves its
/// requests.
async fn read_compute(token: &str, environment: &str) -> Result<Value, String> {
    let instances: Vec<Instance> = get(token, &format!("/environments/{environment}/instances")).await?;
    let app = instances.into_iter().map(|instance| instance.attributes).find(|instance| instance.r#type == "app").ok_or("the environment has no App cluster")?;

    let sizes: Sizes = get(token, "/instances/sizes").await?;
    let size = sizes.general.into_iter().find(|size| size.name == app.size).ok_or_else(|| format!("Cloud doesn't list the size {}", app.size))?;

    let environment: WithApplication = fetch(token, &format!("/environments/{environment}?include=application")).await?;
    let region = environment.included.into_iter().next().ok_or("the environment came without its application")?.attributes.region;
    let regions: Vec<Region> = get(token, "/meta/regions").await?;
    let region = regions.into_iter().find(|known| known.region == region).map_or(region, |known| known.label);

    Ok(json!({
        "size": size.label,
        "cpus": size.cpu_count,
        "memory": size.memory_mib,
        "replicas": app.min_replicas,
        "maxReplicas": app.max_replicas,
        "autoscales": app.scaling_type != "none",
        "region": region,
    }))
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
