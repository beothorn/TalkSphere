//! Public File Sharing commands: share and withdraw local files, publish share records to Discovery, list catalogs, fetch
//! manifests, download from several hosts and extract the result.
//!
//! Callers: the control dispatch. `files-share` reads a local path the operator names, on this machine, and never follows
//! links. Every paid step is bounded by the exact price this node computes (a manifest by the longest one it accepts) and by
//! the command's `maximum`; a download also by an optional bound per host. An unknown outcome is journaled and never retried.
//! Downloaded bytes are verified before they are stored, extraction never overwrites, and nothing downloaded is executed.
//! Dependencies: the File Sharing module, the Discovery lookup for `--locate` and the node's peer exchange.
use super::{Handler, discovery::fixed, hex, now, peer::SHARE_UNAVAILABLE};
use crate::{
    composition::node::{
        control::protocol::{Code, ControlError, Request},
        families::config::Family,
    },
    modules::{
        discovery::{
            codec::{Body, Record, ShareId},
            lookup::Target,
        },
        file_sharing::{
            self,
            download::{
                extract,
                fetch::{self, Bounds, Dropped, Hosts},
            },
            host::{Engine, store::Source},
            manifest::{Manifest, PieceSize, build},
            profile,
            request::Request as Query,
            response::Response,
            terms::{TREE_VERSION, Terms, VERSION},
            wire::Remote,
        },
        identity::{api::Contact, api::IdentityId, text},
    },
};
use serde_json::{Value, json};
use std::{path::Path, sync::Arc, time::Instant};

/// Default page size of a catalog.
const DEFAULT_PAGE: u32 = 32;

impl Handler {
    /// Run one File Sharing command and journal how it ended.
    pub(super) fn files_operation(&self, request: &Request) -> Result<Value, ControlError> {
        tracing::trace!("Running a File Sharing command");
        let start = Instant::now();
        self.begin(request);
        let result = match request.op.as_str() {
            "files-share" => self.files_share(request),
            "files-withdraw" => self.files_withdraw(request, start),
            "files-publish" => self.files_publish(request, start),
            "files-catalog" => self.files_catalog(request, start),
            "files-manifest" => self.files_manifest(request, start),
            "files-download" => self.files_download(request, start),
            _ => Ok(self.files_show()),
        };
        self.note(request, None, &result);
        result
    }

    // The host engine, refused on a node that hosts nothing.
    fn host(&self) -> Result<Arc<Engine>, ControlError> {
        self.owners.files.engine.clone().ok_or_else(|| {
            ControlError::new(
                Code::Unsupported,
                "this node has no files section in node.json and hosts no shares",
            )
        })
    }

    // Build a manifest from a local path and import it into the host store.
    fn files_share(&self, request: &Request) -> Result<Value, ControlError> {
        let engine = self.host()?;
        let path = request.text("path")?;
        let piece = PieceSize::new(profile::PIECE_SIZE).map_err(files_error)?;
        let limits = crate::modules::file_sharing::manifest::Limits {
            bytes: engine.terms().maximum_manifest_bytes,
            files: engine.terms().maximum_files,
        };
        let root = Path::new(path);
        // Version 2 by default: its manifest does not grow with the files. `--manifest-version 1` builds a share that
        // version 1 downloaders can fetch.
        let version = match request.optional_u64("manifestVersion")? {
            None | Some(2) => crate::modules::file_sharing::manifest::codec::TREE_VERSION,
            Some(1) => crate::modules::file_sharing::manifest::codec::FORMAT_VERSION,
            Some(_) => {
                return Err(ControlError::new(
                    Code::Invalid,
                    "manifest version must be 1 or 2",
                ));
            }
        };
        let built = build::build_version(root, piece, limits, version).map_err(files_error)?;
        // In place by default: the host reads the files where they are. A copy suits removable or changing sources.
        let copy = request.params.get("copy").is_some();
        let id = if copy {
            engine
                .store()
                .import(&built.manifest, |index| {
                    built.tree.open(&built.manifest.files()[index].path)
                })
                .map_err(files_error)?
        } else {
            let single = std::fs::symlink_metadata(root).is_ok_and(|m| m.is_file());
            let sources = built
                .manifest
                .files()
                .iter()
                .zip(&built.stamps)
                .map(|(record, stamp)| Source {
                    path: if single {
                        root.to_path_buf()
                    } else {
                        record
                            .path
                            .components()
                            .iter()
                            .fold(root.to_path_buf(), |p, c| p.join(c))
                    },
                    stamp: *stamp,
                })
                .collect();
            engine
                .store()
                .import_in_place(&built.manifest, sources, &built.piece_hashes)
                .map_err(files_error)?
        };
        Ok(json!({
            "share": hex(&id.0), "manifestBytes": built.manifest.bytes().len(),
            "files": file_list(&built.manifest), "inPlace": !copy,
            "manifestVersion": built.manifest.version(),
        }))
    }

