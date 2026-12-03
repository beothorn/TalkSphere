//! Node backup and restore: carrying a node's identity and recovery catalog to replacement hardware.
//!
//! Callers: the `node-backup` and `node-restore` commands. A backup is a new owner-only directory holding:
//!
//! - `identity/`: the protected identity keys, written through Identity's own backup capability;
//! - `replica.key`: the data key that seals hosted items kept at replicas, when the node has one;
//! - `catalog.json`: the lease catalog (provider IDs, contacts, lease IDs, hashes, expiries, encryption formats);
//! - `balances.json`: the credits this node owns from every issuer it knows, and its trust in each peer (the Ledger's
//!   known peers plus every cataloged provider);
//! - `node.json`: the node's configuration.
//!
//! The backup holds private keys and is not encrypted: anyone who can read it can act as the node. It contains no stored
//! object data and no copy of Storage, Services or Ledger state. A restore creates a new node root with the same identity,
//! a fresh Ledger holding the backed-up owned balances, and the catalog, so the node can find, retrieve and decrypt its
//! objects from any provider that still holds them (CR2SE PoC end-to-end story, AT-E03). Both commands need the node to
//! be stopped: its identity store is locked while it runs.
use super::{
    catalog::{ENVELOPE_FORMAT, FileCatalog},
    config::NodeConfig,
    init::{prepare_root, write_private},
    layout::Layout,
    owners,
};
use crate::modules::{
    cryptography::random::SystemEntropy,
    identity::{
        api::{IdentityId, IdentityProvider},
        authority::Backup,
        config::Limits,
        provider::Identity,
        storage::FileStore,
        text,
    },
    ledger,
};
use serde_json::{Map, Value, json};
use std::{
    os::unix::fs::DirBuilderExt,
    path::Path,
    time::{Duration, Instant},
};

/// Back up the stopped node at `root` into the new directory `output`, returning the node's identity.
/// # Errors
/// A message when `output` exists, the node is running or unreadable, or a part cannot be written; a partly written
/// backup is removed.
pub fn backup(root: &Path, output: &Path) -> Result<IdentityId, String> {
    tracing::trace!("Backing up a node's identity and recovery catalog");
    let layout = Layout::new(root);
    if !layout.public_id().exists() {
        return Err("the node root does not exist".into());
    }
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(output)
        .map_err(|_| "the backup directory must be new and creatable".to_string())?;
    let result = write_backup(&layout, output);
    if result.is_err() {
        let _ = std::fs::remove_dir_all(output);
    }
    result
}

// Write every part of a backup into the new `output`.
fn write_backup(layout: &Layout, output: &Path) -> Result<IdentityId, String> {
    let (store, admin) = FileStore::open(&layout.identity(), limits()?).map_err(|_| {
        "the node identity is in use or unreadable; stop the node first".to_string()
    })?;
    let mut provider =
        Identity::new(store, SystemEntropy, limits()?, 1).map_err(|e| e.to_string())?;
    let (handle, public) = provider
        .load(&admin)
        .map_err(|_| "the node identity could not be loaded".to_string())?;
    let local = public.identity.id();
    let capability = provider
        .grant::<Backup>(&admin, &handle, 4096)
        .map_err(|e| e.to_string())?;
    let (mut destination, destination_admin) =
        FileStore::open(&output.join("identity"), limits()?).map_err(|e| e.to_string())?;
    provider
        .backup(&handle, &capability, &mut destination, &destination_admin)
        .map_err(|_| "the identity keys could not be backed up".to_string())?;
    drop(destination);
    drop(handle);
    drop(provider);
    if layout.replica_key().exists() {
        let key = std::fs::read(layout.replica_key())
            .map_err(|_| "the replica key is unreadable".to_string())?;
        write_private(&output.join("replica.key"), &key)?;
    }
    let config =
        std::fs::read(layout.config()).map_err(|_| "node.json is unreadable".to_string())?;
    write_private(&output.join("node.json"), &config)?;
    let catalog = std::fs::read(layout.catalog()).unwrap_or_default();
    if !catalog.is_empty() {
        write_private(&output.join("catalog.json"), &catalog)?;
    }
    let balances = owned_balances(layout, local)?;
    write_private(
        &output.join("balances.json"),
        balances.to_string().as_bytes(),
    )?;
    Ok(local)
}

