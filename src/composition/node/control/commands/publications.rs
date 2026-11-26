//! Page and feed commands: publish a page or a feed post at several hosts, read pages and feeds from several sources, and
//! keep the follow list and merged feed view.
//!
//! Callers: the control dispatch. A publisher that only dials out stores signed publications at hosts (Hosted Publications);
//! a reachable node may also post to its own direct feed. Readers verify every signature, binding, size and hash locally and
//! never trust a host's listing: a host can withhold or serve an older version, never forge one. Each paid step is bounded
//! by the family's exact price and by the command's total `maximum` per source; a stored publication is cataloged before the
//! reply. Page and post content is untrusted: it is returned as bytes for the control client to write to files, never
//! interpreted here.
use super::{Handler, families::hosted_error, hex, now, unavailable};
use crate::{
    composition::{
        messaging::SystemRandom,
        node::{
            client::{
                follows::{Cursor, Seen},
                placements::{Family, Placement, Role},
            },
            control::protocol::{Code, ControlError, Request, unhex},
        },
    },
    modules::{
        hosted_publications::{
            codec::{self, Response},
            ids::PublicationId,
            latest,
            metadata::{Kind, Publication},
            operation::{GetRequest, ListOutput, ListRequest, StoreRequest},
            verify::Bounds,
        },
        identity::{
            api::{Contact, IdentityId},
            contact, text,
        },
        messaging::credential,
        pages::{
            self,
            hosted::{Audience, PageDraft, Reader, Resource},
            media::MediaType,
            path::CanonicalPath,
        },
        public_feeds::{
            self,
            hosted::{Opening, PostDraft},
            hosted_reader::{Budget, Host, read_hosts},
            publisher::Draft,
            selector::ReadRequest,
            service::codec as feed_codec,
            terms::Limits,
        },
    },
};
use serde_json::{Value, json};
use std::{cell::Cell, time::Instant};

/// Most resources one page may carry in this profile.
const MAXIMUM_PAGE_RESOURCES: usize = 32;
/// Most post body bytes accepted from the operator.
const MAXIMUM_BODY_BYTES: usize = 4096;
/// Most posts examined per host or direct feed in one read.
const READ_ENTRIES: usize = 64;

impl Handler {
    /// Dispatch one page or feed command and journal its outcome.
    pub(super) fn publication_operation(&self, request: &Request) -> Result<Value, ControlError> {
        tracing::trace!("Running a page or feed command");
        let start = Instant::now();
        let result = match request.op.as_str() {
            "page-publish" => self.page_publish(request, start),
            "page-get" => self.page_get(request, start),
            "feed-post" => self.feed_post(request, start),
            "feed-follow" => self.feed_follow(request),
            "feed-unfollow" => self.feed_unfollow(request),
            "feed-read" => self.feed_read(request, start),
            _ => Ok(self.feed_show()),
        };
        self.note(request, None, &result);
        result
    }

    // Build one signed page snapshot from the operator's resources and store it at every host, resources first.
    fn page_publish(&self, request: &Request, start: Instant) -> Result<Value, ControlError> {
        tracing::trace!("Publishing a page at several hosts");
        let resources = page_resources(request)?;
        let hosts = self.contacts(request, "via")?;
        let retention = request.u64("retentionSeconds")?;
        let maximum = request.u64("maximum")?;
        let published_at = now();
        let draft = PageDraft {
            sequence: request.optional_u64("sequence")?.unwrap_or(published_at),
            published_at,
            audience: self.audience(request)?,
            resources,
        };
        let built = pages::hosted::build(
            self.owners.authority.as_ref(),
            draft,
            MAXIMUM_PAGE_RESOURCES,
            &SystemRandom,
        )
        .map_err(|_| ControlError::new(Code::Invalid, "the page breaks a page rule or bound"))?;
        let mut publications = built.resources.clone();
        publications.push(built.page.clone());
        let results: Vec<Value> = hosts
            .iter()
            .map(|host| {
                self.store_all(host, &publications, retention, maximum, start).unwrap_or_else(|e| {
                    json!({"host": text::format(host.expected_id), "error": e.code.name(), "message": e.message})
                })
            })
            .collect();
        let metadata = &built.page.metadata;
        Ok(json!({
            "publicationId": hex(&metadata.publication_id.0), "sequence": metadata.sequence,
            "resources": built.resources.len(), "hosts": results,
        }))
    }