    // Stop hosting a share and optionally publish the newer negative record to indexers.
    fn files_withdraw(&self, request: &Request, start: Instant) -> Result<Value, ControlError> {
        let engine = self.host()?;
        let share = ShareId(fixed(request, "share")?);
        let (removed, negative) = engine.withdraw(share).map_err(files_error)?;
        let announced = match (request.optional_text("via")?, negative) {
            (Some(_), Some(bytes)) => {
                let record = decode_record(&bytes)?;
                self.index_everywhere(request, &record, start)?
            }
            _ => Vec::new(),
        };
        Ok(json!({"share": hex(&share.0), "removed": removed, "hosts": announced}))
    }

    // Index this host's current positive record of a share at Discovery indexers.
    fn files_publish(&self, request: &Request, start: Instant) -> Result<Value, ControlError> {
        let engine = self.host()?;
        let share = ShareId(fixed(request, "share")?);
        let record = decode_record(&engine.record(share).map_err(files_error)?)?;
        if let Some(indexer) = &self.owners.discovery.indexer {
            indexer.remember(record.clone());
        }
        let hosts = self.index_everywhere(request, &record, start)?;
        Ok(json!({"share": hex(&share.0), "sequence": record.claim().sequence, "hosts": hosts}))
    }

    // One paid, locally checked catalog page at one host.
    fn files_catalog(&self, request: &Request, start: Instant) -> Result<Value, ControlError> {
        let host = one(self.contacts(request, "via")?)?;
        // Each version's offering lists its own shares; `--version 1` asks the version 1 offering.
        let version = match request.optional_u64("version")? {
            None | Some(2) => TREE_VERSION,
            Some(1) => VERSION,
            Some(_) => return Err(ControlError::new(Code::Invalid, "version must be 1 or 2")),
        };
        let remote = self.files_remote_version(&host, version, start)?;
        let limit = request
            .optional_u64("limit")?
            .map_or(Ok(DEFAULT_PAGE), u32::try_from)
            .map_err(|_| ControlError::new(Code::Invalid, "limit is too large"))?
            .min(remote.terms().maximum_catalog_results);
        let after = match request.optional_text("after")? {
            Some(_) => Some(ShareId(fixed(request, "after")?)),
            None => None,
        };
        let query = Query::Catalog { after, limit };
        let (response, price) =
            self.files_call(&host, &remote, &query, None, request.u64("maximum")?, start)?;
        let Response::Catalog { records, more, .. } = response else {
            return Err(refused("the host returned another operation"));
        };
        let shares: Vec<Value> = records
            .iter()
            .filter_map(|bytes| Record::decode(bytes, 1).ok())
            .filter_map(|record| match record.claim().body {
                Body::Share { share_id, .. } => Some(json!({
                    "share": hex(&share_id.0), "expiresAt": record.claim().expires_at,
                })),
                _ => None,
            })
            .collect();
        Ok(
            json!({"host": text::format(host.expected_id), "shares": shares, "more": more, "price": price}),
        )
    }