// The credits the stopped node owns at each provider in its catalog, read from its Ledger.
fn owned_balances(layout: &Layout, local: IdentityId) -> Result<Value, String> {
    let config =
        NodeConfig::parse(&std::fs::read(layout.config()).map_err(|_| "node.json is unreadable")?)
            .map_err(|e| e.to_string())?;
    let authority = super::authority::load(&layout.identity())?;
    let owners = owners::open(layout, config, authority, false)?;
    let grant = owners
        .ledger_authority
        .grant(local, ledger::authority::Action::Read, 16_777_216)
        .map_err(|_| "the Ledger could not be read".to_string())?;
    let context = ledger_context(&grant);
    // Every peer the Ledger knows, plus every cataloged provider: credits earned from an issuer that holds no lease must
    // survive a lost device too, and so must the trust the operator set.
    let mut peers = owners
        .account
        .known_peers(&context)
        .map_err(|_| "the Ledger could not be read".to_string())?;
    peers.extend(
        owners
            .catalog
            .list()
            .iter()
            .map(|entry| entry.lease.provider),
    );
    peers.sort_by_key(|peer| peer.0);
    peers.dedup();
    let mut balances = Map::new();
    let mut trust = Map::new();
    for peer in peers {
        let Ok(view) = owners.account.view(&context, peer) else {
            continue;
        };
        balances.insert(text::format(peer), view.owned.to_string().into());
        if view.trust.millionths() != 0 {
            trust.insert(text::format(peer), view.trust.millionths().into());
        }
    }
    Ok(json!({"version": 1, "owner": text::format(local), "owned": balances, "trust": trust}))
}

/// Restore the backup at `backup` into the new node root `root`, with `config` replacing the backed-up `node.json`
/// when given; returns the restored identity.
/// # Errors
/// A message when `root` is not new and empty, the backup is incomplete or damaged, its catalog or balances belong to
/// another identity, or the configuration is invalid; nothing usable is left in `root` then.
pub fn restore(backup: &Path, root: &Path, config: Option<&[u8]>) -> Result<IdentityId, String> {
    tracing::trace!("Restoring a node from its backup");
    let config_bytes = match config {
        Some(bytes) => bytes.to_vec(),
        None => std::fs::read(backup.join("node.json"))
            .map_err(|_| "the backup has no node.json".to_string())?,
    };
    let config = NodeConfig::parse(&config_bytes).map_err(|e| e.to_string())?;
    let balances: Value = serde_json::from_slice(
        &std::fs::read(backup.join("balances.json"))
            .map_err(|_| "the backup has no balances.json".to_string())?,
    )
    .map_err(|_| "the backup's balances are damaged".to_string())?;
    prepare_root(root)?;
    let layout = Layout::new(root);
    let result = restore_into(&layout, backup, &config, &balances);
    if result.is_err() {
        // Leave nothing that looks like a usable node: a half-restored root must not be started.
        let _ = std::fs::remove_file(layout.public_id());
    }
    result
}

