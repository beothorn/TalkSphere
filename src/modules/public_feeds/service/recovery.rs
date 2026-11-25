//! Startup recovery of feed reads through the Services coordinator.
//!
//! Callers: node composition, after the provider journal and feed are open, the handlers are registered and the coordinator
//! is open, and before the offering is published. Every unfinished feed operation is resumed from the coordinator's own
//! durable record: a recorded commit is delivered, a recorded abort is released, and an operation the provider never staged is aborted.
//! A read changes no state, so recovery never charges twice and never executes a read again. Nothing is decided here.
use crate::modules::{
    public_feeds::terms::{SERVICE, VERSION},
    services::{
        Error,
        contract::{Context, OperationKey},
        handler::{Provider, Status},
        persistence::Persistence,
        runtime::{Coordinator, Phase},
    },
};

/// Resume every unfinished feed operation and return how many reached a final decision. An operation that does not reach
/// one is left for the next run; running it twice changes nothing.
/// # Errors
/// The coordinator's or provider's error for the first operation that cannot be resumed.
pub fn resume<P: Persistence>(
    coordinator: &Coordinator<P>,
    context: &Context<'_>,
    provider: &dyn Provider,
) -> Result<usize, Error> {
    tracing::trace!("Resuming unfinished feed operations through Services");
    let mut finished = 0;
    for key in coordinator.pending_provider(context, SERVICE, VERSION)? {
        if resume_one(coordinator, context, provider, key)? {
            finished += 1;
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
) -> Result<bool, Error> {
    let phase = match provider.status(key)? {
        Status::Absent => coordinator.recover_absent_provider(context, key, SERVICE, VERSION)?,
        _ => coordinator.resume(context, key)?,
    };
    Ok(matches!(phase, Phase::Committed | Phase::Aborted))
}
