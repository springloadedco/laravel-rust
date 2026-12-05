//! The site's running totals, kept in Laravel Cloud Object Storage so a deploy or a restart
//! doesn't set them back to zero: the servers booted, sand poured, pixels placed and who placed
//! them, requests answered, chess moves played, cells changed in Cratecraft, the wake races, and both
//! games' scores. Cratecraft's world and its log of edits are kept beside them, in files of their own.
//! The canvas, the sand world and anything else live start afresh.
//!
//! A tick reads them from the `snapshots` disk when the process boots, then writes them every
//! WRITE_EVERY and once more as the process stops. Cloud boots the new process before it stops the
//! old one, so what the old one counts after the new one has read is lost: at most a few seconds.
//! Without the disk, such as on your machine, nothing is read or written.

use std::sync::LazyLock;
use std::time::Duration;

use laravel::storage::{self, NotFound};
use serde_json::{Value, json};
use tokio::sync::watch;

use crate::{canvas, chess, cratecraft, game, league, load, sand, servers, wake};

/// The Object Storage bucket's disk name in Laravel Cloud.
const DISK: &str = "snapshots";
const PATH: &str = "totals.json";
const WORLD: &str = "cratecraft/world.bin";
const LOG: &str = "cratecraft/log.json";
pub const WRITE_EVERY: Duration = Duration::from_secs(30);
/// How long a game waits for the totals before it starts without its scores.
const PATIENCE: Duration = Duration::from_secs(5);

/// What the bucket held when this process booted, once it has been read: null when it held
/// nothing or there's no bucket.
static READ: LazyLock<watch::Sender<Option<Value>>> = LazyLock::new(|| watch::channel(None).0);

/// The tick. It reads the totals until it has them, and only then writes, so a process that
/// couldn't read never writes over them with its own smaller numbers.
pub async fn keep() -> laravel::Result<()> {
    if servers::for_one_visit() {
        return Ok(());
    }
    let Ok(disk) = storage::disk(DISK) else {
        READ.send_replace(Some(Value::Null));
        return Ok(());
    };

    let read = READ.borrow().clone();
    let Some(read) = read else {
        let read = match disk.get(PATH).await {
            Ok(bytes) => serde_json::from_slice(&bytes)?,
            Err(error) if error.is::<NotFound>() => Value::Null,
            Err(error) => return Err(error),
        };
        servers::restore(&read["servers"]);
        sand::restore(&read["sand"]);
        canvas::restore(&read["canvas"]);
        chess::restore(&read["chess"]);
        load::restore(&read["load"]);
        wake::restore(&read["wake"]);
        let (world, log) = (optional(disk.get(WORLD).await)?, optional(disk.get(LOG).await)?);
        cratecraft::restore(&read["cratecraft"], world, log);
        READ.send_replace(Some(read));
        return Ok(());
    };

    let totals = json!({
        "servers": servers::kept(),
        "sand": sand::kept(),
        "canvas": canvas::kept(),
        "chess": chess::kept(),
        "load": load::kept(),
        "wake": wake::kept(),
        "cratecraft": cratecraft::kept(),
        // A game that hasn't started since the boot still has the scores it was read with.
        "tag": game::kept().unwrap_or_else(|| read["tag"].clone()),
        "league": league::kept().unwrap_or_else(|| read["league"].clone()),
    });

    disk.put(PATH, serde_json::to_vec(&totals)?).await?;

    // The world and its log only when they changed, the log first, so a world is never newer than its log...
    if let Some((changes, world, log)) = cratecraft::unsaved() {
        disk.put(LOG, log).await?;
        disk.put(WORLD, world).await?;
        cratecraft::saved(changes);
    }

    Ok(())
}

/// A file's bytes, or none when the bucket doesn't have it.
fn optional(read: laravel::Result<storage::Bytes>) -> laravel::Result<Option<Vec<u8>>> {
    match read {
        Ok(bytes) => Ok(Some(bytes.to_vec())),
        Err(error) if error.is::<NotFound>() => Ok(None),
        Err(error) => Err(error),
    }
}

/// A game's scores as they were read at boot, null when there were none, or `None` when they
/// couldn't be read in time. A game that starts without them never writes its own, which would
/// replace them.
pub async fn read(game: &str) -> Option<Value> {
    let mut reading = READ.subscribe();
    let Ok(Ok(read)) = tokio::time::timeout(PATIENCE, reading.wait_for(Option::is_some)).await else {
        return None;
    };

    read.as_ref().map(|read| read[game].clone())
}
