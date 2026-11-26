//! The publisher-served families in a node: its own page (`cr2se.page`) and its own feed (`cr2se.open-social-messaging`),
//! served only when `node.json` configures them, with the reader clients installed on every node.
//!
//! Callers: owner opening. A node that serves them must accept connections, because the publisher is the provider; a phone
//! publishes through Hosted Publications instead and installs only the readers. The page is read from the confined
//! directory `pages/site/` in the node root (`/` is `index.html`); the feed is the durable feed under `feeds/feed/`, written
//! only by the node's own [`FeedPublisher`]. Both providers journal their staged results under their family directory;
//! unfinished feed reads resume ([`Installed::resume`]) before the Board publishes, and page results are rebuilt from their
//! journal on demand. Dependencies: the Static Pages and Public Feeds modules' public contracts and the node authority.
use super::config::{Family, Section};
use crate::{
    composition::{
        messaging::{SystemClock, SystemRandom},
        node::{authority::NodeAuthority, owners::Runtime},
    },
    modules::{
        hosted_publications::journal::Journal,
        pages::service::{
            client::Client as PageClient, provider::PageProvider,
            standard::Catalogue as PageCatalogue, store::DirectoryPages,
        },
        public_feeds::{
            publisher::Publisher as FeedPublisher,
            service::{
                client::Client as FeedClient, provider::FeedProvider, recovery,
                standard::Catalogue as FeedCatalogue,
            },
            store::FeedStore,
            terms::Terms as FeedTerms,
        },
        services::{self, value::Budget},
    },
};
use std::{path::Path, sync::Arc};

/// Retained journal entries of finished page and feed reads.
const JOURNAL_ENTRIES: usize = 256;

/// What a node installed for its own page and feed.
pub struct Installed {
    /// The page provider, present only when the node serves its page.
    pub page: Option<Arc<PageProvider>>,
    /// The directory the page is served from, present with the page provider.
    pub site: Option<std::path::PathBuf>,
    /// The feed provider, present only when the node serves its feed.
    pub feed: Option<Arc<FeedProvider>>,
    /// The durable feed and the only tool that adds to it, present with the feed provider.
    pub feed_store: Option<(Arc<FeedStore>, Arc<FeedPublisher>)>,
}

/// Everything direct-family composition needs from owner opening.
pub struct Inputs<'a> {
    /// The `pages` family directory in the node root.
    pub pages_dir: &'a Path,
    /// The `feeds` family directory in the node root.
    pub feeds_dir: &'a Path,
    /// The node authority, which signs feed messages.
    pub authority: Arc<dyn NodeAuthority>,
    /// The pinned Page catalogue.
    pub pages: &'a PageCatalogue,
    /// The pinned Public Feeds catalogue.
    pub feeds: &'a FeedCatalogue,
    /// Value bounds of every result.
    pub budget: Budget,
}

