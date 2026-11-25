//! Authenticated paid feeds across five nodes with independent durable owners, showing both delivery modes side by side: a publisher that never accepts a
//! connection (like a phone behind NAT) whose signed posts are stored at two hosts, a publisher that serves its own feed directly for a fixed price per page, and
//! a reader that merges both. Every node has its own protected identity store, Services, Ledger and Board files; hosts own placements and journals and the direct
//! publisher owns a durable feed. Keys never leave Identity: signatures and the decryption of a restricted post use the same protected identity that
//! authenticates the TCP connection.
//!
//! Process model (deliberate): all five nodes run in ONE OS process, each driven by its own reactor over real loopback TCP, with separate identity files,
//! stores and listeners. Nothing is shared between nodes except the process address space and the readiness signal, and every byte between them crosses an
//! authenticated socket. The hosted publisher only dials out. The limit is that this exercise cannot show a node process crashing or restarting; that is covered by
//! `public_feeds::service::crash_tests` (the direct service) and `hosted_publications::service::crash_tests` (hosting). A host "going away" is simulated by the
//! reader not asking it.
use super::{
    failure,
    node::{self, Node, ProtectedIdentity},
    owners::{self, Owners, Role},
};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
use talksphere::{
    composition::{
        messaging::{NodeIdentity, SystemClock, SystemRandom},
        server::pump::Signal,
    },
    modules::{
        hosted_publications::{
            codec::{self, Response},
            metadata::Publication,
            operation::{GetRequest, ListOutput, ListRequest, StoreRequest},
            terms::Terms as HostedTerms,
            verify::Bounds,
            wire::Remote as HostedRemote,
        },
        identity::api::IdentityId,
        ledger,
        messaging::ports::Clock,
        peer_protocol::engine::endpoint::{
            cache::PeerCache,
            requests::{Plan, Reply},
        },
        public_feeds::{
            error::Error as FeedError,
            hosted::{Audience, Opening, PostDraft, build_post},
            hosted_reader::{Budget as ReadBudget, Host, read_hosts},
            merge::{Observation, merge},
            message::{Attachment, Message},
            publisher::Draft,
            selector::ReadRequest,
            service::{
                check::{self, Outcome},
                client::evidence_of,
                codec as feed_codec,
                wire::Remote as FeedRemote,
            },
            terms::{Limits as FeedLimits, Terms as FeedTerms},
        },
        services::{self, value::Value},
        transport::handles::ConnectionHandle,
    },
};

type Identity = Arc<
    NodeIdentity<
        talksphere::modules::identity::storage::FileStore,
        talksphere::modules::cryptography::random::SystemEntropy,
    >,
>;

/// Roles by position: two hosts, the direct publisher, the outbound-only publisher and the reader.
const H1: usize = 0;
const H2: usize = 1;
const DIRECT: usize = 2;
const PUBLISHER: usize = 3;
const READER: usize = 4;
const RETENTION_SECONDS: u64 = 60;
/// The exact read price of the direct publisher's offering (from the pinned acceptance fixture).
const READ_PRICE: u64 = 3;

struct Directory(PathBuf);
impl Directory {
    // An atomically allocated owner-only root for this exercise; only this process removes it.
    fn new() -> Result<Self, String> {
        use std::os::unix::fs::DirBuilderExt;
        tracing::trace!("Creating a private feeds exercise root");
        let mut nonce = [0; 16];
        getrandom::fill(&mut nonce).map_err(failure)?;
        let suffix = nonce.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let root = std::env::temp_dir().join(format!("talksphere-feeds-{suffix}"));
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&root)
            .map_err(failure)?;
        Ok(Self(root))
    }
}
impl Drop for Directory {
    // Reap only the temporary root this process created.
    fn drop(&mut self) {
        tracing::trace!("Cleaning up the isolated feeds exercise");
        if std::fs::remove_dir_all(&self.0).is_err() {
            tracing::warn!("The temporary feeds directory could not be removed");
        }
    }
}

// One participant: its authenticated transport, owners and identity.
struct Party {
    node: Node,
    owners: Owners,
    identity: Identity,
    id: IdentityId,
}

