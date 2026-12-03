//! `node-ctl`: send one authorized request to a running node over its owner-only control socket.
//!
//! Parsing is effect-free; execution reads only the files the command names, sends one request and
//! prints the node's reply. Spending always needs an explicit `--max-spend`, expected bytes stay on
//! this side until a check, and retrieved bytes are written only from a validated reply.
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::PathBuf};

/// Actions with the options each accepts; required options come first.
const ACTIONS: &[(&str, &[&str], &[&str])] = &[
    ("status", &[], &[]),
    ("leases", &[], &[]),
    ("outcomes", &[], &["--unknown"]),
    ("grant", &["--peer", "--amount"], &["--request-id"]),
    ("own", &["--peer", "--amount"], &[]),
    ("trust", &["--peer", "--millionths"], &[]),
    ("balance", &["--peer"], &[]),
    ("fetch", &["--contact"], &[]),
    ("fulfil", &["--contact"], &[]),
    ("wanted-add", &["--file"], &[]),
    ("replica-add", &["--file"], &[]),
    ("replicas", &[], &[]),
    ("policy-show", &[], &[]),
    ("policy-explain", &["--peer"], &[]),
    (
        "store",
        &["--contact", "--file", "--retention-seconds", "--max-spend"],
        &["--encrypt", "--issuer"],
    ),
    (
        "retrieve",
        &["--lease", "--max-spend"],
        &["--provider", "--offset", "--length", "--output"],
    ),
    (
        "renew",
        &["--lease", "--seconds", "--max-spend"],
        &["--provider", "--expected-expiry"],
    ),
    (
        "check",
        &["--lease", "--max-spend"],
        &[
            "--provider",
            "--offset",
            "--expected-file",
            "--expected-byte",
        ],
    ),
    ("remove", &["--lease", "--max-spend"], &["--provider"]),
    ("credential", &[], &[]),
    ("messages", &[], &[]),
    (
        "message-send",
        &[
            "--to",
            "--credential",
            "--file",
            "--via",
            "--retention-seconds",
            "--max-spend",
        ],
        &[],
    ),
    ("message-inbox", &["--via", "--max-spend"], &[]),
    (
        "message-read",
        &["--message", "--output", "--max-spend"],
        &[],
    ),
    (
        "message-status",
        &["--placement", "--provider", "--max-spend"],
        &[],
    ),
    (
        "message-renew",
        &["--placement", "--provider", "--seconds", "--max-spend"],
        &[],
    ),
    (
        "message-remove",
        &["--placement", "--provider", "--max-spend"],
        &["--minimum-release"],
    ),
    (
        "page-publish",
        &["--dir", "--via", "--retention-seconds", "--max-spend"],
        &["--sequence", "--readers"],
    ),
    (
        "page-get",
        &["--publisher", "--via", "--output", "--max-spend"],
        &[],
    ),
    (
        "feed-post",
        &["--body"],
        &[
            "--own-feed",
            "--via",
            "--retention-seconds",
            "--max-spend",
            "--sequence",
            "--readers",
        ],
    ),
    ("feed-follow", &["--publisher"], &["--direct", "--hosts"]),
    ("feed-unfollow", &["--publisher"], &[]),
    ("feed-read", &["--max-spend"], &[]),
    ("feed-show", &[], &[]),
    ("discovery", &[], &[]),
    (
        "discovery-publish",
        &["--via", "--max-spend"],
        &["--endpoints", "--lifetime-seconds"],
    ),
    (
        "discovery-trust-publish",
        &["--subject", "--via", "--max-spend"],
        &["--lifetime-seconds"],
    ),
    ("discovery-index", &["--file", "--via", "--max-spend"], &[]),
    (
        "discovery-resolve",
        &["--identity", "--via", "--max-spend"],
        &["--limit"],
    ),
    (
        "discovery-locate",
        &["--share", "--via", "--max-spend"],
        &["--limit"],
    ),
    (
        "discovery-trust",
        &["--subject", "--via", "--max-spend"],
        &["--limit"],
    ),
    (
        "discovery-identities",
        &["--via", "--max-spend"],
        &["--after", "--limit"],
    ),
    (
        "discovery-trust-list",
        &["--via", "--max-spend"],
        &[
            "--after-evaluator",
            "--after-subject",
            "--after-record",
            "--limit",
        ],
    ),
    ("discovery-check", &["--placement", "--via"], &[]),
    (
        "discovery-lookup",
        &["--max-spend"],
        &["--identity", "--share", "--subject", "--via", "--queries"],
    ),
    ("files", &[], &[]),
    (
        "files-share",
        &["--path"],
        &["--copy", "--manifest-version"],
    ),
    ("files-withdraw", &["--share"], &["--via", "--max-spend"]),
    ("files-publish", &["--share", "--via", "--max-spend"], &[]),
    (
        "files-catalog",
        &["--via", "--max-spend"],
        &["--after", "--limit", "--version"],
    ),
    ("files-manifest", &["--share", "--via", "--max-spend"], &[]),
    (
        "files-download",
        &["--share", "--max-spend"],
        &[
            "--output",
            "--via",
            "--locate",
            "--indexers",
            "--queries",
            "--max-per-host",
        ],
    ),
    (
        "compute",
        &["--via", "--max-ms", "--max-spend"],
        &["--file", "--source", "--language", "--language-version"],
    ),
    ("compute-check", &["--operation"], &["--deterministic"]),
];