    // Fetch, check and keep the manifest of a share from one host.
    fn files_manifest(&self, request: &Request, start: Instant) -> Result<Value, ControlError> {
        let host = one(self.contacts(request, "via")?)?;
        let share = ShareId(fixed(request, "share")?);
        let pieces = &self.owners.client.files;
        // A share ID does not say its version: ask the version 2 offering first, then version 1 after an uncharged
        // share_unavailable or when the host has no version 2 offering (CR2SE section 23.1).
        let mut outcome = Err(refused("the host offers no File Sharing"));
        for version in [TREE_VERSION, VERSION] {
            let Ok(remote) = self.files_remote_version(&host, version, start) else {
                continue;
            };
            let query = Query::Manifest {
                share_id: share,
                maximum_manifest_bytes: pieces
                    .manifest_limits()
                    .bytes
                    .min(remote.terms().maximum_manifest_bytes),
            };
            outcome = self.files_call(&host, &remote, &query, None, request.u64("maximum")?, start);
            match &outcome {
                Err(error) if error.message == SHARE_UNAVAILABLE => continue,
                _ => break,
            }
        }
        let (response, price) = outcome?;
        let Response::Manifest { manifest, .. } = response else {
            return Err(refused("the host returned another operation"));
        };
        let manifest =
            Manifest::decode(&manifest, pieces.manifest_limits()).map_err(files_error)?;
        pieces.begin(&manifest).map_err(files_error)?;
        Ok(json!({
            "share": hex(&share.0), "price": price, "pieceSize": manifest.piece_size().bytes(),
            "files": file_list(&manifest),
        }))
    }

    // Download a share from the given hosts and any located ones, then extract it when an output directory is named.
    fn files_download(&self, request: &Request, start: Instant) -> Result<Value, ControlError> {
        let share = ShareId(fixed(request, "share")?);
        let maximum = request.u64("maximum")?;
        let per_host = request.optional_u64("maximumPerHost")?.unwrap_or(maximum);
        let mut contacts = match request.optional_text("via")? {
            Some(_) => self.contacts(request, "via")?,
            None => Vec::new(),
        };
        let mut located_spent = 0;
        if request.params.get("locate").is_some() {
            let (found, spent) = self.locate_hosts(request, share, maximum, start)?;
            located_spent = spent;
            for contact in found {
                if !contacts
                    .iter()
                    .any(|c| c.expected_id == contact.expected_id)
                {
                    contacts.push(contact);
                }
            }
        }
        if contacts.is_empty() {
            return Err(refused(
                "no host is known for this share; give --via or --locate",
            ));
        }
        // One download per share at a time: a second command (for example after the first one's terminal was closed while
        // the node kept downloading) would pay twice for the same pieces.
        let _running = Running::start(&self.downloading, share).ok_or_else(|| {
            refused("this share is already being downloaded; node-ctl files shows its progress")
        })?;
        let pieces = self.owners.client.files.clone();
        let mut hosts = NodeHosts {
            handler: self,
            request,
            contacts: contacts.clone(),
            remotes: contacts.iter().map(|_| [None, None]).collect(),
        };
        let bounds = Bounds {
            per_host,
            total: maximum.saturating_sub(located_spent),
        };
        let report = fetch::download(share, &pieces, &mut hosts, bounds).map_err(files_error)?;
        let extracted = match (report.complete, request.optional_text("output")?) {
            (true, Some(directory)) => {
                let written = extract::extract(&pieces, share, Path::new(directory))
                    .map_err(|stopped| files_error(stopped.error))?;
                Some(written.len())
            }
            _ => None,
        };
        Ok(json!({
            "share": hex(&share.0), "complete": report.complete, "storedPieces": report.stored,
            "missingPieces": report.missing, "uncertainPieces": report.uncertain.len(),
            "extractedFiles": extracted,
            "spent": report.spent.iter().sum::<u64>() + located_spent, "locateSpent": located_spent,
            "hosts": contacts.iter().enumerate().map(|(index, c)| json!({
                "host": text::format(c.expected_id), "spent": report.spent.get(index).copied().unwrap_or(0),
                "dropped": report.dropped.iter().find(|(i, _)| *i == index).map(|(_, reason)| dropped_name(*reason)),
            })).collect::<Vec<_>>(),
        }))
    }