    // Store every publication at one host within one total bound, cataloging each placement before going on.
    fn store_all(
        &self,
        host: &Contact,
        publications: &[Publication],
        retention: u64,
        maximum: u64,
        start: Instant,
    ) -> Result<Value, ControlError> {
        tracing::trace!("Storing publications at one host");
        let remote = self.hosted_remote(host, start)?;
        let mut spent = 0u64;
        for publication in publications {
            let request = StoreRequest {
                publication: publication.clone(),
                retention_seconds: retention,
            };
            let (plan, price) = remote.store(&request).map_err(hosted_error)?;
            let (output, charged, _) =
                self.paid(host, plan, price, maximum.saturating_sub(spent), start)?;
            let Response::Store(stored, _) =
                codec::parse_response(&output).map_err(hosted_error)?
            else {
                return Err(ControlError::new(
                    Code::Refused,
                    "the host returned no store result",
                ));
            };
            spent += charged;
            self.owners
                .client
                .placements
                .put(Placement {
                    family: Family::Hosted,
                    role: Role::Publisher,
                    provider: host.expected_id,
                    contact: contact::format(*host).unwrap_or_default(),
                    placement: stored.placement_id.0,
                    item: stored.publication_id.0,
                    peer: None,
                    size: publication.metadata.content_size,
                    accepted_at: stored.accepted_at,
                    expires_at: stored.expires_at,
                    last_checked: None,
                    ended: false,
                })
                .map_err(|_| unavailable("the client placement catalog"))?;
        }
        Ok(
            json!({"host": text::format(host.expected_id), "stored": publications.len(), "price": spent}),
        )
    }

    // The audience a request names: public, or the readers whose credentials verify, in ascending identity order.
    fn audience(&self, request: &Request) -> Result<Audience, ControlError> {
        tracing::trace!("Resolving a publication audience");
        let Some(readers) = request.params.get("readers") else {
            return Ok(Audience::Public);
        };
        let list = readers
            .as_array()
            .filter(|l| !l.is_empty() && l.len() <= 16)
            .ok_or_else(|| {
                ControlError::new(Code::Invalid, "readers must be one to sixteen credentials")
            })?;
        let mut keys = Vec::new();
        for document in list {
            let bytes = document.as_str().and_then(unhex).ok_or_else(|| {
                ControlError::new(Code::Invalid, "a reader credential is malformed")
            })?;
            let value: Value = serde_json::from_slice(&bytes)
                .map_err(|_| ControlError::new(Code::Invalid, "a reader credential is not JSON"))?;
            let id = value["identity"]
                .as_str()
                .and_then(|t| text::parse(t).ok())
                .ok_or_else(|| {
                    ControlError::new(Code::Invalid, "a reader credential names no identity")
                })?;
            let key = credential::find_recipient_key(&value, id)
                .ok()
                .flatten()
                .ok_or_else(|| {
                    ControlError::new(Code::Refused, "a reader credential does not verify")
                })?;
            keys.push((id, key.x25519_public_key));
        }
        keys.sort_by_key(|(id, _)| id.0);
        keys.dedup_by_key(|(id, _)| id.0);
        Ok(Audience::Restricted(keys))
    }

    // Read the best verified page of a publisher across hosts and return its resources for the control client to write.
    fn page_get(&self, request: &Request, start: Instant) -> Result<Value, ControlError> {
        tracing::trace!("Reading a page from several hosts");
        let publisher = publisher(request)?;
        let hosts = self.contacts(request, "via")?;
        let maximum = request.u64("maximum")?;
        let key = self.own_key();
        let reader = Reader {
            bounds: Bounds::default(),
            maximum_resources: MAXIMUM_PAGE_RESOURCES,
            key: key.map(|k| {
                (
                    self.owners.authority.as_ref()
                        as &dyn crate::modules::messaging::encryption::PersistentAgreement,
                    k,
                )
            }),
        };
        let readers: Vec<HostReader<'_>> = hosts
            .iter()
            .map(|h| HostReader::new(self, h, maximum, start))
            .collect();
        // Each host's newest listed page, verified; the best-known version is the greatest verified sequence.
        let mut candidates = Vec::new();
        let mut failures = Vec::new();
        for host in &readers {
            match host.newest_page(publisher, &reader) {
                Ok(Some(publication)) => candidates.push(publication),
                Ok(None) => {}
                Err(e) => failures.push(
                    json!({"host": text::format(host.contact.expected_id), "error": e.code.name()}),
                ),
            }
        }
        let selection =
            latest::select_latest(publisher, Kind::Page, &candidates, Bounds::default())
                .map_err(hosted_error)?;
        let manifest = selection
            .best
            .as_ref()
            .ok_or_else(|| ControlError::new(Code::Denied, "no host supplied a verified page"))?;
        let fetch = Fetched { hosts: &readers };
        let page = pages::hosted::assemble(manifest, publisher, &reader, &fetch).map_err(|_| {
            ControlError::new(
                Code::Refused,
                "the page manifest did not verify for this reader",
            )
        })?;
        let resources: serde_json::Map<String, Value> = page
            .resources
            .values()
            .map(|r| (r.path.as_str().to_string(), json!(hex(&r.content))))
            .collect();
        Ok(json!({
            "publisher": text::format(publisher), "sequence": page.sequence,
            "publicationId": hex(&page.publication_id.0), "complete": page.is_complete(),
            "equivocating": selection.is_equivocating(),
            "missing": page.missing.iter().map(|p| p.as_str()).collect::<Vec<_>>(),
            "rejected": page.rejected.iter().map(|p| p.as_str()).collect::<Vec<_>>(),
            "resources": resources, "failures": failures,
            "spent": readers.iter().map(|h| h.spent.get()).sum::<u64>(),
        }))
    }