/// Options that are switches and take no value.
const SWITCHES: &[&str] = &[
    "--unknown",
    "--own-feed",
    "--locate",
    "--copy",
    "--deterministic",
    "--encrypt",
];
/// Most files one page may carry, and the largest one, matching the node's page bounds.
const MAXIMUM_SITE_FILES: usize = 32;
const MAXIMUM_SITE_FILE_BYTES: u64 = 16384;

/// A validated but not yet executed control command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Ctl {
    pub root: PathBuf,
    pub action: String,
    pub options: BTreeMap<String, String>,
}

// Parse `--node-root DIR ACTION [--option VALUE]...` without any effect.
pub(super) fn parse(words: &[String]) -> Result<Ctl, String> {
    tracing::trace!("Parsing a node-ctl command");
    let [flag, root, action, rest @ ..] = words else {
        return Err("node-ctl requires --node-root DIRECTORY and an action".into());
    };
    if flag != "--node-root" || root.is_empty() {
        return Err("node-ctl requires --node-root DIRECTORY first".into());
    }
    let (_, required, optional) = ACTIONS
        .iter()
        .find(|(name, _, _)| name == action)
        .ok_or_else(|| format!("unknown node-ctl action {action:?}"))?;
    let mut options = BTreeMap::new();
    let mut words = rest.iter();
    while let Some(name) = words.next() {
        let allowed = required.contains(&name.as_str()) || optional.contains(&name.as_str());
        if !allowed {
            return Err(format!("option {name:?} is not valid for {action}"));
        }
        // Switches take no value; every other option needs a nonempty value.
        let value = if SWITCHES.contains(&name.as_str()) {
            "yes".to_string()
        } else {
            words
                .next()
                .filter(|v| !v.is_empty())
                .ok_or_else(|| format!("{name} needs a value"))?
                .clone()
        };
        if options.insert(name.clone(), value).is_some() {
            return Err(format!("{name} was given twice"));
        }
    }
    if let Some(missing) = required.iter().find(|name| !options.contains_key(**name)) {
        return Err(format!("{action} requires {missing}"));
    }
    if action == "feed-post" {
        let hosted = ["--via", "--retention-seconds", "--max-spend"];
        let own = options.contains_key("--own-feed");
        if own == hosted.iter().any(|name| options.contains_key(*name))
            || (!own && !hosted.iter().all(|name| options.contains_key(*name)))
        {
            return Err(
                "feed-post needs either --own-feed or all of --via, --retention-seconds and --max-spend".into(),
            );
        }
    }
    if action == "files-download"
        && !options.contains_key("--via")
        && !options.contains_key("--locate")
    {
        return Err("files-download requires --via or --locate".into());
    }
    if action == "compute" && options.contains_key("--file") == options.contains_key("--source") {
        return Err("compute requires exactly one of --file and --source".into());
    }
    if action == "files-withdraw"
        && options.contains_key("--via") != options.contains_key("--max-spend")
    {
        return Err(
            "files-withdraw needs both --via and --max-spend to announce the withdrawal".into(),
        );
    }
    if action == "discovery-lookup"
        && ["--identity", "--share", "--subject"]
            .iter()
            .filter(|name| options.contains_key(**name))
            .count()
            != 1
    {
        return Err(
            "discovery-lookup requires exactly one of --identity, --share and --subject".into(),
        );
    }
    if action == "check"
        && options.contains_key("--expected-file") == options.contains_key("--expected-byte")
    {
        return Err("check requires exactly one of --expected-file and --expected-byte".into());
    }
    if action == "check"
        && options.contains_key("--expected-byte")
        && !options.contains_key("--offset")
    {
        return Err("--expected-byte requires --offset".into());
    }
    for (name, value) in &options {
        let numeric = matches!(
            name.as_str(),
            "--amount"
                | "--millionths"
                | "--request-id"
                | "--retention-seconds"
                | "--max-spend"
                | "--offset"
                | "--length"
                | "--seconds"
                | "--expected-expiry"
                | "--minimum-release"
                | "--sequence"
                | "--lifetime-seconds"
                | "--limit"
                | "--queries"
                | "--max-per-host"
                | "--manifest-version"
                | "--version"
                | "--max-ms"
        );
        if numeric && value.parse::<u64>().is_err() {
            return Err(format!("{name} must be an unsigned integer"));
        }
    }
    Ok(Ctl {
        root: root.into(),
        action: action.clone(),
        options,
    })
}

