//! Explicit authenticated feeds exercise: a direct paid feed and a hosted feed from a publisher that never accepts connections, over protected identities.
#[cfg(target_os = "linux")]
#[path = "feeds/exercise.rs"]
mod exercise;
#[cfg(target_os = "linux")]
#[path = "peer/node.rs"]
mod node;
#[cfg(target_os = "linux")]
#[path = "feeds/owners.rs"]
mod owners;

const OVERVIEW: &str = "Usage: cargo run --locked --example feeds -- [run | help run]\n\nRun paid public feeds, direct and hosted, over authenticated loopback and protected identities.\nDetailed help: cargo run --locked --example feeds -- help run\n";
const DETAILS: &str = "Usage: cargo run --locked --example feeds -- run\n\nCreates fresh temporary native stores and five authenticated loopback nodes, each with its own protected identity: two hosts, a direct publisher that serves its own signed feed for a fixed price per page (with every other optional family absent), a publisher that only dials out (like a phone that cannot accept connections) and a reader. The direct publisher signs three messages locally, one with an attachment; the reader pays the fixed read price for two pages and an empty page, checks each result locally and verifies the exact balances. The hosted publisher signs six posts (public, restricted to the reader and restricted to someone else) and stores overlapping parts of them at the two hosts at their exact quoted prices; the reader lists each host with the exclusive cursor, fetches within finite budgets, authenticates and opens the posts itself and sees the post restricted to someone else concealed. Without its key the same reader opens only public posts. The reader finally merges both delivery modes into one newest-first view where repeated sightings are one post. The exercise uses finite demo balances. The temporary root is removed after shutdown. Requires Linux. RUST_LOG controls diagnostics on stderr. Exit status 0 means help/success, 1 means runtime failure and 2 means invalid arguments.\n";

#[derive(Debug, PartialEq, Eq)]
enum Action {
    Overview,
    Details,
    Run,
}

// Parse local commands before creating stores, obtaining keys or opening listeners.
fn parse(args: &[String]) -> Result<Action, &'static str> {
    tracing::trace!("Parsing the feeds exercise command");
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        [] | ["--help" | "-h" | "help"] | ["help", "--help" | "-h"] => Ok(Action::Overview),
        ["help", "run"] => Ok(Action::Details),
        ["run"] => Ok(Action::Run),
        _ => Err("Invalid arguments. Use --help or help run."),
    }
}

// Report only bounded dependency categories instead of printing values, keys or file contents.
#[cfg(target_os = "linux")]
fn failure(error: impl std::fmt::Debug) -> String {
    tracing::trace!("Reporting a feeds exercise dependency failure");
    format!("Feeds exercise failed: {error:?}")
}

// Run only after explicit local authorization and report completion on stdout.
#[cfg(target_os = "linux")]
fn run() -> Result<(), String> {
    tracing::trace!("Running the explicit authenticated feeds exercise");
    talksphere::composition::logging::initialize().map_err(str::to_owned)?;
    exercise::run()?;
    println!(
        "Feeds: read a direct paid feed and a hosted feed from two hosts with the publisher offline, opened a restricted post, and merged both delivery modes into one verified view"
    );
    Ok(())
}

// No unprotected fallback exists on other platforms.
#[cfg(not(target_os = "linux"))]
fn run() -> Result<(), String> {
    Err("The feeds example requires Linux.".into())
}

// Map argument errors and runtime failures to the documented exit statuses.
fn main() {
    tracing::trace!("Entering the feeds exercise command");
    match parse(&std::env::args().skip(1).collect::<Vec<_>>()) {
        Ok(Action::Overview) => print!("{OVERVIEW}"),
        Ok(Action::Details) => print!("{DETAILS}"),
        Ok(Action::Run) => {
            if let Err(error) = run() {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(2);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Commands are parsed locally: no arguments and help forms show the overview, `help run` the details, `run` runs and anything else is invalid.
    #[test]
    fn commands_are_parsed_before_any_work() {
        let args = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        for list in [
            &[][..],
            &["--help"],
            &["-h"],
            &["help"],
            &["help", "--help"],
        ] {
            assert_eq!(parse(&args(list)), Ok(Action::Overview));
        }
        assert_eq!(parse(&args(&["help", "run"])), Ok(Action::Details));
        assert_eq!(parse(&args(&["run"])), Ok(Action::Run));
        for list in [&["run", "now"][..], &["help", "x"], &["start"]] {
            assert!(parse(&args(list)).is_err());
        }
    }
}