// A requester's view of one provider: the live connection and, once fetched, the remote for the family that provider serves.
struct Link {
    connection: ConnectionHandle,
    hosted: Option<HostedRemote>,
    feed: Option<FeedRemote>,
    cache: Arc<PeerCache>,
}

struct Cluster {
    parties: Vec<Party>,
    links: BTreeMap<(usize, usize), Link>,
}

impl Cluster {
    // Run every node until the request's original-stream completion arrives, then return its reply.
    fn complete(
        &mut self,
        pending: &std::sync::mpsc::Receiver<
            talksphere::modules::peer_protocol::engine::endpoint::requests::Completion,
        >,
    ) -> Result<Reply, String> {
        tracing::trace!("Driving all feeds nodes to one request completion");
        let mut nodes: Vec<&mut Node> = self.parties.iter_mut().map(|p| &mut p.node).collect();
        node::complete(&mut nodes, pending)?.result.map_err(failure)
    }

    // Open one plan from `from` toward `to` and wait for its normally ended exchange.
    fn run_plan(&mut self, from: usize, to: usize, plan: Plan) -> Result<Reply, String> {
        let connection = self
            .links
            .get(&(from, to))
            .ok_or("Missing link")?
            .connection
            .clone();
        let pending = {
            let party = &mut self.parties[from];
            party
                .node
                .request(&party.owners.endpoint, &connection, plan)?
        };
        self.complete(&pending)
    }

    // Run a plan and read its committed output and price from the requester's own Services records.
    fn work(&mut self, from: usize, to: usize, plan: Plan) -> Result<(Value, u64), String> {
        let Reply::Work(key) = self.run_plan(from, to, plan)? else {
            return Err("Expected an original work result".into());
        };
        let owners = &self.parties[from].owners;
        let grant = owners
            .services
            .grant(
                self.parties[from].id,
                services::authority::Action::Observe,
                16_777_216,
            )
            .map_err(failure)?;
        let context = services::contract::Context {
            version: 1,
            grant: &grant,
            deadline: Instant::now() + Duration::from_secs(10),
            cancelled: false,
        };
        let done = owners.runtime.result(&context, key).map_err(failure)?;
        Ok((done.output, done.price))
    }

    // `holder`'s own balance of credits issued by `issuer`.
    fn owned(&self, holder: usize, issuer: usize) -> Result<u64, String> {
        self.view(holder, self.parties[issuer].id).map(|v| v.owned)
    }

    // The credits `issuer` has issued to `holder`, as recorded by the issuer's own Ledger.
    fn issued(&self, issuer: usize, holder: usize) -> Result<u64, String> {
        self.view(issuer, self.parties[holder].id).map(|v| v.issued)
    }

    // One ledger view of `who` from the ledger owned by party `owner`.
    fn view(&self, owner: usize, who: IdentityId) -> Result<ledger::accounting::View, String> {
        let owners = &self.parties[owner].owners;
        let grant = owners
            .ledger_authority
            .grant(
                self.parties[owner].id,
                ledger::authority::Action::Read,
                16_777_216,
            )
            .map_err(failure)?;
        let context = ledger::contract::Context {
            version: 1,
            grant: &grant,
            deadline: Instant::now() + Duration::from_secs(10),
            cancelled: false,
        };
        owners.account.view(&context, who).map_err(failure)
    }

    // The mutable link from a requester to a provider.
    fn link_mut(&mut self, from: usize, to: usize) -> Result<&mut Link, String> {
        self.links
            .get_mut(&(from, to))
            .ok_or_else(|| "Missing link".into())
    }

    // The requester's hosted remote for a host, available after `link`.
    fn hosted(&self, from: usize, to: usize) -> Result<&HostedRemote, String> {
        self.links
            .get(&(from, to))
            .and_then(|link| link.hosted.as_ref())
            .ok_or_else(|| "Host terms were not fetched".into())
    }