// Send the request and render the reply; the returned text is printed on success.
#[cfg(target_os = "linux")]
pub(super) fn execute(ctl: &Ctl) -> Result<String, String> {
    use crate::composition::node::{
        control::client::{Reply, call},
        layout::Layout,
    };
    tracing::trace!("Executing a node-ctl command");
    let request = build(ctl)?;
    // A download runs until it is complete or every host stops, which for a large share can be hours; other commands get an
    // hour, longer than any node-side request deadline.
    let timeout = if ctl.action == "files-download" {
        std::time::Duration::from_secs(30 * 86_400)
    } else {
        std::time::Duration::from_secs(3700)
    };
    match call(&Layout::new(&ctl.root).control(), &request, timeout)? {
        Reply::Error { code, message } => {
            if ctl.action == "files-download"
                && let Some(path) = ctl.options.get("--output")
            {
                // Only an empty directory this command created is removed; anything extracted stays.
                let _ = std::fs::remove_dir(path);
            }
            Err(format!("{code}: {message}"))
        }
        Reply::Ok(mut result) => {
            if let Some(path) = ctl
                .options
                .get("--output")
                .filter(|_| ctl.action != "files-download")
            {
                if ctl.action == "page-get" {
                    write_site(path, &mut result)?;
                } else {
                    write_output(path, &mut result)?;
                }
            }
            Ok(serde_json::to_string_pretty(&result)
                .map_err(|_| "reply could not be rendered".to_string())?
                + "\n")
        }
    }
}
// Unsupported platforms have no node.
#[cfg(not(target_os = "linux"))]
pub(super) fn execute(_ctl: &Ctl) -> Result<String, String> {
    tracing::trace!("Rejecting unsupported node platform");
    Err("the node is unsupported on this platform".into())
}

