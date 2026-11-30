//! Startup recovery of Computation work through the Services coordinator.
//!
//! Callers: node composition, after [`ComputationProvider::recover`](super::provider::ComputationProvider::recover) has
//! failed interrupted attempts, the handlers are registered and the coordinator is open, and before the offering is
//! published. Every unfinished operation is resumed from the coordinator's durable record: a recorded commit is delivered,
//! a recorded abort is released, and an operation the provider never staged or failed itself is aborted without a
//! charge. Nothing is
//! executed again.
use crate::modules::{
    computation::terms::{SERVICE, VERSION},
    services::{
        Error,
        contract::Context,
        handler::{Provider, Status},
        persistence::Persistence,
        runtime::{Coordinator, Phase},
    },
};

/// Resume every unfinished Computation operation and return how many reached a final decision. An operation that does
/// not reach one is left for the next run; running this twice changes nothing.
/// # Errors
/// The coordinator's or provider's error for the first operation that cannot be resumed.
pub fn resume<P: Persistence>(
    coordinator: &Coordinator<P>,
    context: &Context<'_>,
    provider: &dyn Provider,
) -> Result<usize, Error> {
    tracing::trace!("Resuming unfinished Computation operations through Services");
    let mut finished = 0;
    for key in coordinator.pending_provider(context, SERVICE, VERSION)? {
        let phase = match provider.status(key)? {
            // An attempt the provider never staged, or failed itself (a worker failure or an interrupted run), has nothing
            // to deliver: the coordinator aborts it without a charge.
            Status::Absent | Status::Aborted => {
                coordinator.recover_absent_provider(context, key, SERVICE, VERSION)?
            }
            _ => coordinator.resume(context, key)?,
        };
        if matches!(phase, Phase::Committed | Phase::Aborted) {
            finished += 1;
        }
    }
    Ok(finished)
}