    // Post one signed message: to this node's own direct feed, or as a hosted publication at every host.
    fn feed_post(&self, request: &Request, start: Instant) -> Result<Value, ControlError> {
        tracing::trace!("Posting to a feed");
        let body = String::from_utf8(request.bytes("body", MAXIMUM_BODY_BYTES * 2)?)
            .map_err(|_| ControlError::new(Code::Invalid, "the body must be UTF-8 text"))?;
        if body.is_empty() || body.len() > MAXIMUM_BODY_BYTES {
            return Err(ControlError::new(
                Code::Invalid,
                "the body must be between 1 and 4096 bytes",
            ));
        }
        if request.params.get("direct").is_some() {
            let (_, publisher) = self.owners.direct.feed_store.as_ref().ok_or_else(|| {
                ControlError::new(Code::Refused, "this node serves no direct feed")
            })?;
            let message = publisher
                .publish(Draft {
                    body,
                    attachments: Vec::new(),
                    published_at: None,
                })
                .map_err(|_| ControlError::new(Code::Refused, "the feed refused the message"))?;
            return Ok(
                json!({"messageId": hex(&message.content.message_id), "publishedAt": message.content.published_at, "direct": true}),
            );
        }
        let hosts = self.contacts(request, "via")?;
        let published_at = now();
        let draft = PostDraft {
            body,
            attachments: Vec::new(),
            published_at,
            sequence: request.optional_u64("sequence")?.unwrap_or(published_at),
            audience: match self.audience(request)? {
                Audience::Public => public_feeds::hosted::Audience::Public,
                Audience::Restricted(readers) => {
                    public_feeds::hosted::Audience::Restricted(readers)
                }
            },
        };
        let post = public_feeds::hosted::build_post(
            self.owners.authority.as_ref(),
            draft,
            &Limits::profile(),
            &SystemRandom,
        )
        .map_err(|_| ControlError::new(Code::Invalid, "the post breaks a feed rule or bound"))?;
        let (retention, maximum) = (request.u64("retentionSeconds")?, request.u64("maximum")?);
        let results: Vec<Value> = hosts
            .iter()
            .map(|host| {
                self.store_all(host, std::slice::from_ref(&post), retention, maximum, start).unwrap_or_else(|e| {
                    json!({"host": text::format(host.expected_id), "error": e.code.name(), "message": e.message})
                })
            })
            .collect();
        Ok(
            json!({"messageId": hex(&post.metadata.publication_id.0), "publishedAt": published_at, "hosts": results}),
        )
    }

    // Follow a publisher at its direct feed and/or the hosts holding its posts.
    fn feed_follow(&self, request: &Request) -> Result<Value, ControlError> {
        tracing::trace!("Following a feed");
        let publisher = publisher(request)?;
        let direct = request
            .optional_text("direct")?
            .map(|t| -> Result<String, ControlError> {
                super::peer::parse_contact(t).map(|c| contact::format(c).unwrap_or_default())
            })
            .transpose()?;
        let hosts = match request.optional_text("hosts")? {
            Some(_) => self
                .contacts(request, "hosts")?
                .iter()
                .map(|c| contact::format(*c).unwrap_or_default())
                .collect(),
            None => Vec::new(),
        };
        if direct.is_none() && hosts.is_empty() {
            return Err(ControlError::new(
                Code::Invalid,
                "give a direct contact, hosts, or both",
            ));
        }
        let follow = self
            .owners
            .client
            .follows
            .follow(publisher, direct, hosts)
            .map_err(|_| ControlError::new(Code::Limit, "the follow list is full"))?;
        Ok(
            json!({"publisher": text::format(follow.publisher), "direct": follow.direct, "hosts": follow.hosts}),
        )
    }

