//! Command-line entry point. Protocol behavior belongs to `modules`.

mod args;
mod board;
mod help;
mod identity;
mod ledger;
mod node;
mod node_ctl;
mod serve;
mod server_args;

use std::{ffi::OsString, process::ExitCode};

use args::Command;

/// Run the CLI with arguments excluding the executable name.
pub fn run(arguments: impl IntoIterator<Item = OsString>) -> ExitCode {
    tracing::trace!(function = "cli::run", "Dispatching command-line input");
    let arguments: Result<Vec<String>, _> = arguments
        .into_iter()
        .map(|argument| argument.into_string())
        .collect();

    let command = match arguments {
        Ok(arguments) => args::parse(&arguments),
        Err(_) => Err("arguments must be valid UTF-8".to_owned()),
    };

    if matches!(
        &command,
        Ok(Command::ServeConfigured(_)
            | Command::Identity { .. }
            | Command::Board { .. }
            | Command::NodeInit { .. }
            | Command::NodeShow { .. }
            | Command::ApiToken { .. }
            | Command::NodeBackup { .. }
            | Command::NodeRestore { .. }
            | Command::Ledger { .. })
    ) && let Err(error) = crate::composition::logging::initialize()
    {
        eprintln!("error: {error}");
        return ExitCode::FAILURE;
    }

    match command {
        // The worker logs nothing (its stderr is closed) and writes only its one reply to stdout.
        Ok(Command::ComputeWorker) => compute_worker(),
        Ok(Command::Help(topic)) => {
            print!("{}", help::render(topic));
            ExitCode::SUCCESS
        }
        Ok(Command::Version) => {
            println!("talksphere {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Ok(Command::Ledger {
            path,
            local,
            account,
        }) => match ledger::show(&path, local, account) {
            Ok(output) => {
                print!("{output}");
                ExitCode::SUCCESS
            }
            Err(error) => {
                if tracing::enabled!(tracing::Level::ERROR) {
                    tracing::error!(%error,"Ledger inspection failed without changing accounting");
                } else {
                    eprintln!("error: {error}");
                }
                ExitCode::FAILURE
            }
        },
        Ok(Command::Board { path, publisher }) => {
            let result = match publisher {
                Some(id) => board::show(&path, id),
                None => board::validate(&path),
            };
            match result {
                Ok(output) => {
                    print!("{output}");
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    if tracing::enabled!(tracing::Level::ERROR) {
                        tracing::error!(%error,"Local Board command failed without publication");
                    } else {
                        eprintln!("error: {error}");
                    }
                    ExitCode::FAILURE
                }
            }
        }
        Ok(Command::Identity { path, create }) => match identity::execute(&path, create) {
            Ok(public) => {
                println!("{public}");
                ExitCode::SUCCESS
            }
            Err(error) => {
                tracing::error!(%error,"Identity operation failed; exiting without replacement");
                ExitCode::FAILURE
            }
        },
        Ok(Command::NodeInit { root, config }) => match node::init(&root, config.as_deref()) {
            Ok(public) => {
                println!("{public}");
                ExitCode::SUCCESS
            }
            Err(error) => {
                tracing::error!(%error,"Node initialization failed; existing state is unchanged");
                ExitCode::FAILURE
            }
        },
        Ok(Command::NodeBackup { root, output }) => match node::backup(&root, &output) {
            Ok(output) => {
                print!("{output}");
                ExitCode::SUCCESS
            }
            Err(error) => {
                tracing::error!(%error, "The node backup failed; nothing was kept");
                ExitCode::FAILURE
            }
        },
        Ok(Command::NodeRestore {
            backup,
            root,
            config,
        }) => match node::restore(&backup, &root, config.as_deref()) {
            Ok(output) => {
                print!("{output}");
                ExitCode::SUCCESS
            }
            Err(error) => {
                tracing::error!(%error, "The node restore failed; the new root is not usable");
                ExitCode::FAILURE
            }
        },
        Ok(Command::ApiToken {
            root,
            client,
            action,
        }) => match node::api_token(&root, &client, &action) {
            Ok(output) => {
                print!("{output}");
                ExitCode::SUCCESS
            }
            Err(error) => {
                tracing::error!(%error, "The Node API client token was not changed");
                ExitCode::FAILURE
            }
        },
        Ok(Command::NodeShow { root }) => match node::show(&root) {
            Ok(output) => {
                print!("{output}");
                ExitCode::SUCCESS
            }
            Err(error) => {
                tracing::error!(%error,"Node inspection failed");
                ExitCode::FAILURE
            }
        },
        Ok(Command::NodeCtl(ctl)) => match node_ctl::execute(&ctl) {
            Ok(output) => {
                print!("{output}");
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("error: {error}");
                ExitCode::FAILURE
            }
        },
        Ok(Command::ServeConfigured(args)) => match serve::execute(&args) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                tracing::error!(%error,"Server failed; releasing resources and exiting");
                ExitCode::FAILURE
            }
        },

        Err(error) => {
            eprintln!("error: {error}\nTry 'talksphere --help' for usage.");
            ExitCode::from(2)
        }
    }
}

// Serve one evaluation on standard input and output; a failure is an exit status the launcher reads as an infrastructure
// failure, never a language error.
#[cfg(target_os = "linux")]
fn compute_worker() -> ExitCode {
    use crate::modules::computation::runtime::worker;
    /// Largest source a worker accepts: above any source this build's providers advertise, so a local check of another
    /// implementation's larger bound still runs.
    const MAXIMUM_SOURCE_BYTES: u64 = 4 * 1_048_576;
    let served = worker::serve(
        &mut std::io::stdin().lock(),
        &mut std::io::stdout().lock(),
        worker::request_bound(MAXIMUM_SOURCE_BYTES),
    );
    if served.is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

// Unsupported platforms run no computation.
#[cfg(not(target_os = "linux"))]
fn compute_worker() -> ExitCode {
    eprintln!("error: computation is unsupported on this platform");
    ExitCode::FAILURE
}