    // Find hosts of a share with a bounded Discovery lookup, resolving each host's address separately.
    fn locate_hosts(
        &self,
        request: &Request,
        share: ShareId,
        maximum: u64,
        start: Instant,
    ) -> Result<(Vec<Contact>, u64), ControlError> {
        let (outcome, learned) =
            self.run_lookup(request, "indexers", Target::Share(share), maximum, start)?;
        let mut spent = outcome.spent;
        let hosts: Vec<IdentityId> = outcome
            .records
            .iter()
            .filter(|r| {
                matches!(r.claim().body, Body::Share { share_id, available: true } if share_id == share)
            })
            .map(Record::signer)
            .collect();
        self.learn_records(&outcome.records, &learned);
        let mut found = Vec::new();
        for host in hosts.into_iter().filter(|h| *h != self.owners.local) {
            let remaining = maximum.saturating_sub(spent);
            if remaining == 0 {
                break;
            }
            let (outcome, learned) = self.run_lookup(
                request,
                "indexers",
                Target::Identity(host),
                remaining,
                start,
            )?;
            spent = spent.saturating_add(outcome.spent);
            self.learn_records(&outcome.records, &learned);
            let endpoint = outcome.records.iter().find_map(|r| match &r.claim().body {
                Body::Address(endpoints) if r.signer() == host => endpoints
                    .iter()
                    .find_map(crate::modules::discovery::codec::Endpoint::socket),
                _ => None,
            });
            found.push(Contact {
                expected_id: host,
                endpoint,
            });
        }
        Ok((found, spent))
    }

    // The local state: hosted shares and downloads.
    fn files_show(&self) -> Value {
        let hosted = self.owners.files.engine.as_ref().map(|engine| {
            engine
                .store()
                .shares()
                .into_iter()
                .filter_map(|id| engine.store().manifest(id))
                .map(|m| json!({"share": hex(&m.id().0), "files": m.files().len(), "manifestBytes": m.bytes().len()}))
                .collect::<Vec<_>>()
        });
        let pieces = &self.owners.client.files;
        let downloads: Vec<Value> = pieces
            .shares()
            .into_iter()
            .map(|id| {
                let progress = pieces.progress(id).ok();
                json!({
                    "share": hex(&id.0),
                    "missingPieces": pieces.missing_count(id).ok(),
                    "storedPieces": progress.map(|p| p.stored_pieces),
                    "totalPieces": progress.map(|p| p.total_pieces),
                    "storedBytes": progress.map(|p| p.stored_bytes),
                    "totalBytes": progress.map(|p| p.total_bytes),
                    "active": self.downloading.lock().is_ok_and(|d| d.contains(&id.0)),
                })
            })
            .collect();
        json!({"hosted": hosted, "downloads": downloads, "at": now()})
    }

    /// The File Sharing remote of one host's offering of service `version`.
    fn files_remote_version(
        &self,
        contact: &Contact,
        version: u32,
        start: Instant,
    ) -> Result<Remote, ControlError> {
        self.files_remote_with(contact, version, false, start)
    }

    /// Like [`Handler::files_remote_version`], reading the host's Board again when `fresh`.
    fn files_remote_with(
        &self,
        contact: &Contact,
        version: u32,
        fresh: bool,
        start: Instant,
    ) -> Result<Remote, ControlError> {
        let offering = if version == TREE_VERSION {
            Family::Files.tree_offering_id().unwrap_or_default()
        } else {
            Family::Files.offering_id()
        };
        let (selection, cache) =
            self.offering_selection(contact, Family::Files, offering, version, fresh, start)?;
        let terms = Terms::parse(selection.offering(), contact.expected_id)
            .map_err(|_| refused("the host's File Sharing terms are not usable"))?;
        Ok(Remote::new(terms, selection, cache))
    }