// Build the control request, reading local files only for store and check.
fn build(ctl: &Ctl) -> Result<Value, String> {
    tracing::trace!("Building a node-ctl request");
    let o = &ctl.options;
    let number = |name: &str| o.get(name).and_then(|v| v.parse::<u64>().ok());
    let mut request =
        json!({"id": number("--request-id").unwrap_or_else(random_id), "op": ctl.action});
    let mut set = |key: &str, value: Value| request[key] = value;
    for (flag, key) in [
        ("--peer", "peer"),
        ("--contact", "contact"),
        ("--lease", "lease"),
        ("--provider", "provider"),
        ("--to", "to"),
        ("--via", "via"),
        ("--message", "message"),
        ("--placement", "placement"),
        ("--publisher", "publisher"),
        ("--hosts", "hosts"),
        ("--direct", "direct"),
        ("--endpoints", "endpoints"),
        ("--subject", "subject"),
        ("--identity", "identity"),
        ("--share", "share"),
        ("--after", "after"),
        ("--after-evaluator", "afterEvaluator"),
        ("--after-subject", "afterSubject"),
        ("--after-record", "afterRecord"),
        ("--indexers", "indexers"),
        ("--source", "source"),
        ("--language", "language"),
        ("--language-version", "languageVersion"),
        ("--operation", "operation"),
        ("--issuer", "issuer"),
    ] {
        if let Some(v) = o.get(flag) {
            set(key, json!(v));
        }
    }
    for (flag, key) in [
        ("--amount", "amount"),
        ("--millionths", "millionths"),
        ("--retention-seconds", "retentionSeconds"),
        ("--max-spend", "maximum"),
        ("--offset", "offset"),
        ("--length", "length"),
        ("--seconds", "seconds"),
        ("--expected-expiry", "expectedExpiresAt"),
        ("--minimum-release", "minimumRelease"),
        ("--sequence", "sequence"),
        ("--lifetime-seconds", "lifetimeSeconds"),
        ("--limit", "limit"),
        ("--queries", "queries"),
        ("--max-per-host", "maximumPerHost"),
        ("--manifest-version", "manifestVersion"),
        ("--version", "version"),
        ("--max-ms", "maxMilliseconds"),
    ] {
        if let Some(v) = number(flag) {
            set(key, json!(v));
        }
    }
    if o.contains_key("--unknown") {
        set("unknownOnly", json!(true));
    }
    if o.contains_key("--locate") {
        set("locate", json!(true));
    }
    if o.contains_key("--copy") {
        set("copy", json!(true));
    }
    if o.contains_key("--encrypt") {
        set("encrypt", json!(true));
    }
    if o.contains_key("--deterministic") {
        set("deterministic", json!(true));
    }
    if let Some(path) = o.get("--path") {
        set("path", json!(absolute(path)?));
    }
    // The node extracts a download itself into a fresh directory only this user may read.
    if let Some(directory) = o.get("--output")
        && ctl.action == "files-download"
    {
        create_output(directory)?;
        set("output", json!(absolute(directory)?));
    }
    if o.contains_key("--own-feed") {
        set("direct", json!(true));
    }
    if let Some(body) = o.get("--body") {
        set(
            "body",
            json!(crate::composition::node::control::protocol::hex(
                body.as_bytes()
            )),
        );
    }
    if let Some(dir) = o.get("--dir") {
        set("resources", read_site(std::path::Path::new(dir))?);
    }
    if let Some(files) = o.get("--readers") {
        let mut credentials = Vec::new();
        for path in files.split(',') {
            let bytes = std::fs::read(path)
                .map_err(|_| "a reader credential file is unreadable".to_string())?;
            credentials.push(json!(crate::composition::node::control::protocol::hex(
                &bytes
            )));
        }
        set("readers", Value::Array(credentials));
    }
    // Computation source is UTF-8 text, read on this machine and sent as it is.
    if let Some(path) = o.get("--file").filter(|_| ctl.action == "compute") {
        let source = std::fs::read(path)
            .ok()
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .ok_or_else(|| "the source file is unreadable or not UTF-8".to_string())?;
        set("source", json!(source));
    }
    if let Some(path) = o.get("--file").filter(|_| ctl.action != "compute") {
        let data =
            std::fs::read(path).map_err(|_| "the file to store is unreadable".to_string())?;
        // A Discovery record file holds one exact signed record; every other file is content to store.
        let key = if ctl.action == "discovery-index" {
            "record"
        } else {
            "data"
        };
        set(
            key,
            json!(crate::composition::node::control::protocol::hex(&data)),
        );
    }

    // A recipient credential shared out of band (the recipient's node-ctl credential output) is read locally.
    if let Some(path) = o.get("--credential") {
        let credential =
            std::fs::read(path).map_err(|_| "the credential file is unreadable".to_string())?;
        set(
            "credential",
            json!(crate::composition::node::control::protocol::hex(
                &credential
            )),
        );
    }
    if ctl.action == "check" {
        let (offset, byte) = expected(o)?;
        set("offset", json!(offset));
        set(
            "expectedByte",
            json!(crate::composition::node::control::protocol::hex(&[byte])),
        );
    }
    Ok(request)
}

// The absolute form of an operator path, since the node resolves it from its own directory.
fn absolute(path: &str) -> Result<String, String> {
    std::path::absolute(path)
        .ok()
        .and_then(|p| p.into_os_string().into_string().ok())
        .ok_or_else(|| "the path must be valid text".to_string())
}

// Create the new owner-only directory a download is extracted into; an existing path is refused.
fn create_output(path: &str) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(path)
            .map_err(|_| "the output directory must be new and creatable".to_string())
    }
    #[cfg(not(unix))]
    Err("downloads are only supported on Unix".into())
}

