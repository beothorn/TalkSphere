//! Startup recovery of File Sharing work through the Services coordinator.
//!
//! Callers: node composition, after the participant has recovered deferring to Services, the handlers are registered and the coordinator
//! is open, and before the offering is published. Every unfinished File Sharing operation is resumed from the coordinator's own
//! durable record: a recorded commit is delivered together with its retained decision time, a recorded abort is released, and an
//! operation the participant never saw is aborted. Nothing is executed again and nothing is decided here.
use crate::modules::{
    file_sharing::terms::{SERVICE, TREE_VERSION, VERSION},
    services::{
        Error,
        contract::{Context, OperationKey},
        handler::{Provider, Status},
        persistence::Persistence,
        runtime::{Coordinator, Phase},
    },
};

/// Resume every unfinished File Sharing operation and return how many reached a final decision. An operation that does not reach
/// one is left for the next run; running it twice changes nothing.
/// # Errors
/// The coordinator's or provider's error for the first operation that cannot be resumed.
pub fn resume<P: Persistence>(
    coordinator: &Coordinator<P>,
    context: &Context<'_>,
    provider: &dyn Provider,
) -> Result<usize, Error> {
    tracing::trace!("Resuming unfinished File Sharing operations through Services");
    let mut finished = 0;
    // Both service versions share one participant, so its status answers for either.
    for version in [VERSION, TREE_VERSION] {
        for key in coordinator.pending_provider(context, SERVICE, version)? {
            if resume_one(coordinator, context, provider, key, version)? {
                finished += 1;
            }
        }
    }
    Ok(finished)
}

// Resume one operation: an absent participant means nothing was ever prepared, otherwise the coordinator re-delivers its decision.
fn resume_one<P: Persistence>(
    coordinator: &Coordinator<P>,
    context: &Context<'_>,
    provider: &dyn Provider,
    key: OperationKey,
    version: u32,
) -> Result<bool, Error> {
    let phase = match provider.status(key)? {
        Status::Absent => coordinator.recover_absent_provider(context, key, SERVICE, version)?,
        _ => coordinator.resume(context, key)?,
    };
    Ok(matches!(phase, Phase::Committed | Phase::Aborted))
}