    // Run one paid File Sharing request, bounded by `maximum`, and return the checked result with the price charged.
    fn files_call(
        &self,
        host: &Contact,
        remote: &Remote,
        query: &Query,
        manifest: Option<&Manifest>,
        maximum: u64,
        start: Instant,
    ) -> Result<(Response, u64), ControlError> {
        let (plan, bound) = remote
            .invoke(query, manifest, maximum)
            .map_err(files_error)?;
        let (output, charged, _) = self.paid(host, plan, bound, maximum, start)?;
        let response = Response::parse(&output).map_err(files_error)?;
        Ok((response, charged))
    }
}

// The hosts of a download: each reached through its contact, its terms read once.
struct NodeHosts<'a> {
    handler: &'a Handler,
    request: &'a Request,
    contacts: Vec<Contact>,
    /// Each host's remote per service version (index 0 for version 1, 1 for version 2) with when it was read.
    remotes: Vec<[Option<(Remote, Instant)>; 2]>,
}

/// How long a download keeps a host's offering before reading it again: well within the 300-second Board cache lifetime,
/// after which every request would be refused locally as no longer current.
const REMOTE_REFRESH: std::time::Duration = std::time::Duration::from_secs(120);

impl NodeHosts<'_> {
    // The remote of a host's offering of `version`, connecting and reading the offering on first use.
    fn remote(&mut self, host: usize, version: u32) -> Result<&Remote, file_sharing::Error> {
        let slot = usize::from(version == TREE_VERSION);
        let stale = self.remotes[host][slot]
            .as_ref()
            .is_some_and(|(_, read)| read.elapsed() >= REMOTE_REFRESH);
        if self.remotes[host][slot].is_none() || stale {
            let contact = self.contacts[host];
            let remote = self
                .handler
                .files_remote_with(&contact, version, stale, Instant::now())
                .map_err(|_| file_sharing::Error::Unavailable)?;
            self.remotes[host][slot] = Some((remote, Instant::now()));
        }
        self.remotes[host][slot]
            .as_ref()
            .map(|(remote, _)| remote)
            .ok_or(file_sharing::Error::Unavailable)
    }

    // Run one request at a host through the offering of `version`. A version 2 manifest request that the host answers with
    // share_unavailable is a probe for the share's version, not a host failure, so it is not recorded as one.
    fn call(
        &mut self,
        host: usize,
        version: u32,
        query: &Query,
        manifest: Option<&Manifest>,
        bound: u64,
    ) -> Result<(Response, u64), file_sharing::Error> {
        let probe = version == TREE_VERSION && manifest.is_none();
        let contact = self.contacts[host];
        let (handler, request) = (self.handler, self.request);
        let remote = self.remote(host, version)?;
        // Each paid request has the control request time to finish, so a download of any size is not cut off by a deadline
        // counted from the command's start.
        handler
            .files_call(&contact, remote, query, manifest, bound, Instant::now())
            .map_err(|error| {
                let unknown = error.code == Code::UnknownOutcome;
                let unavailable = error.message == SHARE_UNAVAILABLE;
                if !(probe && unavailable) {
                    handler.target_failure(request, "host", &contact, error);
                }
                match (unknown, unavailable) {
                    (true, _) => file_sharing::Error::Unknown,
                    (_, true) => file_sharing::Error::ShareUnavailable,
                    _ => file_sharing::Error::NotAvailable,
                }
            })
    }
}