    // The requester's feed remote for the direct publisher, available after `link`.
    fn feed(&self, from: usize, to: usize) -> Result<&FeedRemote, String> {
        self.links
            .get(&(from, to))
            .and_then(|link| link.feed.as_ref())
            .ok_or_else(|| "Feed terms were not fetched".into())
    }
}

// Build one party: its protected identity file, durable owners and authenticated transport sharing one reactor signal.
fn party(
    root: &std::path::Path,
    name: &str,
    id: IdentityId,
    role: Role,
    others: &[IdentityId],
    signal: Signal,
) -> Result<Party, String> {
    tracing::trace!("Opening one feeds exercise party");
    let mut stash: Option<(Owners, ProtectedIdentity)> = None;
    let node = Node::with_identity(
        &root.join(format!("{name}-identity")),
        |identity| {
            let owners = owners::open(&root.join(name), identity.clone(), role, others)?;
            let endpoint = owners.endpoint.clone();
            stash = Some((owners, identity));
            Ok(Arc::new(endpoint))
        },
        signal,
    )?;
    let (owners, identity) = stash.ok_or("Missing party owners")?;
    Ok(Party {
        node,
        owners,
        identity: Arc::new(NodeIdentity(identity)),
        id,
    })
}

// Connect `from` to `to` over real authenticated TCP and fetch the provider's Board and definition directly from it.
fn link(cluster: &mut Cluster, from: usize, to: usize) -> Result<(), String> {
    tracing::trace!("Connecting a requester to a provider and fetching its terms");
    let (address, provider_id) = (cluster.parties[to].node.address, cluster.parties[to].id);
    let target = cluster.parties[from].node.authenticated + 1;
    let connection = cluster.parties[from].node.connect(address, provider_id)?;
    // The connection must be authenticated before any request is opened on it.
    {
        let mut nodes: Vec<&mut Node> = cluster.parties.iter_mut().map(|p| &mut p.node).collect();
        node::until(&mut nodes, |nodes| nodes[from].authenticated >= target)?;
    }
    let cache = Arc::new(
        PeerCache::new(
            cluster.parties[from].owners.registry.clone(),
            Default::default(),
        )
        .map_err(failure)?,
    );
    let direct = to == DIRECT;
    cluster.links.insert(
        (from, to),
        Link {
            connection,
            hosted: None,
            feed: None,
            cache: cache.clone(),
        },
    );
    let offering = if direct {
        owners::feed_offering(provider_id)?
    } else {
        owners::hosted_offering(provider_id)?
    };
    for plan in [
        Plan::Board(cache.clone()),
        Plan::Definition {
            cache: cache.clone(),
            offering: offering.id.clone(),
        },
    ] {
        cluster.run_plan(from, to, plan)?;
    }
    let selection = cache
        .selection(
            provider_id,
            &offering.id,
            &offering.service,
            offering.version,
        )
        .map_err(failure)?;
    let slot = cluster.link_mut(from, to)?;
    if direct {
        let terms = FeedTerms::parse(&offering).map_err(failure)?;
        slot.feed = Some(FeedRemote::new(terms, selection, cache));
    } else {
        let terms = HostedTerms::parse(&offering, provider_id).map_err(failure)?;
        slot.hosted = Some(HostedRemote::new(terms, selection, cache));
    }
    Ok(())
}

// A failed expectation names the property that did not hold, never a value or key.
fn expect(condition: bool, message: &str) -> Result<(), String> {
    if condition {
        Ok(())
    } else {
        Err(format!("Feeds exercise check failed: {message}"))
    }
}

// Decode a committed hosted publication output for the operation that produced it.
fn response(output: &Value) -> Result<Response, String> {
    codec::parse_response(output).map_err(failure)
}