// Resolve the private expected byte locally: from the original file at a sampled or given offset, or explicit hex.
fn expected(options: &BTreeMap<String, String>) -> Result<(u64, u8), String> {
    tracing::trace!("Resolving the private expected check byte");
    if let Some(hex) = options.get("--expected-byte") {
        let byte = crate::composition::node::control::protocol::unhex(hex)
            .filter(|b| b.len() == 1)
            .ok_or("--expected-byte must be exactly one byte of lowercase hex")?[0];
        let offset = options
            .get("--offset")
            .and_then(|v| v.parse().ok())
            .ok_or("--offset is required")?;
        return Ok((offset, byte));
    }
    let path = options
        .get("--expected-file")
        .ok_or("--expected-file is required")?;
    let data = std::fs::read(path).map_err(|_| "the expected file is unreadable".to_string())?;
    if data.is_empty() {
        return Err("the expected file is empty".into());
    }
    let offset = match options.get("--offset").and_then(|v| v.parse::<u64>().ok()) {
        Some(offset) => offset,
        None => crate::modules::storage::requester::sampling::offset(
            &mut crate::modules::cryptography::random::SystemEntropy,
            data.len() as u64,
            64,
        )
        .map_err(|_| "a random offset could not be chosen".to_string())?,
    };
    let byte = *data
        .get(usize::try_from(offset).map_err(|_| "offset is too large")?)
        .ok_or("offset is outside the expected file")?;
    Ok((offset, byte))
}

// Write validated retrieved bytes to a new owner-only file and remove them from the printed reply.
#[cfg(target_os = "linux")]
fn write_output(path: &str, result: &mut Value) -> Result<(), String> {
    use std::{io::Write, os::unix::fs::OpenOptionsExt};
    tracing::trace!("Writing validated retrieved bytes");
    let hex = result["data"]
        .as_str()
        .ok_or("the reply carried no data to write")?;
    let bytes = crate::composition::node::control::protocol::unhex(hex)
        .ok_or("the reply data was malformed")?;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .map_err(|_| "the output file could not be created; it must not exist".to_string())?;
    file.write_all(&bytes)
        .and_then(|()| file.sync_all())
        .map_err(|_| "the output file could not be written".to_string())?;
    result["data"] = json!(format!("{} bytes written to the output file", bytes.len()));
    Ok(())
}

// Read a site directory into `{canonicalPath: hex}`: `index.html` is `/`, `a/b.css` is `/a/b.css`. Only regular files are read
// (symbolic links are refused), at most 32 of at most 16384 bytes each, at most four directory levels deep.
fn read_site(root: &std::path::Path) -> Result<Value, String> {
    tracing::trace!("Reading a site directory");
    let mut resources = serde_json::Map::new();
    let mut pending = vec![(root.to_path_buf(), String::new(), 0usize)];
    while let Some((dir, prefix, depth)) = pending.pop() {
        let entries =
            std::fs::read_dir(&dir).map_err(|_| "the site directory is unreadable".to_string())?;
        for entry in entries {
            let entry = entry.map_err(|_| "the site directory is unreadable".to_string())?;
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| "a site file name is not UTF-8".to_string())?;
            let kind = entry
                .file_type()
                .map_err(|_| "the site directory is unreadable".to_string())?;
            let path = format!("{prefix}/{name}");
            if kind.is_dir() && depth < 4 {
                pending.push((entry.path(), path, depth + 1));
                continue;
            }
            if !kind.is_file() {
                return Err(
                    "the site may hold only regular files and directories, no links".into(),
                );
            }
            if entry.metadata().map_or(u64::MAX, |m| m.len()) > MAXIMUM_SITE_FILE_BYTES {
                return Err("a site file is larger than 16384 bytes".into());
            }
            let bytes =
                std::fs::read(entry.path()).map_err(|_| "a site file is unreadable".to_string())?;
            let canonical = if path == "/index.html" {
                "/".to_string()
            } else {
                path
            };
            resources.insert(
                canonical,
                json!(crate::composition::node::control::protocol::hex(&bytes)),
            );
            if resources.len() > MAXIMUM_SITE_FILES {
                return Err("the site has more than 32 files".into());
            }
        }
    }
    if !resources.contains_key("/") {
        return Err("the site needs an index.html".into());
    }
    Ok(Value::Object(resources))
}