    // Stop following a publisher and forget its posts.
    fn feed_unfollow(&self, request: &Request) -> Result<Value, ControlError> {
        tracing::trace!("Unfollowing a feed");
        let publisher = publisher(request)?;
        let removed = self
            .owners
            .client
            .follows
            .unfollow(publisher)
            .map_err(|_| unavailable("the follow list"))?;
        Ok(json!({"publisher": text::format(publisher), "unfollowed": removed}))
    }

    // Read every followed source within its bound, record verified posts durably, and return the merged view.
    fn feed_read(&self, request: &Request, start: Instant) -> Result<Value, ControlError> {
        tracing::trace!("Reading the followed feeds");
        let maximum = request.u64("maximum")?;
        let mut sources = Vec::new();
        for follow in self.owners.client.follows.list() {
            let publisher = follow.publisher;
            if let Some(direct) = &follow.direct {
                sources.push(self.read_direct(publisher, direct, maximum, start));
            }
            if !follow.hosts.is_empty() {
                sources.push(self.read_hosted(publisher, &follow.hosts, maximum, start));
            }
        }
        let mut view = self.feed_show();
        view["sources"] = Value::Array(sources);
        Ok(view)
    }

    // Read one page of a direct feed and record its verified messages.
    fn read_direct(
        &self,
        publisher: IdentityId,
        direct: &str,
        maximum: u64,
        start: Instant,
    ) -> Value {
        tracing::trace!("Reading a direct feed");
        let attempt = || -> Result<usize, ControlError> {
            let server = super::peer::parse_contact(direct)?;
            if server.expected_id != publisher {
                return Err(ControlError::new(
                    Code::Invalid,
                    "a direct feed contact must be the publisher itself",
                ));
            }
            let remote = self.feed_remote(&server, start)?;
            let limit = remote
                .terms()
                .limits
                .maximum_results
                .min(READ_ENTRIES as u32);
            let request = ReadRequest::latest(limit);
            let (plan, price) = remote
                .read(&request)
                .map_err(|_| ControlError::new(Code::Invalid, "the read request is not valid"))?;
            let (output, _, _) = self.paid(&server, plan, price, maximum, start)?;
            let read = feed_codec::parse_output(&output)
                .map_err(|_| ControlError::new(Code::Refused, "the feed page is not valid"))?;
            let seen: Vec<Seen> = read
                .messages
                .iter()
                .filter_map(|m| m.content.canonical_bytes(&Limits::profile()).ok())
                .map(|canonical| Seen {
                    canonical,
                    first_seen: now(),
                })
                .collect();
            let count = seen.len();
            let after = read
                .messages
                .first()
                .map(|m| (m.content.published_at, m.content.message_id));
            self.owners
                .client
                .follows
                .record(
                    publisher,
                    seen,
                    Cursor {
                        source: publisher,
                        after,
                    },
                )
                .map_err(|_| unavailable("the follow list"))?;
            Ok(count)
        };
        match attempt() {
            Ok(count) => {
                json!({"publisher": text::format(publisher), "source": "direct", "posts": count})
            }
            Err(e) => {
                json!({"publisher": text::format(publisher), "source": "direct", "error": e.code.name(), "message": e.message})
            }
        }
    }