/// Open and register the page and feed families. Each provider is installed only when its section is present; both readers
/// are always registered.
/// # Errors
/// A message naming the family and stage when a store, journal, terms or registration fails; nothing is published.
pub fn install(
    pages: Option<&Section>,
    feeds: Option<&Section>,
    inputs: Inputs<'_>,
    registry: &services::registry::Registry,
    context: &services::contract::Context<'_>,
) -> Result<Installed, String> {
    tracing::trace!("Installing the publisher-served page and feed families");
    let local = inputs.authority.identity();
    let definition = |family: Family, section: Option<&Section>| {
        let section = section
            .cloned()
            .unwrap_or_else(|| Section::defaults(family));
        let failed = || format!("the {} definition failed", family.section());
        let offering = section.offering(local).map_err(|_| failed())?;
        Ok::<_, String>((
            offering.clone(),
            match family {
                Family::Pages => inputs.pages.definition(&offering).map_err(|_| failed())?,
                _ => inputs.feeds.definition(&offering).map_err(|_| failed())?,
            },
        ))
    };

    let (page_offering, page_definition) = definition(Family::Pages, pages)?;
    let mut installed = Installed {
        page: None,
        site: None,
        feed: None,
        feed_store: None,
    };
    if pages.is_some() {
        let failed = |stage: &str| format!("Page {stage} failed");
        let maximum = page_offering.source["info"]["maximumResourceBytes"]
            .as_u64()
            .ok_or_else(|| failed("terms"))?;
        let site = inputs.pages_dir.join("site");
        create_private_dir(&site).map_err(|_| failed("site directory"))?;
        let provider = PageProvider::new(
            local,
            Arc::new(DirectoryPages::new(site.clone(), maximum)),
            Journal::open(&inputs.pages_dir.join("journal"), JOURNAL_ENTRIES)
                .map_err(|_| failed("journal"))?,
            Arc::new(SystemRandom),
            inputs.budget,
            inputs.budget.bytes,
        )
        .map_err(|_| failed("provider"))?;
        installed.page = Some(Arc::new(provider));
        installed.site = Some(site);
    }
    let page_client = PageClient::new(page_definition, inputs.pages, inputs.budget)
        .map_err(|_| "Page reader failed".to_string())?;
    registry
        .register(
            context,
            Arc::new(page_client),
            installed
                .page
                .as_ref()
                .map(|p| -> Arc<dyn services::handler::Provider> { p.clone() }),
        )
        .map_err(|_| "Page registration failed".to_string())?;

    let (feed_offering, feed_definition) = definition(Family::Feeds, feeds)?;
    if let Some(section) = feeds {
        let failed = |stage: &str| format!("feed {stage} failed");
        let terms = FeedTerms::parse(&feed_offering).map_err(|_| failed("terms"))?;
        create_private_dir(inputs.feeds_dir).map_err(|_| failed("directory"))?;
        let messages = section
            .capacity("messages")
            .and_then(|n| usize::try_from(n).ok())
            .ok_or_else(|| failed("capacity"))?;
        let store = Arc::new(
            FeedStore::open(
                &inputs.feeds_dir.join("feed"),
                local,
                terms.limits,
                messages,
            )
            .map_err(|_| failed("store"))?,
        );
        let publisher = FeedPublisher::new(
            inputs.authority.clone(),
            Arc::new(SystemRandom),
            Arc::new(SystemClock),
            store.clone(),
        )
        .map_err(|_| failed("publisher"))?;
        let provider = FeedProvider::new(
            local,
            store.clone(),
            Journal::open(&inputs.feeds_dir.join("journal"), JOURNAL_ENTRIES)
                .map_err(|_| failed("journal"))?,
            Arc::new(SystemRandom),
            inputs.budget,
            inputs.budget.bytes,
        )
        .map_err(|_| failed("provider"))?;
        installed.feed = Some(Arc::new(provider));
        installed.feed_store = Some((store, Arc::new(publisher)));
    }
    let feed_client = FeedClient::new(feed_definition, inputs.feeds, inputs.budget)
        .map_err(|_| "feed reader failed".to_string())?;
    registry
        .register(
            context,
            Arc::new(feed_client),
            installed
                .feed
                .as_ref()
                .map(|p| -> Arc<dyn services::handler::Provider> { p.clone() }),
        )
        .map_err(|_| "feed registration failed".to_string())?;
    Ok(installed)
}

impl Installed {
    /// Resume unfinished feed reads through the Services coordinator; page results need no resume.
    /// # Errors
    /// A message naming the stage when recovery fails; startup must stop.
    pub fn resume(
        &self,
        coordinator: &Runtime,
        context: &services::contract::Context<'_>,
    ) -> Result<(), String> {
        tracing::trace!("Resuming unfinished feed reads");
        let Some(feed) = &self.feed else {
            return Ok(());
        };
        recovery::resume(coordinator, context, feed.as_ref())
            .map(|_| ())
            .map_err(|_| "feed recovery failed".to_string())
    }
}

// Create an owner-only directory (and its parents) when it is absent.
fn create_private_dir(path: &Path) -> std::io::Result<()> {
    tracing::trace!("Creating an owner-only family directory");
    use std::os::unix::fs::DirBuilderExt;
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)
}