// Restore every part into the prepared `layout`.
fn restore_into(
    layout: &Layout,
    backup: &Path,
    config: &NodeConfig,
    balances: &Value,
) -> Result<IdentityId, String> {
    let (source, source_admin) = FileStore::open(&backup.join("identity"), limits()?)
        .map_err(|_| "the backup's identity is missing or damaged".to_string())?;
    let mut probe =
        Identity::new(source, SystemEntropy, limits()?, 1).map_err(|e| e.to_string())?;
    let (_, public) = probe
        .load(&source_admin)
        .map_err(|_| "the backup's identity is damaged".to_string())?;
    let local = public.identity.id();
    drop(probe);
    if balances["owner"] != text::format(local).as_str() {
        return Err("the backup's balances belong to another identity".into());
    }
    let catalog = match std::fs::read(backup.join("catalog.json")) {
        Ok(_) => Some(
            FileCatalog::open(&backup.join("catalog.json"), local).map_err(|_| {
                "the backup's catalog is damaged or belongs to another identity".to_string()
            })?,
        ),
        Err(_) => None,
    };
    let (source, source_admin) =
        FileStore::open(&backup.join("identity"), limits()?).map_err(|e| e.to_string())?;
    let (store, admin) =
        FileStore::open(&layout.identity(), limits()?).map_err(|e| e.to_string())?;
    let mut provider =
        Identity::new(store, SystemEntropy, limits()?, 1).map_err(|e| e.to_string())?;
    let import = provider
        .grant_import(&admin, local, 4096)
        .map_err(|e| e.to_string())?;
    provider
        .restore(&admin, &import, local, &source, &source_admin)
        .map_err(|_| "the identity could not be restored".to_string())?;
    drop(provider);
    if let Ok(key) = std::fs::read(backup.join("replica.key")) {
        write_private(&layout.replica_key(), &key)?;
    }
    write_private(
        &layout.config(),
        &serde_json::to_vec_pretty(&config.to_json())
            .map_err(|_| "configuration could not be encoded")?,
    )?;
    let authority = super::authority::load(&layout.identity())?;
    let owners = owners::open(layout, config.clone(), authority, true)?;
    let admin = owners
        .ledger_authority
        .grant(local, ledger::authority::Action::Administer, 16_777_216)
        .map_err(|_| "the Ledger could not be prepared".to_string())?;
    for (issuer, owned) in balances["owned"].as_object().into_iter().flatten() {
        let issuer =
            text::parse(issuer).map_err(|_| "the backup's balances are damaged".to_string())?;
        let owned: u64 = owned
            .as_str()
            .and_then(|n| n.parse().ok())
            .ok_or("the backup's balances are damaged")?;
        owners
            .account
            .set_owned(&ledger_context(&admin), issuer, owned)
            .map_err(|_| "an owned balance could not be restored".to_string())?;
    }
    // Trust is optional so backups written before it was kept still restore.
    for (peer, millionths) in balances["trust"].as_object().into_iter().flatten() {
        let peer =
            text::parse(peer).map_err(|_| "the backup's balances are damaged".to_string())?;
        let trust = millionths
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .and_then(|n| ledger::accounting::Trust::new(n).ok())
            .ok_or("the backup's balances are damaged")?;
        owners
            .account
            .set_trust(&ledger_context(&admin), peer, trust)
            .map_err(|_| "a trust setting could not be restored".to_string())?;
    }
    for entry in catalog.iter().flat_map(FileCatalog::list) {
        owners
            .catalog
            .put(&entry.lease, &entry.contact)
            .map_err(|_| "the catalog could not be restored")?;
        if entry.encryption.as_deref() == Some(ENVELOPE_FORMAT) {
            owners
                .catalog
                .mark_encryption(entry.lease.provider, entry.lease.id, ENVELOPE_FORMAT)
                .map_err(|_| "the catalog could not be restored")?;
        }
    }
    drop(owners);
    // The public ID is written last, so a root without it was never completely restored.
    write_private(&layout.public_id(), text::format(local).as_bytes())?;
    tracing::info!("Node restored from its backup");
    Ok(local)
}

// The identity limits `node-init` uses.
fn limits() -> Result<Limits, String> {
    Limits::new(1024, 64, 65548, 65536, 65536).map_err(|e| e.to_string())
}

// A Ledger context under `grant` with a short deadline.
fn ledger_context(grant: &ledger::authority::Grant) -> ledger::contract::Context<'_> {
    ledger::contract::Context {
        version: 1,
        grant,
        deadline: Instant::now() + Duration::from_secs(30),
        cancelled: false,
    }
}