// Store one post at `host` for the publisher at the exact quoted price, checking the charge and the balance.
fn store_post(
    cluster: &mut Cluster,
    host: usize,
    publication: &Publication,
) -> Result<u64, String> {
    tracing::trace!("Storing one hosted post at one host");
    let before = cluster.owned(PUBLISHER, host)?;
    let (plan, price) = cluster
        .hosted(PUBLISHER, host)?
        .store(&StoreRequest {
            publication: publication.clone(),
            retention_seconds: RETENTION_SECONDS,
        })
        .map_err(failure)?;
    let (output, charged) = cluster.work(PUBLISHER, host, plan)?;
    let Response::Store(stored, _) = response(&output)? else {
        return Err("Expected a store result".into());
    };
    expect(
        charged == price && price > 0,
        "the store was charged its exact quoted price",
    )?;
    expect(
        stored.expires_at == stored.accepted_at + RETENTION_SECONDS,
        "the retention is the requested one",
    )?;
    expect(
        cluster.owned(PUBLISHER, host)? == before - price,
        "the publisher's balance fell by exactly the store price",
    )?;
    Ok(price)
}

// One host as the reader sees it: every list and get is a paid, quoted exchange over the reader's authenticated connection, and the credits the reader spent are
// added up so they can be compared with the ledger.
struct HostAt<'a, 'c> {
    cluster: &'a RefCell<&'c mut Cluster>,
    host: usize,
    spent: Cell<u64>,
    lists: Cell<usize>,
    gets: Cell<usize>,
}

impl Host for HostAt<'_, '_> {
    // One paid list page of the host's feed-post stream.
    fn list(&self, request: ListRequest) -> Result<ListOutput, FeedError> {
        let mut cluster = self.cluster.borrow_mut();
        let (plan, _) = cluster
            .hosted(READER, self.host)
            .map_err(|_| FeedError::Unavailable)?
            .list(request);
        let (output, charged) = cluster
            .work(READER, self.host, plan)
            .map_err(|_| FeedError::Unavailable)?;
        self.spent.set(self.spent.get() + charged);
        self.lists.set(self.lists.get() + 1);
        match codec::parse_response(&output).map_err(|_| FeedError::Invalid)? {
            Response::List(page, _) => Ok(page),
            _ => Err(FeedError::Invalid),
        }
    }

    // One paid get bounded by the size the listing stated; a host that refuses or conceals it is an omission, not a failure of the whole read.
    fn get(&self, request: GetRequest) -> Result<Option<Publication>, FeedError> {
        let mut cluster = self.cluster.borrow_mut();
        let planned = cluster
            .hosted(READER, self.host)
            .map_err(|_| FeedError::Unavailable)?
            .get(request, request.maximum_bytes);
        let Ok((plan, _)) = planned else {
            return Ok(None);
        };
        let Ok((output, charged)) = cluster.work(READER, self.host, plan) else {
            return Ok(None);
        };
        self.spent.set(self.spent.get() + charged);
        self.gets.set(self.gets.get() + 1);
        match codec::parse_response(&output).map_err(|_| FeedError::Invalid)? {
            Response::Get(got, _) => Ok(Some(got.publication)),
            _ => Err(FeedError::Invalid),
        }
    }
}

// Read one direct page: the plan's price is the offering's fixed read price, the charge equals it, the reader's balance falls by exactly it and the local check passes.
fn read_direct(
    cluster: &mut Cluster,
    request: &ReadRequest,
    limits: &FeedLimits,
) -> Result<feed_codec::ReadOutput, String> {
    tracing::trace!("Reading one page from the direct publisher");
    let direct_id = cluster.parties[DIRECT].id;
    let (plan, price) = cluster
        .feed(READER, DIRECT)?
        .read(request)
        .map_err(failure)?;
    expect(
        price == READ_PRICE,
        "the quoted price is the fixed read price",
    )?;
    let before = cluster.owned(READER, DIRECT)?;
    let (output, charged) = cluster.work(READER, DIRECT, plan)?;
    expect(charged == price, "the read was charged its fixed price")?;
    expect(
        cluster.owned(READER, DIRECT)? == before - price,
        "the reader paid exactly the read price",
    )?;
    let verdict = check::evaluate(&evidence_of(
        &feed_codec::request_value(request),
        &output,
        Some(direct_id),
        Some(price),
        Some(*limits),
    ));
    expect(
        verdict == Outcome::Pass,
        "the local check passed for the direct page",
    )?;
    feed_codec::parse_output(&output).map_err(failure)
}