    // Read a publisher's hosted posts from every host, independently, and record the verified ones.
    fn read_hosted(
        &self,
        publisher: IdentityId,
        hosts: &[String],
        maximum: u64,
        start: Instant,
    ) -> Value {
        tracing::trace!("Reading a hosted feed");
        let contacts: Vec<Contact> = hosts
            .iter()
            .filter_map(|h| super::peer::parse_contact(h).ok())
            .collect();
        let readers: Vec<HostReader<'_>> = contacts
            .iter()
            .map(|h| HostReader::new(self, h, maximum, start))
            .collect();
        let refs: Vec<&dyn Host> = readers.iter().map(|r| r as &dyn Host).collect();
        let key = self.own_key();
        let opening = Opening {
            bounds: Bounds::default(),
            limits: Limits::profile(),
            key: key.map(|k| {
                (
                    self.owners.authority.as_ref()
                        as &dyn crate::modules::messaging::encryption::PersistentAgreement,
                    k,
                )
            }),
        };
        let budget = Budget {
            page_size: 16,
            maximum_pages: 4,
            maximum_entries: READ_ENTRIES,
            maximum_fetch_bytes: 1_048_576,
        };
        let feed = read_hosts(&refs, publisher, &opening, &budget);
        let seen: Vec<Seen> = feed
            .posts
            .iter()
            .map(|p| Seen {
                canonical: p.canonical.clone(),
                first_seen: now(),
            })
            .collect();
        let count = seen.len();
        let newest = feed.posts.first().map(|p| (p.sequence, p.publication_id.0));
        let recorded = self.owners.client.follows.record(
            publisher,
            seen,
            Cursor {
                source: contacts.first().map_or(publisher, |c| c.expected_id),
                after: newest,
            },
        );
        json!({
            "publisher": text::format(publisher), "source": "hosted", "posts": count,
            "sequenceConflicts": feed.sequence_conflicts,
            "failedHosts": feed.hosts.iter().filter(|h| h.is_err()).count(),
            "recorded": recorded.is_ok(),
            "spent": readers.iter().map(|h| h.spent.get()).sum::<u64>(),
        })
    }

    // The merged view of every followed feed, from the local record only.
    fn feed_show(&self) -> Value {
        tracing::trace!("Showing the merged feed view");
        let view = self.owners.client.follows.view();
        json!({
            "following": self.owners.client.follows.list().iter().map(|f| text::format(f.publisher)).collect::<Vec<_>>(),
            "posts": view.posts.iter().map(|p| json!({
                "publisher": text::format(p.publisher), "messageId": hex(&p.content.message_id),
                "publishedAt": p.content.published_at, "body": p.content.body,
                "attachments": p.content.attachments.iter().map(|a| a.display_name()).collect::<Vec<_>>(),
                "sightings": p.sightings,
            })).collect::<Vec<_>>(),
            "conflicts": view.conflicts.iter().map(|(publisher, id)| json!({"publisher": text::format(*publisher), "messageId": hex(id)})).collect::<Vec<_>>(),
        })
    }

    // This node's own X25519 public key, which opens restricted publications addressed to it.
    fn own_key(&self) -> Option<[u8; 32]> {
        tracing::trace!("Reading the node's own encryption key");
        let field = self.owners.authority.encryption_credential()?;
        credential::find_recipient_key(&json!({"identityEncryption": field}), self.owners.local)
            .ok()
            .flatten()
            .map(|k| k.x25519_public_key)
    }
}

// The publisher a request names.
fn publisher(request: &Request) -> Result<IdentityId, ControlError> {
    tracing::trace!("Parsing a publisher identity");
    text::parse(request.text("publisher")?)
        .map_err(|_| ControlError::new(Code::Invalid, "publisher must be a canonical CR2SE ID"))
}

// The page resources a request carries as `{path: hex}`, each with a media type from its extension.
fn page_resources(request: &Request) -> Result<Vec<Resource>, ControlError> {
    tracing::trace!("Reading page resources from a request");
    let invalid = |m: &str| ControlError::new(Code::Invalid, m.to_string());
    let map = request
        .params
        .get("resources")
        .and_then(Value::as_object)
        .filter(|m| !m.is_empty() && m.len() <= MAXIMUM_PAGE_RESOURCES)
        .ok_or_else(|| invalid("a page needs one to thirty-two resources"))?;
    map.iter()
        .map(|(path, data)| {
            let content = data
                .as_str()
                .and_then(unhex)
                .ok_or_else(|| invalid("a resource is malformed"))?;
            let canonical = CanonicalPath::parse(path.as_bytes())
                .map_err(|_| invalid("a resource path is not canonical"))?;
            let media = media_type(&canonical)
                .map_err(|_| invalid("a resource media type is not valid"))?;
            Ok(Resource {
                path: canonical,
                media_type: media,
                content,
            })
        })
        .collect()
}