impl Hosts for NodeHosts<'_> {
    fn count(&self) -> usize {
        self.contacts.len()
    }
    fn id(&self, host: usize) -> IdentityId {
        self.contacts[host].expected_id
    }
    // Terms of the version 2 offering when the host has one, else version 1; the two share every price and bound.
    fn terms(&mut self, host: usize) -> Result<Terms, file_sharing::Error> {
        if let Ok(remote) = self.remote(host, TREE_VERSION) {
            return Ok(*remote.terms());
        }
        self.remote(host, VERSION).map(|r| *r.terms())
    }
    // A download goes to the offering of its manifest's version. A manifest request, made before the version is known,
    // asks version 2 first and version 1 after an uncharged share_unavailable or without a version 2 offering.
    fn fetch(
        &mut self,
        host: usize,
        query: &Query,
        manifest: Option<&Manifest>,
        bound: u64,
    ) -> Result<(Response, u64), file_sharing::Error> {
        if let Some(manifest) = manifest {
            return self.call(
                host,
                u32::from(manifest.version()),
                query,
                Some(manifest),
                bound,
            );
        }
        match self.call(host, TREE_VERSION, query, None, bound) {
            Err(file_sharing::Error::ShareUnavailable | file_sharing::Error::Unavailable) => {
                self.call(host, VERSION, query, None, bound)
            }
            other => other,
        }
    }
}

// A share marked as being downloaded until dropped, also when the command fails.
struct Running<'a> {
    set: &'a std::sync::Mutex<std::collections::BTreeSet<[u8; 32]>>,
    share: [u8; 32],
}

impl<'a> Running<'a> {
    // Mark `share`, or `None` when it is already being downloaded.
    fn start(
        set: &'a std::sync::Mutex<std::collections::BTreeSet<[u8; 32]>>,
        share: ShareId,
    ) -> Option<Self> {
        let mut shares = set.lock().unwrap_or_else(|p| p.into_inner());
        shares.insert(share.0).then_some(Self {
            set,
            share: share.0,
        })
    }
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        self.set
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(&self.share);
    }
}

// The single contact of a one-host command.
fn one(mut contacts: Vec<Contact>) -> Result<Contact, ControlError> {
    if contacts.len() != 1 {
        return Err(ControlError::new(
            Code::Invalid,
            "give exactly one host contact",
        ));
    }
    Ok(contacts.remove(0))
}

// A refusal with a fixed message.
fn refused(message: &str) -> ControlError {
    ControlError::new(Code::Refused, message)
}

// Decode a record this node signed.
fn decode_record(bytes: &[u8]) -> Result<Record, ControlError> {
    Record::decode(bytes, 1).map_err(|_| refused("the share record could not be read"))
}

// The files of a manifest: path components and size.
fn file_list(manifest: &Manifest) -> Vec<Value> {
    manifest
        .files()
        .iter()
        .map(|f| json!({"path": f.path.components(), "bytes": f.size}))
        .collect()
}

// The reason a host was dropped, as text.
fn dropped_name(reason: Dropped) -> &'static str {
    match reason {
        Dropped::Unreachable => "unreachable",
        Dropped::Unavailable => "share_unavailable",
        Dropped::Refused => "refused",
        Dropped::Failed => "check_failed",
        Dropped::Uncertain => "unknown_outcome",
        Dropped::Bound => "spending_bound",
    }
}

// A File Sharing failure as a control error that names no value.
fn files_error(error: file_sharing::Error) -> ControlError {
    use file_sharing::Error as E;
    match error {
        E::Limit => ControlError::new(Code::Limit, "a File Sharing limit was exceeded"),
        E::Invalid => ControlError::new(Code::Invalid, "the files, share or reply are not valid"),
        E::ShareUnavailable => ControlError::new(Code::Refused, SHARE_UNAVAILABLE),
        E::Conflict => ControlError::new(Code::Refused, "a name already exists or conflicts"),
        E::Storage => {
            ControlError::new(Code::Unavailable, "a File Sharing store could not be used")
        }
        E::Unknown => ControlError::new(Code::UnknownOutcome, "the outcome is unknown"),
        _ => ControlError::new(Code::Refused, "the File Sharing operation was refused"),
    }
}