/// Run the whole exercise and verify every observable result.
pub(super) fn run() -> Result<(), String> {
    tracing::trace!("Running feeds with five authenticated nodes");
    let root = Directory::new()?;
    let names = ["h1", "h2", "direct", "publisher", "reader"];
    let roles = [
        Role::Host,
        Role::Host,
        Role::Direct,
        Role::Publisher,
        Role::Reader,
    ];
    let mut ids = Vec::new();
    for name in names {
        ids.push(node::identity(&root.0.join(format!("{name}-identity")))?);
    }
    // Providers fund the requesters that will dial them; requesters hold credits at the providers they will pay.
    let others: [Vec<IdentityId>; 5] = [
        vec![ids[PUBLISHER], ids[READER]],
        vec![ids[PUBLISHER], ids[READER]],
        vec![ids[READER]],
        vec![ids[H1], ids[H2]],
        vec![ids[H1], ids[H2], ids[DIRECT]],
    ];
    let signal = Signal::default();
    let mut parties = Vec::new();
    for (index, name) in names.iter().enumerate() {
        parties.push(party(
            &root.0,
            name,
            ids[index],
            roles[index],
            &others[index],
            signal.clone(),
        )?);
    }
    let mut cluster = Cluster {
        parties,
        links: BTreeMap::new(),
    };
    // Only the requesters dial: the hosts and the direct publisher accept connections and the hosted publisher never does.
    for (from, to) in [
        (PUBLISHER, H1),
        (PUBLISHER, H2),
        (READER, H1),
        (READER, H2),
        (READER, DIRECT),
    ] {
        link(&mut cluster, from, to)?;
    }
    let limits = FeedTerms::parse(&owners::feed_offering(ids[DIRECT])?)
        .map_err(failure)?
        .limits;
    let now = SystemClock.now().map_err(failure)?;

    // --- Direct delivery: the publisher signs locally, the reader pays a fixed price per page and verifies everything itself. ---
    let attachment = Attachment::new(
        "image/png",
        Some("diagram.png"),
        Some("a small diagram"),
        vec![0x89, b'P', b'N', b'G']
            .into_iter()
            .chain((0..300u32).map(|i| (i % 251) as u8))
            .collect(),
    )
    .map_err(failure)?;
    let mut direct_messages: Vec<Message> = Vec::new();
    {
        let (_, tool) = cluster.parties[DIRECT]
            .owners
            .feed
            .as_ref()
            .ok_or("The direct publisher has no feed")?;
        for (offset, body, attachments) in [
            (1, "direct one", vec![]),
            (3, "direct two, with a picture", vec![attachment]),
            (5, "direct three", vec![]),
        ] {
            direct_messages.push(
                tool.publish(Draft {
                    body: body.into(),
                    attachments,
                    published_at: Some(now + offset),
                })
                .map_err(failure)?,
            );
        }
    }
    let first = read_direct(&mut cluster, &ReadRequest::latest(2), &limits)?;
    expect(
        first.selector == "latest"
            && first.more
            && first.price == READ_PRICE
            && first.messages == vec![direct_messages[2].clone(), direct_messages[1].clone()],
        "the first page is the two newest messages, newest first, with more",
    )?;
    expect(
        first.messages[1].content.attachments[0].data
            == direct_messages[1].content.attachments[0].data,
        "the attachment bytes arrived exactly",
    )?;
    let second = read_direct(
        &mut cluster,
        &ReadRequest::latest(2).after(&first.messages[1]),
        &limits,
    )?;
    expect(
        second.messages == vec![direct_messages[0].clone()] && !second.more,
        "the exclusive cursor continues with the oldest message and no more",
    )?;
    let empty = read_direct(
        &mut cluster,
        &ReadRequest::from_parts("since", Some(now + 1_000), None, None, None, 2)
            .map_err(failure)?,
        &limits,
    )?;
    expect(
        empty.messages.is_empty() && !empty.more && empty.price == READ_PRICE,
        "an empty page is a charged success",
    )?;
    expect(
        cluster.owned(READER, DIRECT)? == 1_000_000 - 3 * READ_PRICE
            && cluster.issued(DIRECT, READER)? == 1_000_000 - 3 * READ_PRICE,
        "both ledgers agree on three fixed-price reads",
    )?;
    // PF-13: the direct publisher serves its feed with every other optional family absent: its Board offers only the feed, so no hosted family can be selected.
    let direct_cache = &cluster
        .links
        .get(&(READER, DIRECT))
        .ok_or("Missing link")?
        .cache;
    expect(
        direct_cache
            .selection(
                ids[DIRECT],
                owners::HOSTED_OFFERING,
                "cr2se.hosted-publication",
                1,
            )
            .is_err(),
        "the direct publisher offers no hosted family",
    )?;

    // --- Hosted delivery: the outbound-only publisher signs posts and stores them at two hosts; the reader needs only the hosts. ---
    let publisher = cluster.parties[PUBLISHER].identity.clone();
    let reader_identity = cluster.parties[READER].identity.clone();
    let key_of = |index: usize| {
        cluster.parties[index]
            .identity
            .0
            .public()
            .map(|public| public.encryption_public_key)
            .map_err(failure)
    };
    let (reader_key, direct_key) = (key_of(READER)?, key_of(DIRECT)?);
    let build = |sequence: u64, offset: u64, body: &str, audience: Audience| {
        build_post(
            publisher.as_ref(),
            PostDraft {
                body: body.into(),
                attachments: vec![],
                published_at: now + offset,
                sequence,
                audience,
            },
            &limits,
            &SystemRandom,
        )
        .map_err(failure)
    };
    let note = Attachment::new(
        "text/plain",
        Some("note.txt"),
        None,
        b"hosted, inline".to_vec(),
    )
    .map_err(failure)?;
    let p1 = build(1, 2, "hosted one", Audience::Public)?;
    let p2 = build_post(
        publisher.as_ref(),
        PostDraft {
            body: "hosted two, with a note".into(),
            attachments: vec![note],
            published_at: now + 4,
            sequence: 2,
            audience: Audience::Public,
        },
        &limits,
        &SystemRandom,
    )
    .map_err(failure)?;
    let p3 = build(3, 6, "hosted three", Audience::Public)?;
    let p4 = build(
        4,
        7,
        "hosted four, for the reader only",
        Audience::Restricted(vec![(ids[READER], reader_key)]),
    )?;
    let p5 = build(
        5,
        8,
        "hosted five, for someone else",
        Audience::Restricted(vec![(ids[DIRECT], direct_key)]),
    )?;
    let p6 = build(6, 9, "hosted six", Audience::Public)?;
    let mut paid = 0;
    // The two hosts hold different, overlapping parts of the feed: nobody has all of it.
    for post in [&p1, &p2, &p3, &p4, &p5] {
        paid += store_post(&mut cluster, H1, post)?;
    }
    for post in [&p3, &p4, &p6] {
        paid += store_post(&mut cluster, H2, post)?;
    }
    expect(paid > 0, "the publisher paid for every placement")?;

    let bounds = Bounds {
        maximum_audience: 4,
        maximum_content_bytes: 4096,
    };
    let budget = ReadBudget {
        page_size: 2,
        maximum_pages: 8,
        maximum_entries: 64,
        maximum_fetch_bytes: 100_000,
    };
    let keyed = Opening {
        bounds,
        limits,
        key: Some((reader_identity.as_ref(), reader_key)),
    };
    let keyless = Opening {
        bounds,
        limits,
        key: None,
    };
    let before = [cluster.owned(READER, H1)?, cluster.owned(READER, H2)?];
    let publisher_id = ids[PUBLISHER];
    let cell = RefCell::new(&mut cluster);
    let (h1, h2) = (
        HostAt {
            cluster: &cell,
            host: H1,
            spent: Cell::new(0),
            lists: Cell::new(0),
            gets: Cell::new(0),
        },
        HostAt {
            cluster: &cell,
            host: H2,
            spent: Cell::new(0),
            lists: Cell::new(0),
            gets: Cell::new(0),
        },
    );
    let feed = read_hosts(&[&h1, &h2], publisher_id, &keyed, &budget);
    let bodies: Vec<&str> = feed.posts.iter().map(|p| p.content.body.as_str()).collect();
    expect(
        bodies
            == [
                "hosted six",
                "hosted four, for the reader only",
                "hosted three",
                "hosted two, with a note",
                "hosted one",
            ],
        "the reader merged both hosts' posts, once each, newest first, and opened its restricted post",
    )?;
    expect(
        !bodies.iter().any(|b| b.contains("someone else")),
        "a post restricted to another reader is concealed from this reader",
    )?;
    expect(
        feed.sequence_conflicts.is_empty()
            && feed
                .hosts
                .iter()
                .all(|h| h.as_ref().is_ok_and(|r| r.complete)),
        "both hosts were read completely without a sequence conflict",
    )?;
    // Host pagination: the first host lists four readable entries two at a time, the second three.
    expect(
        h1.lists.get() == 2 && h2.lists.get() == 2,
        "each host listing was paged by the exclusive cursor",
    )?;
    expect(
        feed.posts[3].content.attachments[0].data == b"hosted, inline",
        "the inline attachment of the hosted post arrived exactly",
    )?;
    let after = [cluster_balance(&cell, H1)?, cluster_balance(&cell, H2)?];
    expect(
        before[0] - after[0] == h1.spent.get() && before[1] - after[1] == h2.spent.get(),
        "the reader's balances fell by exactly the quoted list and get prices",
    )?;
    // Without its key the same member cannot open the restricted post but still reads every public one.
    let outsider = read_hosts(&[&h1, &h2], publisher_id, &keyless, &budget);
    let public_bodies: Vec<&str> = outsider
        .posts
        .iter()
        .map(|p| p.content.body.as_str())
        .collect();
    expect(
        public_bodies
            == [
                "hosted six",
                "hosted three",
                "hosted two, with a note",
                "hosted one",
            ]
            && outsider
                .hosts
                .iter()
                .flatten()
                .map(|r| r.unreadable)
                .sum::<usize>()
                == 2,
        "without the key only public posts open and the restricted one is unreadable",
    )?;
    let cluster = cell.into_inner();

    // --- Combined view: the reader merges both publishers' verified posts into one chronological list. ---
    // The newest direct message was read twice (once more than the three published ones): a repeated sighting is still one post.
    let mut direct_sightings = Vec::new();
    for message in direct_messages.iter().chain([&first.messages[0]]) {
        direct_sightings.push(Observation::direct(message, Some(now)).map_err(failure)?);
    }
    let hosted_sightings: Vec<Observation> = feed
        .posts
        .iter()
        .map(|post| Observation::hosted(post, Some(now)))
        .collect();
    let combined = merge(vec![
        (ids[DIRECT], Ok(direct_sightings)),
        (ids[PUBLISHER], Ok(hosted_sightings)),
    ]);
    let order: Vec<&str> = combined
        .posts
        .iter()
        .map(|e| e.content.body.as_str())
        .collect();
    expect(
        order
            == [
                "hosted six",
                "hosted four, for the reader only",
                "hosted three",
                "direct three",
                "hosted two, with a note",
                "direct two, with a picture",
                "hosted one",
                "direct one",
            ],
        "the combined view interleaves both delivery modes newest first",
    )?;
    expect(
        combined.conflicts.is_empty()
            && combined.failed.is_empty()
            && combined
                .posts
                .iter()
                .filter(|e| e.content.body == "direct three")
                .map(|e| e.sightings)
                .sum::<usize>()
                == 2,
        "a repeated sighting is one post and nothing conflicts",
    )?;
    let _ = cluster;
    Ok(())
}

// The reader's balance of credits issued by `host`, read while the cluster is borrowed by the host adapters.
fn cluster_balance(cell: &RefCell<&mut Cluster>, host: usize) -> Result<u64, String> {
    cell.borrow().owned(READER, host)
}