// A media type from a path's extension; the root is HTML and unknown extensions are opaque bytes.
fn media_type(path: &CanonicalPath) -> Result<MediaType, pages::error::Error> {
    tracing::trace!("Choosing a media type from a path");
    if path.is_root() {
        return MediaType::parse("text/html");
    }
    let extension = path
        .as_str()
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase());
    let name = match extension.as_deref() {
        Some("html" | "htm") => "text/html",
        Some("css") => "text/css",
        Some("txt") => "text/plain",
        Some("json") => "application/json",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("svg") => "image/svg+xml",
        _ => return Ok(MediaType::octet_stream()),
    };
    MediaType::parse(name)
}

// One host as the readers see it: paid lists and gets over the node's link, within one total bound.
struct HostReader<'a> {
    handler: &'a Handler,
    contact: &'a Contact,
    maximum: u64,
    start: Instant,
    spent: Cell<u64>,
}

impl<'a> HostReader<'a> {
    fn new(handler: &'a Handler, contact: &'a Contact, maximum: u64, start: Instant) -> Self {
        Self {
            handler,
            contact,
            maximum,
            start,
            spent: Cell::new(0),
        }
    }

    // Run one hosted plan, counting what it cost against this host's bound.
    fn run(
        &self,
        plan: crate::modules::peer_protocol::engine::endpoint::requests::Plan,
        price: u64,
    ) -> Result<Response, ControlError> {
        let (output, charged, _) = self.handler.paid(
            self.contact,
            plan,
            price,
            self.maximum.saturating_sub(self.spent.get()),
            self.start,
        )?;
        self.spent.set(self.spent.get() + charged);
        codec::parse_response(&output).map_err(hosted_error)
    }

    // The newest listed page of `publisher` at this host, fetched and verified, or `None` when it lists none.
    fn newest_page(
        &self,
        publisher: IdentityId,
        reader: &Reader<'_>,
    ) -> Result<Option<Publication>, ControlError> {
        let page = Host::list(
            self,
            ListRequest {
                publisher_id: publisher,
                kind: Kind::Page,
                before: None,
                limit: 1,
            },
        )
        .map_err(|_| ControlError::new(Code::Unavailable, "the host listing failed"))?;
        let Some(entry) = page.entries.first() else {
            return Ok(None);
        };
        let publication = Host::get(
            self,
            GetRequest {
                publisher_id: publisher,
                publication_id: entry.publication_id,
                maximum_bytes: entry.content_size,
            },
        )
        .map_err(|_| ControlError::new(Code::Unavailable, "the host get failed"))?;
        Ok(publication.filter(|p| pages::hosted::manifest_of(p, publisher, reader).is_ok()))
    }
}

impl Host for HostReader<'_> {
    // One paid list page.
    fn list(&self, request: ListRequest) -> Result<ListOutput, public_feeds::error::Error> {
        tracing::trace!("Listing at a host");
        let remote = self
            .handler
            .hosted_remote(self.contact, self.start)
            .map_err(|_| public_feeds::error::Error::Unavailable)?;
        let (plan, price) = remote.list(request);
        match self.run(plan, price) {
            Ok(Response::List(page, _)) => Ok(page),
            _ => Err(public_feeds::error::Error::Unavailable),
        }
    }

    // One paid get bounded by the size the listing stated; any refusal is an omission, not a failure of the whole read.
    fn get(&self, request: GetRequest) -> Result<Option<Publication>, public_feeds::error::Error> {
        tracing::trace!("Getting from a host");
        let Ok(remote) = self.handler.hosted_remote(self.contact, self.start) else {
            return Ok(None);
        };
        let Ok((plan, price)) = remote.get(request, request.maximum_bytes) else {
            return Ok(None);
        };
        match self.run(plan, price) {
            Ok(Response::Get(got, _)) => Ok(Some(got.publication)),
            _ => Ok(None),
        }
    }
}

// Resources fetched on demand from the hosts in order; the first host that supplies one wins.
struct Fetched<'a, 'b> {
    hosts: &'a [HostReader<'b>],
}

impl pages::hosted::Fetch for Fetched<'_, '_> {
    fn publication(
        &self,
        publisher: IdentityId,
        id: PublicationId,
    ) -> Result<Option<Publication>, pages::error::Error> {
        tracing::trace!("Fetching a page resource from the hosts");
        for host in self.hosts {
            let request = GetRequest {
                publisher_id: publisher,
                publication_id: id,
                maximum_bytes: Bounds::default().maximum_content_bytes,
            };
            if let Ok(Some(publication)) = Host::get(host, request) {
                return Ok(Some(publication));
            }
        }
        Ok(None)
    }
}
