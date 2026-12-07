//! Shared concise overview and discoverable per-command/option help definitions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Topic {
    Overview,
    Help,
    Version,
    Serve,
    Identity,
    Board,
    Ledger,
    Services,
    PeerProtocol,
    Storage,
    Messaging,
    Pages,
    Feeds,
    Journey,
    Discovery,
    Files,
    Computation,
    NodeApi,
    Backup,
    Node,
    NodeCtl,
    Policy,
    ServerOptions,
    Logging,
}

pub(super) struct HelpTopic {
    pub topic: Topic,
    pub names: &'static [&'static str],
    label: &'static str,
    summary: &'static str,
    details: &'static str,
}

// The overview and detailed help share these definitions. Every new command
// or option needs a topic here and corresponding parser/behavior tests.
pub(super) const TOPICS: &[HelpTopic] = &[
    HelpTopic {
        topic: Topic::NodeCtl,
        names: &[
            "node-ctl",
            "--peer",
            "--amount",
            "--request-id",
            "--millionths",
            "--file",
            "--retention-seconds",
            "--max-spend",
            "--lease",
            "--provider",
            "--offset",
            "--length",
            "--output",
            "--seconds",
            "--expected-expiry",
            "--expected-file",
            "--expected-byte",
            "--unknown",
            "--to",
            "--credential",
            "--via",
            "--message",
            "--placement",
            "--minimum-release",
            "--dir",
            "--sequence",
            "--readers",
            "--body",
            "--own-feed",
            "--direct",
            "--hosts",
            "--encrypt",
            "--issuer",
        ],
        label: "node-ctl",
        summary: "Control a running node: credits, trust, Storage, messages, pages, feeds and inspection.",
        details: "Usage: talksphere node-ctl --node-root DIRECTORY ACTION [--option VALUE]...\n\nSends one request to the owner-only control socket of the node started with serve --node-root and prints the reply as JSON. The socket is not reachable from the network and is not the CR2SE Node API. Exit 0 on success; 1 on a node refusal or an unreachable node (stderr shows code: message); 2 on invalid syntax.\nActions:\n  status                          identity, address, role, lease count, unknown outcomes, balances at known providers, and live authenticated connections (count and distinct peer IDs)\n  leases                          cataloged leases with expiry and state\n  outcomes [--unknown]            recent operation outcomes (pending while running); --unknown lists only operations whose remote outcome is unknown, including one a crash or restart interrupted\n  grant --peer ID --amount N [--request-id N]   issue N finite credits to a peer once per request id; resending the same id repeats the reply and never grants twice while the node runs\n  own --peer ID --amount N        record the credits you hold from that issuer (absolute value)\n  trust --peer ID --millionths N  set exact local trust, 0 to 1000000\n  balance --peer ID               issuer-separated owned, issued and trust for that peer\n  fetch --contact CONTACT         authenticate a contact (ID?address=IP&port=PORT, or just the ID for a peer that has a live connection to this node, such as a client that connected outward) and show its provided offerings, caching the definition of the first offering of each family this node can request, and its identityEncryption credential as verified (with its X25519 key), absent or invalid\n  fulfil --contact CONTACT        offer to fulfil the peer's wanted Storage terms: the peer chooses one queued object, this node holds it as a provider and earns the peer's credits (trust the peer first); nothing is spent\n  wanted-add --file FILE          queue a nonempty object (within the wanted terms) for the next client that fulfils this node's wanted offering; needs credit.wanted in policy.json\n  policy-show                     the validated peer policy parameters and node-wide counters (bootstrap credits issued, live connections, wanted queue)\n  policy-explain --peer ID        what each policy decision would be for that peer now (admission, limits, trust after each verified event, bootstrap) and the local observations behind it; never any peer-supplied text\n  replica-add --file FILE         seal a hosted item (nonempty, at most 16343 bytes) with the node's data key and add it to the replica book; contributing clients each receive it until the redundancy target is met; needs credit.wanted in policy.json\n  replicas                        list hosted items with the CR2SE redundancy state (not redundant, under-replicated, target satisfied), holders whose copy failed a conclusive check (never offered that item again), the local target and the unexpired confirmed copies shown separately, whether the item is at risk, stale observations and each replica's expiry, then each holder's credits held against the upcoming check and renewal cost of its copies (flagged underfunded when short; fund holders with own or grant), then the Messaging placements and hosted publications this node protects as sealed replica items (source, placement ID, part item IDs, backup size, expiry)\n  store --contact CONTACT --file FILE --retention-seconds N --max-spend N [--encrypt] [--issuer CONTACT]   store a nonempty file of at most 16384 bytes (sealed with --encrypt) and catalog the validated lease; --encrypt seals the file to this node's own persistent key first (the generic CR2SE identity envelope, 148 bytes larger), so the provider holds only ciphertext and a whole-object retrieve is decrypted after its hash verifies; --issuer pays a provider whose offering is paid in that third-party issuer's credits: the node learns the issuer's exact fee from a declined quote, binds a fresh transfer ID and the fee to this one store (the fee counts within --max-spend), submits the single transfer to the issuer after the store committed and reports transferFee and settlementState (settled, unsettled, unknown or pending); the store is never repeated to repair a payment, and the provider confirms payment from the issuer itself\n  retrieve --lease HEX --max-spend N [--provider ID] [--offset N] [--length N] [--output FILE]   retrieve a range; with --output the validated bytes go to a new owner-only file\n  renew --lease HEX --seconds N --max-spend N [--provider ID] [--expected-expiry N]   extend a lease; the expected expiry defaults to the cataloged one\n  check --lease HEX --max-spend N (--expected-file FILE [--offset N] | --expected-byte HEX --offset N) [--provider ID]   paid one-byte check; expected bytes stay local and a missing offset is sampled securely\n  remove --lease HEX --max-spend N [--provider ID]   charged logical removal\nMessages (help journey):\n  credential                      this node's ID and identityEncryption credential as JSON, to share with senders out of band\n  message-send --to ID --credential FILE --file FILE --via CONTACTS --retention-seconds N --max-spend N   encrypt the file to the recipient's verified credential, sign once and store the identical message at each server (comma-separated contacts); each server is charged and reported separately\n  message-inbox --via CONTACTS --max-spend N   paid discovery of messages addressed to this node at each server\n  message-read --message HEX --output FILE --max-spend N   recover a discovered message, verify sender and receipt, decrypt into a new owner-only file; a message already read is never paid for again\n  message-status | message-remove --placement HEX --provider ID --max-spend N [--minimum-release N]   a sent placement's receipt state, or its early removal for release credits\n  message-renew --placement HEX --provider ID --seconds N --max-spend N   extend a sent placement\n  messages                        cataloged sent and discovered placements and received messages, without contacting anyone\nPages and feeds (help journey):\n  page-publish --dir DIR --via CONTACTS --retention-seconds N --max-spend N [--sequence N] [--readers FILES]   sign the site in DIR (index.html is /, at most 32 regular files of 16384 bytes) as one page snapshot and store it at each host, resources first; --readers restricts it to those credentials; --max-spend bounds each host\n  page-get --publisher ID --via CONTACTS --output DIR --max-spend N   fetch the best verified page across hosts into a new owner-only directory, reporting missing or rejected resources and equivocation\n  feed-post --body TEXT (--own-feed | --via CONTACTS --retention-seconds N --max-spend N) [--sequence N] [--readers FILES]   sign one post into this node's own direct feed, or store it as a hosted post at each host\n  feed-follow --publisher ID [--direct CONTACT] [--hosts CONTACTS] | feed-unfollow --publisher ID   keep or drop a subscription\n  feed-read --max-spend N         read every followed direct feed and host (each bounded by N), record verified posts and print the merged view\n  feed-show                       the merged view of recorded posts, newest first, with conflicts apart; post text is untrusted\nDiscovery (help discovery):\n  discovery                       recorded placements, remembered indexers and this node's own record version, without contacting anyone\n  discovery-publish --via CONTACTS --max-spend N [--endpoints IP:PORT,...] [--lifetime-seconds N]   sign this node's address record (its listening address by default, never an unspecified IP) with a version recorded first, and index it at each indexer; --max-spend bounds each\n  discovery-trust-publish --subject ID --via CONTACTS --max-spend N [--lifetime-seconds N]   publish this node's exact local trust in the subject (millionths x 1000) as a signed trust record at each indexer\n  discovery-index --file FILE --via CONTACTS --max-spend N   index one signed record from a file, whoever signed it, at each indexer\n  discovery-resolve --identity ID | discovery-locate --share HEX | discovery-trust --subject ID, each with --via CONTACT --max-spend N [--limit N]   one locally checked exact lookup at one indexer; referred indexers are remembered\n  discovery-identities [--after ID] | discovery-trust-list [--after-evaluator ID --after-subject ID --after-record HEX], each with --via CONTACT --max-spend N [--limit N]   one checked page of a listing\n  discovery-check --placement HEX --via CONTACT   the free included retention check of a recorded placement: pass, fail (different bytes or a reported loss) or inconclusive; one per placement\n  discovery-lookup (--identity ID | --share HEX | --subject ID) --max-spend N [--via CONTACTS] [--queries N]   follow referrals from the contacts and remembered indexers, nearest first, each query paid separately; --max-spend bounds the total\nPublic File Sharing (help files):\n  files                           hosted shares and downloads in progress, without contacting anyone\n  files-share --path PATH [--copy] [--manifest-version 1|2]   build a manifest of a local file or directory (links are never followed) and host it, in 16384-byte pieces; version 2 (the default) records one piece root per file, so the manifest stays small however large the files are, and version 1 lists every piece hash for version 1 downloaders; the files are served where they are unless --copy stores a copy, and a file that changes withdraws its share\n  files-withdraw --share HEX [--via CONTACTS --max-spend N]   stop hosting a share and optionally index the newer negative record\n  files-publish --share HEX --via CONTACTS --max-spend N   sign this host's current record of a share and index it at each indexer\n  files-catalog --via CONTACT --max-spend N [--after HEX] [--limit N] [--version 1|2]   one checked page of a host's signed share records of one version (2 by default)\n  files-manifest --share HEX --via CONTACT --max-spend N   fetch, verify and keep a share's manifest\n  files-download --share HEX (--via CONTACTS | --locate [--indexers CONTACTS] [--queries N]) --max-spend N [--max-per-host N] [--output DIR]   download missing verified pieces from the hosts, resuming earlier ones; when complete, --output extracts into a new owner-only directory without overwriting; --max-spend bounds the total\nComputation (help computation):\n  compute --via CONTACT --max-ms N --max-spend N (--file FILE | --source TEXT) [--language L] [--language-version V]   run source once at a trusted provider and print the record; the settled price is the metered one, at most the maximum reserved\n  compute-check --operation HEX [--deterministic]   run a kept computation again locally and compare result texts: pass, fail or inconclusive\nA contact given as an ID alone is reached over its live authenticated connection, whichever side opened it; with no live connection and no address the request fails at once without charge. Spending requires an explicit --max-spend ceiling in credits; the exact quoted price is charged. --provider is needed only when a lease id exists at several providers. A lost reply is reported as unknown_outcome and recorded; it is never retried and never replaced by a new store. Option values must be nonempty and options may not repeat. See plans/10_Minimum_node/PLAN.md.\n",
    },
    HelpTopic {
        topic: Topic::Node,
        names: &["node-init", "node-show", "--node-root", "--config"],
        label: "node-init | node-show",
        summary: "Create or inspect a minimum useful node root.",
        details: "Usage: talksphere node-init --node-root DIRECTORY [--config FILE] | talksphere node-show --node-root DIRECTORY\n\nnode-init creates a fresh owner-only node root with its own protected identity and every durable owner (Board, Services, Ledger, Storage, lease catalog). The optional --config FILE is a node.json document (version 1; optional offering, capacity, credits and control members, and the optional family sections messaging, hostedPublications, pages, feeds, discovery and files, each {} for profile defaults or null for none; see help journey); omitted members use finite defaults and an explicit \"offering\": null makes a requester-only node. The document is validated before anything is created. An existing root with content is refused untouched; a failure after creation leaves the partial root for inspection. Output is only the public CR2SE ID.\nnode-show reads the root without starting it or taking any lock and reports identity, role, capacity, cataloged leases, the peer policy state (defaults, valid or invalid policy.json), initialized or incomplete state and whether the control socket exists.\nAn optional policy.json in the node root sets peer policy parameters (version 1; admission, quota, trust, credit, redundancy and connection members, see docs_technical/policy/PARAMETERS.md); omitted members keep defaults that reproduce the minimum node, and serve --node-root refuses to start on an invalid file.\nInvalid syntax exits with status 2; runtime failures exit 1 and explain the problem on stderr; success and help exit 0. See plans/10_Minimum_node/PLAN.md.\n",
    },
    HelpTopic {
        topic: Topic::Policy,
        names: &["policy", "policy.json", "policy-sim", "policy_sim"],
        label: "help policy",
        summary: "Peer policy: policy.json, inspection and the simulation.",
        details: "Usage: talksphere help policy\n\nCR2SE leaves trust, credit bootstrap, quotas, redundancy and connection upkeep to each identity. An optional policy.json in a node root (version 1; admission, quota, trust, credit, redundancy and connection members) sets them; omitted members keep defaults that reproduce the minimum node, an invalid file stops serve --node-root, and node-show reports its state. Every member, default and range is in docs_technical/policy/PARAMETERS.md.\nnode-ctl policy-show prints the validated parameters; policy-explain --peer ID shows the local observations about a peer and what each decision would be (see help node-ctl). A node with credit.wanted publishes a wanted Storage offering, pays clients in its own credits for holding sealed copies of hosted items (node-ctl replica-add, replicas, wanted-add; clients run fulfil) and keeps them checked and renewed over the clients' own connections.\nThe simulation compares parameters under a modelled unreliable client fleet: cargo run --locked --release --example policy_sim -- help sweep. It runs the real policy and replica code against a modelled network and prints figures under stated assumptions, recorded in docs_technical/policy/SIMULATIONS.md. Example help and success exit with status 0, runtime failures 1 and invalid arguments 2. See plans/12_Peer_policy/PLAN.md.\n",
    },
    HelpTopic {
        topic: Topic::Storage,
        names: &["storage"],
        label: "help storage",
        summary: "Exercise native paid Storage over authenticated loopback.",
        details: "Usage: talksphere help storage\n\nRun cargo run --locked --example storage -- run on Linux. Creates private temporary owners and authenticated loopback listeners. Stores 5000 bytes for 60 seconds, reopens the provider's native journals, then retrieves, checks, renews and removes the lease. Each lease represents one independently owned copy. RUST_LOG controls stderr logging. Detailed example help is cargo run --locked --example storage -- help run. Help exits with status 0. Example failures use status 1 and invalid syntax uses status 2. See docs_technical/storage/EXERCISE.md.\n",
    },
    HelpTopic {
        topic: Topic::Messaging,
        names: &["messaging"],
        label: "help messaging",
        summary: "Exercise paid Messaging with replicas over authenticated loopback.",
        details: "Usage: talksphere help messaging\n\nRun cargo run --locked --example messaging -- run on Linux. Creates four authenticated loopback nodes with private temporary protected identities and independent native stores: a sender, a recipient and two providers. The sender encrypts one message to the recipient's published key, signs it and stores a replica at each provider at its exact quoted price. The recipient discovers it at both providers, recovers it with a signed request, decrypts it and receives it once. The sender then reads the recovery receipt, renews a placement, runs one paid byte check on an unread message and removes it, releasing credits exactly once. One placement is one copy at one provider; redundancy is the sender's choice. This example exercises the module through its Services provider and Peer Protocol requester plans; a node root provides Messaging when node.json has a messaging section and its operator uses node-ctl message commands (help journey). RUST_LOG controls stderr logging. Detailed example help is cargo run --locked --example messaging -- help run. Help exits with status 0, example failures use status 1 and invalid syntax uses status 2. See docs_technical/messaging/EXERCISE.md.\n",
    },
    HelpTopic {
        topic: Topic::Pages,
        names: &["pages", "hosted-publications"],
        label: "help pages",
        summary: "Exercise hosted pages: a publisher that never accepts connections and two hosts.",
        details: "Usage: talksphere help pages\n\nRun cargo run --locked --example pages -- run on Linux. Creates four authenticated loopback nodes with private temporary protected identities and independent native stores: two hosts, a publisher that only dials out (like a phone that cannot accept connections) and a reader. The publisher signs one public page snapshot and stores the same signed publications at both hosts at their exact quoted prices. While the publisher is offline the reader lists, fetches and verifies the page, then again from one host alone. The publisher then stores a newer page encrypted to the reader's published key at one host; the reader opens it, a reader without the key learns nothing and across both hosts the reader takes the best-known (never proven latest) version. The publisher renews a placement, runs one paid byte check and removes the old page, which releases credits exactly once. One placement is one copy at one host; redundancy is the publisher's choice. The publisher-served cr2se.page service and the hosted publication service are exercised through their Services providers and Peer Protocol requester plans; a node root provides them when node.json has hostedPublications or pages sections, and node-ctl page-publish and page-get use them (help journey). RUST_LOG controls stderr logging. Detailed example help is cargo run --locked --example pages -- help run. Help exits with status 0, example failures use status 1 and invalid syntax uses status 2. See docs_technical/pages/EXERCISE.md.\n",
    },
    HelpTopic {
        topic: Topic::Feeds,
        names: &["feeds", "public-feeds"],
        label: "help feeds",
        summary: "Exercise public feeds: a direct paid feed and a hosted feed from a publisher that never accepts connections.",
        details: "Usage: talksphere help feeds\n\nRun cargo run --locked --example feeds -- run on Linux. Creates five authenticated loopback nodes with private temporary protected identities and independent native stores: two hosts, a direct publisher that serves its own signed feed for a fixed price per page with every other optional family absent, a publisher that only dials out (like a phone that cannot accept connections) and a reader. The direct publisher signs three messages locally (one with an attachment); the reader pays the fixed read price for two pages and an empty page, checks each result locally and sees exact balances. The hosted publisher signs six posts, public or restricted, and stores overlapping parts at the two hosts at their exact quoted prices; the reader pages each host with the exclusive cursor, fetches within finite budgets, authenticates and opens the posts itself, never sees a post restricted to someone else and opens only public posts without its key. The reader merges both delivery modes into one newest-first view where repeated sightings are one post. Publication is a local administrative action: nothing a message, attachment or host returns can publish, sign or spend, and every read has an explicit fixed price ceiling. Message text, media types and file names are untrusted data. This is a finite loopback demonstration, not a production deployment; a node root provides feeds when node.json has hostedPublications or feeds sections, and node-ctl feed-post, feed-follow and feed-read use them (help journey). RUST_LOG controls stderr logging. Detailed example help is cargo run --locked --example feeds -- help run. Help exits with status 0, example failures use status 1 and invalid syntax uses status 2. See docs_technical/feeds/EXERCISE.md.\n",
    },
    HelpTopic {
        topic: Topic::Discovery,
        names: &["discovery"],
        label: "help discovery",
        summary: "Index and look up signed address, share and trust records at paid Discovery indexers.",
        details: "Usage: talksphere help discovery\n\nA node root whose node.json has a discovery section ({} for the profile defaults: index base and per-record price 1, lookups 1, listings 2, batches of up to 16 records and 32768 bytes, a week of retention, records valid for up to 30 days with 300 seconds of clock skew; capacity members placements, bytes, perRequester, perSigner, perKey and records) is an indexer: it publishes the cr2se.discovery offering and answers paid lookups and listings from the records it was paid to retain, the records it learned, and the identities that connected to it. Every node can request Discovery.\nA reachable server signs its address record with node-ctl discovery-publish and indexes it at other indexers; outbound-only clients publish none. A client configured with one server then finds another with discovery-resolve or discovery-lookup and connects to it by the signed endpoints, authenticating the identity; a record is a signed claim, never proof of reachability. Each paid query needs --max-spend and is checked locally before it is used; a lost reply is unknown_outcome and never retried. discovery-check runs the one free retention check of a placement this node paid for; a placement the indexer lost is reported as discovery_record_unavailable and counts as a failure.\nInvalid syntax exits with status 2, runtime failures with status 1, help with status 0. See help node-ctl, src/modules/discovery/README.md and plans/17_Discovery_module/PLAN.md.\n",
    },
    HelpTopic {
        topic: Topic::Files,
        names: &["files", "file-sharing"],
        label: "help files",
        summary: "Host, find and download immutable public shares by the hash of their manifest.",
        details: "Usage: talksphere help files\n\nA node root whose node.json has a files section ({} for the profile defaults: 16384-byte pieces, up to 4 MiB per download and per manifest, 16384 files per share, 64 catalog records per page, minimum price 1, one credit per MiB returned, catalog 1; capacity members shares and bytes, where bytes bounds only copied shares) hosts public shares through two offerings, version 1 (public-files) and version 2 (public-files-v2). Every node can download either. Hosting is not private and not permanent: any authenticated identity may buy the bytes while the host offers them.\nA host shares a local file or directory with node-ctl files-share (version 2 by default: one hash-tree root per file, so a share has no practical size limit; files are served where they are unless --copy) and publishes its signed record to Discovery indexers with files-publish; a downloader fetches by share ID from hosts it names or finds with --locate, paying each host under its own terms and asking version 2 first. Every piece is verified as it arrives (by its hash in version 1, by a range proof in version 2) and every file as a whole; interrupted downloads resume with only the missing pieces, from any host; node-ctl files shows progress; a download that does not fit the free disk space is refused when it begins; one download per share runs at a time. Extraction moves verified files into place when it can, never overwrites, follows no link, refuses names common platforms would reinterpret and executes nothing. A host that lacks a share answers share_unavailable without charge; an identity the host does not trust may run one download at a time (resource_limit, uncharged, otherwise); an unknown outcome is never retried.\nInvalid syntax exits with status 2, runtime failures with status 1, help with status 0. See help node-ctl, src/modules/file_sharing/README.md and plans/19_Large_file_sharing/PLAN.md.\n",
    },
    HelpTopic {
        topic: Topic::Computation,
        names: &[
            "computation",
            "compute",
            "compute-check",
            "compute-worker",
            "--max-ms",
            "--source",
            "--language",
            "--language-version",
            "--operation",
            "--deterministic",
        ],
        label: "help computation",
        summary: "Buy time-bounded JavaScript evaluation from trusted providers and check results locally.",
        details: "Usage: talksphere help computation\n\nA node root whose node.json has a computation section ({} for the profile defaults: JavaScript (\"javascript\", \"ECMAScript 2024\") evaluated by the built-in Boa engine, one credit per second of execution with a minimum of one, limits from 1 ms to 10 s, 64 KiB of source and of result; capacity members running (2), perIdentity (1) and memoryBytes (256 MiB per worker); minimumTrust 1) sells time-bounded evaluation of requester source (CR2SE Computation, cr2se.computation version 1). Every node can buy it. Only requesters whose local trust (node-ctl trust) reaches minimumTrust millionths are admitted; minimumTrust may be lowered to 1 but never to 0, so an unknown identity never runs code here, and paying is not enough. A refused request costs nothing. Each evaluation runs in its own worker process (the hidden command talksphere compute-worker, which reads one request on stdin and writes one reply on stdout) started without a shell, with an empty environment, an owner-only working directory, its own CPU, memory and open-file limits, and no file, network, timer or process facilities; the node kills it at the deadline. This is defence in depth, not a sandbox against a determined attacker: run computation only for identities you trust.\nActions:\n  node-ctl --node-root DIR compute --via CONTACT --max-ms N --max-spend N (--file FILE | --source TEXT) [--language L] [--language-version V]   reserve the provider's maximum price at N milliseconds (refused before anything is sent when it exceeds --max-spend), run the source once and print the record: outcome result, executionError or timeLimitReached, billedMilliseconds, the settled price and the result or diagnostic as JSON strings, never interpreted; --file reads UTF-8 source on this machine; the language defaults to javascript, ECMAScript 2024\n  node-ctl --node-root DIR compute-check --operation HEX [--deterministic]   run a kept computation again on this node with the same language and limit and compare result texts: pass when equal, fail when they differ and --deterministic says the source always gives the same result, otherwise inconclusive; the provider is not contacted or refunded, and a pass or fail is recorded as a local trust observation\nThe billed time is measured by the provider from handing the source to its worker until the result text, rounded up to whole milliseconds; a reached limit costs the maximum price, and a result longer than the provider's maximumResultBytes is a billed executionError. A worker failure, a refusal and an interrupted computation are never charged, and a computation is never run twice: a lost reply is unknown_outcome and is not retried. Exit status 0 on success, 1 on a refusal or failure, 2 on invalid syntax. See plans/20_Computation_module/PLAN.md.\n",
    },
    HelpTopic {
        topic: Topic::NodeApi,
        names: &[
            "node-api",
            "nodeApi",
            "node-api-token",
            "--client",
            "--create",
            "--revoke",
        ],
        label: "node-api-token",
        summary: "Manage Node API client tokens; the Node API lets local applications drive the node.",
        details: "Usage: talksphere node-api-token --node-root DIRECTORY --client NAME (--create FILE | --revoke)\n\nThe Node API is the standard CR2SE local interface through which an application (a UI client or an agent) drives its own node: JSON lines over TCP on a loopback address, version 1, with session-owned blobs for large values. It is off unless node.json has a nodeApi section: {\"listen\": \"127.0.0.1:PORT\" (or [::1]:PORT; any other address is refused), \"maximumBlobBytes\": N (default 67108864, at least 65536), \"sessions\": N (default 8), \"allowPrivateAddresses\": false (whether clients may reach 10/8, 172.16/12, 192.168/16, fc00::/7 and link-local peers), \"clients\": {\"NAME\": {\"spending\": N, \"perRequest\": N}}}. Loopback alone authorizes nothing: every session opens with session.open, version 1 and a client token. node-api-token --create writes a new client's random 32-byte token (padded Base64) to FILE, a new owner-only file to hand to that client, and keeps only its SHA-256 under api/ in the node root; --revoke removes the client, so its next session is refused. A running node sees both at the next session opening. Failed openings slow down. A client spends only within its allowance: each request's maximum_price must be at most perRequest and fit what is left of spending, which survives restarts; a client with no allowance can spend nothing. The node supports every version 1 operation: blob.*, connection.open/list/close/ping, board.get, service.get, service.invoke, service.check, service.offer, request.cancel and the four ledger.* operations. Limits of this node: an invocation paid with a third-party issuer's credits learns the issuer's transfer fee first and counts it within maximum_price; service.check buys evidence only for a Storage lease stored through the API, whose bytes the node keeps, and answers inconclusive (buying nothing) otherwise; service.offer fulfils only wanted Storage offerings whose largest store fits maximum_resource_price; ledger.claim.redeem also accepts an optional claim_id that the result must match; cancelling an open exchange sends a Transport CANCEL, and paid work then ends outcome_unknown because the provider may already have accepted it. Exit status 0 on success, 1 when the root or client list cannot be used, 2 on invalid syntax. See examples/node_api_client.rs and plans/21_Node_API_module/PLAN.md.\n",
    },
    HelpTopic {
        topic: Topic::Backup,
        names: &[
            "backup",
            "restore",
            "node-backup",
            "node-restore",
            "--backup",
        ],
        label: "node-backup | node-restore",
        summary: "Back up a stopped node's keys and recovery catalog, and restore it on a fresh root.",
        details: "Usage: talksphere node-backup --node-root DIRECTORY --output NEW_DIRECTORY\n       talksphere node-restore --backup DIRECTORY --node-root NEW_DIRECTORY [--config FILE]\n\nnode-backup copies a stopped node's identity keys (through Identity's protected backup), its replica data key, its lease catalog (provider IDs and contacts, lease IDs, hashes, expiries and encryption formats), the credits it owns and its trust for every issuer it knows, and its node.json into a new owner-only directory. The backup holds the node's private keys and is not encrypted: keep it as secret as the node itself. It holds no stored object, no Storage, Services or Ledger state, and no data of other families. node-restore creates a new node root with the same identity, a fresh Ledger holding the backed-up owned balances, the catalog and the configuration (or --config FILE instead), so the node can retrieve and decrypt its objects from any provider that still holds them, for example after losing its device. It refuses an existing non-empty root, an incomplete or damaged backup and a catalog or balances belonging to another identity; a failed restore leaves no public-id, so the root cannot be started. Both commands need the node stopped, because a running node locks its identity. Exit status 0 on success, 1 on failure, 2 on invalid syntax. See plans/22_Full_feature_PoC/PLAN.md.\n",
    },
    HelpTopic {
        topic: Topic::Journey,
        names: &["journey", "client-journey", "messages"],
        label: "help journey",
        summary: "Run servers and outbound-only clients: messages, pages and feeds over node roots.",
        details: "Usage: talksphere help journey\n\nA server is a node root whose node.json has the family sections it provides: messaging, hostedPublications, and for a node that accepts connections pages and feeds. Each section is {} for the profile defaults (payloads, content and resources up to 16384 bytes; one credit per 256 bytes and per 256 byte-hours) or names pricing, info and capacity members; null or absent provides nothing. Every node installs the requester side of every family and publishes its identityEncryption credential.\nA client (a phone stand-in) is a node root started with serve --node-root and --contact for each server; it never needs to accept connections. It earns a server's credits with node-ctl fulfil when the server's policy.json has credit.wanted, then spends them with the message, page and feed commands of node-ctl (help node-ctl): credential, message-send, message-inbox, message-read, message-status, message-renew, message-remove, messages, page-publish, page-get, feed-post, feed-follow, feed-unfollow, feed-read and feed-show. Every paid command needs --max-spend; a lost reply is unknown_outcome and is never retried silently. Plaintext and page files only go to the files the operator names.\nA server with wanted terms keeps the content it hosts as sealed replica items at contributing clients and restores it after losing its own copy (node-ctl replicas). Hosted Publications is version 1, accepted upstream in CR2SE 3219a71.\nInvalid syntax exits with status 2, runtime failures with status 1, help with status 0. See docs_technical/client-journey/WALKTHROUGH.md and plans/14_Client_journey/PLAN.md.\n",
    },
    HelpTopic {
        topic: Topic::PeerProtocol,
        names: &["peer-protocol"],
        label: "help peer-protocol",
        summary: "Exercise authenticated custom work and inspect Peer Protocol configuration.",
        details: "Usage: talksphere help peer-protocol | cargo run --locked --example peer -- run\n\nThe explicit two-node example uses real protected Identity, Cryptography, TCP, Board, Services and Ledger; price=7 and both remaining balances=93. Service/accounting state is volatile and cannot resume. It installs only a custom text handler; paid Storage and optional families remain separate modules. Default serve still registers no application protocol.\nExample overview: cargo run --locked --example peer -- --help; detailed configuration: cargo run --locked --example peer -- help run. No arguments show example help successfully. run is explicit permission to create temporary protected credentials and ephemeral loopback listeners; no operator store is opened.\nLibrary configuration separates Bridge framing/workers, Endpoint aggregate admission, independently installed handlers and owner authorities; absent claim keys, checks or wanted policy return unsupported. Synchronous dependencies execute on bounded workers. Durable owner recovery never retries unknown work automatically. RUST_LOG selects stderr target/level filters; payloads and private keys are excluded.\nHelp/success exits with status 0; invalid syntax exits 2; example runtime/configuration failures exit 1. See docs_technical/peer-protocol/RUNTIME.md, docs_technical/peer-protocol/NODES.md and plans/8_Peer_Protocol_module/PLAN.md.\n",
    },
    HelpTopic {
        topic: Topic::Services,
        names: &["services"],
        label: "help services",
        summary: "Exercise the local Services library with a finite custom handler.",
        details: "Usage: talksphere help services | cargo run --locked --example services\n\nThe explicit local demonstration registers a custom text handler and uses real Board and Ledger contracts; it prints price=7, remaining=93. It uses volatile stores and no sockets, keys, standard-family runtime or automatic retries. Every run starts a new demonstration; it cannot resume after process exit.\nLibrary defaults: 4096 handlers/operations, 65536 bodies/nodes, 64 quotes and 16777216 state bytes. Terminal history is retained; full capacity refuses new work. Production Linux recovery reopens protected participant stores under fresh grants and resumes original decisions, never execution.\nExample --help/-h exits with status 0; invalid example arguments exit 2 and runtime failures exit 1. This help exits 0. Production serve still registers no application protocol.\nSee src/modules/services/README.md, ACCEPTANCE.md and plans/7_Services_module/PLAN.md.\n",
    },
    HelpTopic {
        topic: Topic::Ledger,
        names: &[
            "ledger-show",
            "--ledger-store",
            "--local-identity",
            "--account",
        ],
        label: "ledger-show",
        summary: "Inspect issuer-separated accounting in an existing protected Ledger.",
        details: "Usage: talksphere ledger-show --ledger-store DIRECTORY --local-identity CR2SE_ID --account CR2SE_ID\n\nAll three options are required in the displayed order. --ledger-store selects an existing owner-only Linux Ledger directory; --local-identity is its exact expected owner; --account selects one external issuer/owner account.\nOutputs exact integer balances, available credits, trust in millionths and aggregate participant/payment statuses; currencies remain separate. Local inspection limits are 4096 accounts per view, 4096 operations, 65536 transfers/claims and 16777216 state bytes; quote capacity defaults to 64.\nInspection takes the exclusive writer lock and validates complete state; missing/corrupt/insecure stores, contention or unsupported platforms exit 1 without initializing or repairing accounting. Invalid syntax exits 2; success/help exits 0. No secrets, grants, claims, network calls or new spending are produced.\nSee plans/6_Ledger_module/PLAN.md and src/modules/ledger/README.md.\n",
    },
    HelpTopic {
        topic: Topic::Board,
        names: &[
            "board-validate",
            "board-show",
            "--board-file",
            "--board-store",
            "--publisher",
        ],
        label: "board-validate | board-show",
        summary: "Validate a public Board file or inspect a protected snapshot.",
        details: "Usage: talksphere board-validate --board-file FILE | talksphere board-show --board-store DIRECTORY --publisher CR2SE_ID\n\n--board-file selects one public UTF-8 JSON document, bounded to 1048576 bytes and depth 31.\nValidation checks Board format and exact prices, not separately supplied definitions or local publishability.\n--board-store selects an existing owner-only Linux Board directory, separate from the identity store.\n--publisher supplies its exact expected CR2SE identity; mismatch is refused. Inspection locks and validates stored documents, then prints original public Board JSON.\nNo command publishes offerings, registers services, spends credits or opens a network connection.\nInvalid syntax exits with status 2; invalid/missing/corrupt documents, contention and unsupported platforms exit with status 1; success exits with status 0.\nSee plans/5_Board_module/PLAN.md and src/modules/board/README.md.\n",
    },
    HelpTopic {
        topic: Topic::Logging,
        names: &["logging", "RUST_LOG"],
        label: "RUST_LOG",
        summary: "Filter structured operational logs on stderr.",
        details: "Usage: RUST_LOG=info talksphere serve --identity-store DIRECTORY\nRUST_LOG defaults to info; off disables logs; target filters such as talksphere=trace enable diagnosis.\nOperational logs use stderr; stdout contains intentional public CLI results. Never include secrets in diagnostics.\nHelp/version ignore logging configuration and exit with status 0; malformed filters prevent runtime startup with status 1.\n",
    },
    HelpTopic {
        topic: Topic::ServerOptions,
        names: &[
            "--listen",
            "--contact",
            "--stored-contacts",
            "--max-connections",
            "--max-streams",
            "--outbound-bytes",
            "--buffered-bytes",
            "--handshake-ms",
            "--shutdown-ms",
        ],
        label: "serve options",
        summary: "Configure listening, contacts, limits and shutdown.",
        details: "Usage: talksphere serve --identity-store DIRECTORY [OPTION VALUE]...\n\n--listen IP:PORT defaults to 127.0.0.1:0; zero selects an assigned listening port.\n--contact CONTACT repeats up to 64 times; requires a canonical ID with an IP/port, no Discovery.\nWith serve --node-root each contact is kept connected: a lost or failed connection is retried with a doubling delay from one second up to connection.reconnectMaxSeconds of policy.json (default 60), and every live connection is pinged every connection.pingSeconds (default 30) and closed when a pong takes longer than connection.pingTimeoutSeconds (default 10). Plain serve --identity-store tries each contact once.\n--stored-contacts yes|no defaults to no; yes selects the protected snapshot instead of explicit contacts.\n--max-connections COUNT defaults to 64; --max-streams COUNT defaults to 128 per connection.\n--outbound-bytes BYTES defaults to 4196096; --buffered-bytes BYTES defaults to 4521984 per stream (one 4 MiB File Sharing value plus framing; Transport has no flow control, so a stream buffers a value its consumer has not drained yet).\n--handshake-ms MILLISECONDS defaults to 10000; --shutdown-ms MILLISECONDS defaults to 5000.\nBudgets must support maximum protocol frames, durations must be positive; duplicate non-contact options are invalid.\nOptions are validated before I/O; invalid arguments exit with status 2. SIGINT/SIGTERM stop admission and drain to --shutdown-ms; a repeated signal forces closure.\n",
    },
    HelpTopic {
        topic: Topic::Identity,
        names: &["identity-init", "identity-show", "--identity-store"],
        label: "identity-init | identity-show",
        summary: "Create or inspect a protected local identity.",
        details: "Usage: talksphere identity-init --identity-store DIRECTORY | talksphere identity-show --identity-store DIRECTORY\n\nExplicit initialization installs both key pairs without overwrite; inspection never generates keys.\n--identity-store requires an explicit owner-only Linux directory; parents must exist.\nThe same --identity-store option is required by serve, which only loads existing keys.\nOutput from identity administration is only the public canonical CR2SE ID. Files are permission-protected, not encrypted.\nMissing/corrupt/insecure stores and conflicting initialization exit with status 1; invalid syntax exits with status 2.\nHelp exits with status 0. See plans/4_Transport_integration/PLAN.md.\n",
    },
    HelpTopic {
        topic: Topic::Serve,
        names: &["serve"],
        label: "serve",
        summary: "Run authenticated Transport connections (Linux).",
        details: "Usage: talksphere serve (--identity-store DIRECTORY | --node-root DIRECTORY) [OPTION VALUE]...\n\nRequesting help opens no sockets and exits with status 0.\nLoads existing protected keys; missing or inconsistent credentials never generate replacements.\nReports ready <PUBLIC_ID> <ACTUAL_ADDRESS> and verified authenticated peer IDs.\nFrame payloads remain visible; application encryption and services are separate modules.\nWithout --node-root, production registers no application protocol and unsupported OPEN requests are refused.\nWith --node-root DIRECTORY (instead of --identity-store) serve runs the minimum useful node created by node-init: it opens and recovers every durable owner, publishes the configured Storage offering, serves Peer Protocol on authenticated connections and accepts local node-ctl requests on the owner-only control.sock. --stored-contacts is not supported with --node-root; SIGINT/SIGTERM let accepted work drain before stopping. See help node-init and help node-ctl.\nUse talksphere help --listen for contacts, defaults, limits and timeouts.\nSIGINT/SIGTERM stop admission and drain; repeated signals force remaining connections closed.\nInvalid syntax exits with status 2, startup/runtime failure with status 1, normal shutdown with status 0.\nSee plans/4_Transport_integration/PLAN.md and docs_technical/transport-integration/ACCEPTANCE.md.\n",
    },
    HelpTopic {
        topic: Topic::Help,
        names: &["help", "--help", "-h"],
        label: "help [TOPIC], -h, --help",
        summary: "Show the overview or detailed topic help.",
        details: "Usage: talksphere --help | talksphere -h | talksphere help [TOPIC]\n\n\
                  With no arguments, or with --help, -h or help alone, show the overview.\n\
                  Use 'talksphere help <topic>' for details on any command or option.\n\
                  Topics accept option spellings: 'talksphere help --version' and\n\
                  'talksphere help version' show the same details.\n\
                  Use 'talksphere serve --help' for command-specific help.\n\
                  Help exits with status 0 and does not start the server. Unknown topics\n\
                  and unsupported argument combinations exit with status 2.\n",
    },
    HelpTopic {
        topic: Topic::Version,
        names: &["version", "--version", "-V"],
        label: "-V, --version",
        summary: "Print the TalkSphere application version.",
        details: "Usage: talksphere --version | talksphere -V\n\n\
                  Print 'talksphere <version>' from the Cargo package metadata and exit\n\
                  with status 0. This is the application version, not a CR2SE protocol\n\
                  version or a claim of conformance. The server is not started.\n\
                  This option takes no value and must be used on its own.\n",
    },
];

