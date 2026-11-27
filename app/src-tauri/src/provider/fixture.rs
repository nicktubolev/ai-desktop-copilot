use std::time::Duration;

use tokio_util::sync::CancellationToken;

use super::{ProviderError, ProviderOutcome};

pub const FAILURE_MARKER: &str = "[fail]";
const DELTA_INTERVAL: Duration = Duration::from_millis(30);

pub async fn run(prompt: &str, image_count: usize, mut on_delta: impl FnMut(&str), cancel: &CancellationToken) -> Result<ProviderOutcome, ProviderError> {
    if prompt.contains(FAILURE_MARKER) {
        return Err(ProviderError::Failed("fixture provider failure requested".into()));
    }
    let reply = match image_count {
        0 => format!("Fixture reply to: {prompt}"),
        count => format!("Fixture reply to: {prompt} (with {count} image)"),
    };
    for word in reply.split_inclusive(' ') {
        tokio::select! {
            () = cancel.cancelled() => return Ok(ProviderOutcome::Canceled),
            () = tokio::time::sleep(DELTA_INTERVAL) => on_delta(word),
        }
    }
    Ok(ProviderOutcome::Completed)
}