// Write a fetched page's resources under a new owner-only directory and replace them by a count in the printed reply.
// The node returns canonical paths only; each component is checked again here so nothing is written outside `root`.
#[cfg(target_os = "linux")]
fn write_site(root: &str, result: &mut Value) -> Result<(), String> {
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    tracing::trace!("Writing a fetched page");
    let resources = result["resources"]
        .as_object()
        .cloned()
        .ok_or("the reply carried no page")?;
    let root = std::path::PathBuf::from(root);
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(&root)
        .map_err(|_| "the output directory could not be created; it must not exist".to_string())?;
    for (path, data) in &resources {
        let relative = if path == "/" {
            "index.html"
        } else {
            path.trim_start_matches('/')
        };
        let parts: Vec<&str> = relative.split('/').collect();
        if parts
            .iter()
            .any(|p| p.is_empty() || *p == "." || *p == "..")
        {
            return Err("the page named an unsafe path".into());
        }
        let bytes = data
            .as_str()
            .and_then(crate::composition::node::control::protocol::unhex)
            .ok_or("the reply data was malformed")?;
        let mut file_path = root.clone();
        for part in &parts[..parts.len() - 1] {
            file_path.push(part);
            std::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(&file_path)
                .map_err(|_| "a page directory could not be created".to_string())?;
        }
        file_path.push(parts[parts.len() - 1]);
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&file_path)
            .map_err(|_| "a page file could not be created".to_string())?;
        std::io::Write::write_all(&mut file, &bytes)
            .map_err(|_| "a page file could not be written".to_string())?;
    }
    result["resources"] = json!(format!(
        "{} files written to the output directory",
        resources.len()
    ));
    Ok(())
}