// Resolve documented aliases without guessing unsupported options.
pub(super) fn find_topic(name: &str) -> Option<Topic> {
    tracing::trace!(function = "help::find_topic", "Resolving a help topic");
    TOPICS
        .iter()
        .find(|entry| entry.names.contains(&name))
        .map(|entry| entry.topic)
}

// Render the shared overview or full topic with usage and exit behavior.
pub(super) fn render(topic: Topic) -> String {
    tracing::trace!(function = "help::render", "Rendering discoverable CLI help");
    if let Some(entry) = TOPICS.iter().find(|entry| entry.topic == topic) {
        return format!("{}\n\n{}", entry.summary, entry.details);
    }

    let mut overview = format!(
        "TalkSphere {} - Rust server and proof of concept for CR2SE\n\
         Protocol: https://github.com/beothorn/CR2SE\n\
         Status: authenticated Transport server available on Linux; Peer Protocol library and explicit custom-node example available; minimum useful paid Storage node via node-init, serve --node-root and node-ctl; client journey (messages, pages, feeds) via node roots and node-ctl.\n\n\
         Usage: talksphere [COMMAND | OPTION]\n\n\
         Commands and options:\n",
        env!("CARGO_PKG_VERSION")
    );
    for entry in TOPICS {
        overview.push_str(&format!("  {:<28} {}\n", entry.label, entry.summary));
    }
    let names: Vec<_> = TOPICS.iter().map(|entry| entry.names[0]).collect();
    overview.push_str(&format!(
        "\nDetailed help: talksphere help <topic>\n\
         Topics: {} (option spellings also work).\n\
         Examples: talksphere help serve | talksphere help --version\n",
        names.join(", ")
    ));
    overview
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overview_lists_all_topics_and_how_to_get_details() {
        let overview = render(Topic::Overview);
        assert!(overview.contains("talksphere help <topic>"));
        assert!(overview.contains(
            "authenticated Transport server available on Linux; Peer Protocol library and explicit custom-node example available; minimum useful paid Storage node via node-init, serve --node-root and node-ctl; client journey (messages, pages, feeds) via node roots and node-ctl"
        ));
        for entry in TOPICS {
            assert!(overview.contains(entry.label));
            assert!(overview.contains(entry.summary));
        }
    }

    // Serve help distinguishes configured authenticated startup from a missing identity selection.
    #[test]
    fn serve_help_explains_protected_startup_and_integration_evidence() {
        let details = render(Topic::Serve);
        assert!(details.contains("existing protected keys"));
        assert!(details.contains("plans/4_Transport_integration/PLAN.md"));
        assert!(details.contains("ACCEPTANCE.md"));
        assert!(details.contains("never generate replacements"));
        assert!(details.contains("unsupported OPEN"));
    }

    // Every detailed topic preserves discoverable usage and exit behavior.
    #[test]
    fn detailed_topics_explain_usage_and_exit_behavior() {
        for entry in TOPICS {
            let details = render(entry.topic);
            assert!(details.contains("Usage:"));
            assert!(details.contains("status"));
            assert!(details.len() > entry.summary.len());
        }
    }
}