// A random request identifier; resending a grant needs an explicit --request-id instead.
fn random_id() -> u64 {
    tracing::trace!("Choosing a request identifier");
    let mut bytes = [0u8; 8];
    let _ = getrandom::fill(&mut bytes);
    u64::from_le_bytes(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn words(text: &str) -> Vec<String> {
        text.split_whitespace().map(str::to_string).collect()
    }
    // Every action parses with its required options and rejects missing, unknown, duplicate and malformed options.
    #[test]
    fn parsing_validates_each_action() {
        let ok = parse(&words(
            "--node-root r store --contact c --file f --retention-seconds 5 --max-spend 9",
        ))
        .unwrap();
        assert_eq!(ok.action, "store");
        assert_eq!(ok.options["--max-spend"], "9");
        assert!(parse(&words("--node-root r status")).is_ok());
        // The wanted-Storage actions take exactly their one required option.
        assert!(parse(&words("--node-root r fulfil --contact c")).is_ok());
        assert!(parse(&words("--node-root r wanted-add --file f")).is_ok());
        assert!(parse(&words("--node-root r replica-add --file f")).is_ok());
        assert!(parse(&words("--node-root r replicas")).is_ok());
        assert!(parse(&words("--node-root r policy-show")).is_ok());
        assert!(parse(&words("--node-root r policy-explain --peer p")).is_ok());
        assert!(parse(&words("--node-root r policy-explain")).is_err());
        assert!(parse(&words("--node-root r policy-show --peer p")).is_err());
        assert!(parse(&words("--node-root r replica-add")).is_err());
        assert!(parse(&words("--node-root r replicas --file f")).is_err());
        assert!(parse(&words("--node-root r fulfil")).is_err());
        assert!(parse(&words("--node-root r wanted-add")).is_err());
        assert!(parse(&words("--node-root r wanted-add --file f --max-spend 1")).is_err());
        assert!(parse(&words("--node-root r outcomes --unknown")).is_ok());
        // Message actions take their contacts, files and spending bounds; reading needs an output file.
        assert!(parse(&words("--node-root r credential")).is_ok());
        assert!(parse(&words("--node-root r messages")).is_ok());
        assert!(parse(&words("--node-root r message-send --to a --credential c --file f --via s --retention-seconds 9 --max-spend 5")).is_ok());
        assert!(parse(&words("--node-root r message-send --to a --file f --via s --retention-seconds 9 --max-spend 5")).is_err());
        assert!(
            parse(&words(
                "--node-root r message-inbox --via s,t --max-spend 3"
            ))
            .is_ok()
        );
        assert!(
            parse(&words(
                "--node-root r message-read --message m --max-spend 3"
            ))
            .is_err()
        );
        assert!(parse(&words("--node-root r message-remove --placement p --provider q --max-spend 3 --minimum-release x")).is_err());
        assert!(parse(&words("--node-root r message-remove --placement p --provider q --max-spend 3 --minimum-release 2")).is_ok());
        // Page and feed actions; a post goes to the own feed or to hosts with their bounds, never both or half.
        assert!(
            parse(&words(
                "--node-root r page-publish --dir d --via s --retention-seconds 9 --max-spend 5"
            ))
            .is_ok()
        );
        assert!(
            parse(&words(
                "--node-root r page-get --publisher p --via s --output o --max-spend 5"
            ))
            .is_ok()
        );
        assert!(parse(&words("--node-root r feed-post --body hi --own-feed")).is_ok());
        assert!(
            parse(&words(
                "--node-root r feed-post --body hi --via s --retention-seconds 9 --max-spend 5"
            ))
            .is_ok()
        );
        assert!(parse(&words("--node-root r feed-post --body hi")).is_err());
        assert!(
            parse(&words(
                "--node-root r feed-post --body hi --own-feed --via s"
            ))
            .is_err()
        );
        assert!(
            parse(&words(
                "--node-root r feed-post --body hi --via s --max-spend 5"
            ))
            .is_err()
        );
        assert!(
            parse(&words(
                "--node-root r feed-follow --publisher p --hosts a,b"
            ))
            .is_ok()
        );
        assert!(parse(&words("--node-root r feed-read --max-spend 4")).is_ok());
        assert!(parse(&words("--node-root r feed-show")).is_ok());
        // Discovery commands need their selector, contacts and spending bound; a lookup takes exactly one target.
        for ok in [
            "--node-root r discovery",
            "--node-root r discovery-publish --via s --max-spend 3",
            "--node-root r discovery-publish --via s,t --max-spend 3 --endpoints 10.0.0.1:9 --lifetime-seconds 60",
            "--node-root r discovery-trust-publish --subject p --via s --max-spend 3",
            "--node-root r discovery-index --file f --via s --max-spend 3",
            "--node-root r discovery-resolve --identity p --via s --max-spend 1 --limit 4",
            "--node-root r discovery-locate --share h --via s --max-spend 1",
            "--node-root r discovery-trust --subject p --via s --max-spend 1",
            "--node-root r discovery-identities --via s --max-spend 2 --after p --limit 5",
            "--node-root r discovery-trust-list --via s --max-spend 2 --after-evaluator e --after-subject p --after-record h",
            "--node-root r discovery-check --placement h --via s",
            "--node-root r discovery-lookup --identity p --max-spend 9 --via s --queries 3",
            "--node-root r files",
            "--node-root r files-share --path d",
            "--node-root r files-share --path d --copy",
            "--node-root r files-share --path d --manifest-version 1",
            "--node-root r files-catalog --via s --max-spend 2 --version 1",
            "--node-root r files-withdraw --share h",
            "--node-root r files-withdraw --share h --via s --max-spend 2",
            "--node-root r files-publish --share h --via s --max-spend 2",
            "--node-root r files-catalog --via s --max-spend 2 --after h --limit 3",
            "--node-root r files-manifest --share h --via s --max-spend 2",
            "--node-root r files-download --share h --via s,t --max-spend 9 --output o --max-per-host 4",
            "--node-root r files-download --share h --locate --indexers s --max-spend 9",
        ] {
            assert!(parse(&words(ok)).is_ok(), "{ok}");
        }
        for bad in [
            "--node-root r discovery-publish --via s",
            "--node-root r discovery-resolve --identity p --via s",
            "--node-root r discovery-resolve --identity p --via s --max-spend 1 --limit x",
            "--node-root r discovery-check --placement h",
            "--node-root r discovery-lookup --max-spend 9",
            "--node-root r discovery-lookup --identity p --subject q --max-spend 9",
            "--node-root r discovery-identities --via s --max-spend 2 --subject p",
            "--node-root r files-share",
            "--node-root r files-share --path d --copy yes",
            "--node-root r files-share --path d --manifest-version two",
            "--node-root r files-withdraw --share h --via s",
            "--node-root r files-download --share h --max-spend 9",
            "--node-root r files-download --share h --via s",
            "--node-root r files-catalog --via s",
            "--node-root r files-manifest --via s --max-spend 1",
        ] {
            assert!(parse(&words(bad)).is_err(), "{bad}");
        }
        for bad in [
            "",
            "--node-root",
            "--node-root r",
            "--node-root r nope",
            "node-root r status",
            "--node-root r store --contact c --file f --retention-seconds 5",
            "--node-root r status --peer x",
            "--node-root r grant --peer p --amount -1",
            "--node-root r grant --peer p --amount 1 --amount 2",
            "--node-root r grant --peer p --amount",
            "--node-root r grant --peer p --amount 1.5",
            "--node-root r check --lease l --max-spend 1",
            "--node-root r check --lease l --max-spend 1 --expected-file f --expected-byte 00",
            "--node-root r check --lease l --max-spend 1 --expected-byte 00",
        ] {
            assert!(parse(&words(bad)).is_err(), "accepted {bad:?}");
        }
    }
    // The expected byte comes from the local file at the given offset or from explicit hex, never the node.
    #[test]
    fn expected_bytes_are_resolved_locally() {
        let dir = std::env::temp_dir().join(format!("ctl-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("original");
        std::fs::write(&file, b"abcdef").unwrap();
        let ctl = |extra: &str| {
            parse(&words(&format!(
                "--node-root r check --lease l --max-spend 1 {extra}"
            )))
            .unwrap()
        };
        let from_file = ctl(&format!("--expected-file {} --offset 2", file.display()));
        assert_eq!(expected(&from_file.options).unwrap(), (2, b'c'));
        let sampled = ctl(&format!("--expected-file {}", file.display()));
        let (offset, byte) = expected(&sampled.options).unwrap();
        assert_eq!(byte, b"abcdef"[offset as usize]);
        assert_eq!(
            expected(&ctl("--expected-byte 7a --offset 9").options).unwrap(),
            (9, 0x7a)
        );
        assert!(expected(&ctl("--expected-byte zz --offset 1").options).is_err());
        assert!(
            expected(&ctl(&format!("--expected-file {} --offset 99", file.display())).options)
                .is_err()
        );
        let request = build(&ctl(&format!(
            "--expected-file {} --offset 1",
            file.display()
        )))
        .unwrap();
        assert_eq!(request["expectedByte"], "62");
        assert_eq!(request["offset"], 1);
    }
    // Compute takes one provider, a numeric limit and bound and exactly one of --file and --source; a source file is read
    // locally as UTF-8 text, never as hex data; a check names an operation and may declare the source deterministic.
    #[test]
    fn compute_commands_build_their_requests() {
        for ok in [
            "--node-root r compute --via s --max-ms 100 --max-spend 2 --source 1+1",
            "--node-root r compute --via s --max-ms 100 --max-spend 2 --source 1 --language javascript --language-version x",
            "--node-root r compute-check --operation h",
            "--node-root r compute-check --operation h --deterministic",
        ] {
            assert!(parse(&words(ok)).is_ok(), "{ok}");
        }
        for bad in [
            "--node-root r compute --via s --max-ms 100 --max-spend 2",
            "--node-root r compute --via s --max-ms 100 --max-spend 2 --source 1 --file f",
            "--node-root r compute --via s --max-ms ten --max-spend 2 --source 1",
            "--node-root r compute --max-ms 100 --max-spend 2 --source 1",
            "--node-root r compute-check",
            "--node-root r compute-check --operation h --deterministic yes",
        ] {
            assert!(parse(&words(bad)).is_err(), "{bad}");
        }
        let text = build(
            &parse(&words(
                "--node-root r compute --via s --max-ms 100 --max-spend 2 --source 6*7",
            ))
            .unwrap(),
        )
        .unwrap();
        assert_eq!(
            (
                &text["source"],
                &text["maxMilliseconds"],
                &text["maximum"],
                &text["via"]
            ),
            (&json!("6*7"), &json!(100), &json!(2), &json!("s"))
        );
        assert!(text.get("data").is_none());
        let file = std::env::temp_dir().join(format!("ctl-source-{}", std::process::id()));
        std::fs::write(&file, "\"é\".length\n").unwrap();
        let from_file = build(
            &parse(&words(&format!(
                "--node-root r compute --via s --max-ms 1 --max-spend 1 --file {}",
                file.display()
            )))
            .unwrap(),
        )
        .unwrap();
        assert_eq!(from_file["source"], "\"é\".length\n");
        std::fs::write(&file, [0xff, 0xfe]).unwrap();
        let invalid = parse(&words(&format!(
            "--node-root r compute --via s --max-ms 1 --max-spend 1 --file {}",
            file.display()
        )))
        .unwrap();
        assert!(build(&invalid).is_err());
        let _ = std::fs::remove_file(&file);
        let check = build(
            &parse(&words(
                "--node-root r compute-check --operation h --deterministic",
            ))
            .unwrap(),
        )
        .unwrap();
        assert_eq!(
            (&check["operation"], &check["deterministic"]),
            (&json!("h"), &json!(true))
        );
    }
    // Retrieved bytes are written only to a new file and replaced by a count in the printed reply.
    #[test]
    fn output_files_are_new_and_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let path = std::env::temp_dir().join(format!("ctl-out-{}", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut reply = json!({"data": "616263"});
        write_output(path.to_str().unwrap(), &mut reply).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"abc");
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert!(reply["data"].as_str().unwrap().starts_with("3 bytes"));
        assert!(write_output(path.to_str().unwrap(), &mut json!({"data": "00"})).is_err());
        assert!(write_output("/nonexistent/x", &mut json!({"data": "00"})).is_err());
        assert!(write_output(path.to_str().unwrap(), &mut json!({})).is_err());
    }
}
