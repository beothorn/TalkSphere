// Multi-host download tests (FS-09) over modelled hosts backed by real engines.
use super::*;
use crate::modules::file_sharing::{
    download::pieces::tests::{content, limits},
    host::{Engine, engine::tests::engine},
    manifest::build::tests::Scratch,
};

// How a modelled host behaves.
#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Honest,
    Missing,
    Corrupt,
    Uncertain,
    Down,
}

// Hosts backed by real engines at the same share, recording each request.
struct Model {
    hosts: Vec<(Engine, Mode)>,
    asked: Vec<(usize, &'static str)>,
    narrow: bool,
}

impl Hosts for Model {
    fn count(&self) -> usize {
        self.hosts.len()
    }
    fn id(&self, host: usize) -> IdentityId {
        self.hosts[host].0.local()
    }
    fn terms(&mut self, host: usize) -> Result<Terms, Error> {
        if self.hosts[host].1 == Mode::Down {
            return Err(Error::Unavailable);
        }
        let mut terms = *self.hosts[host].0.terms();
        if self.narrow {
            terms.maximum_download_bytes = 16_384;
        }
        Ok(terms)
    }
    fn fetch(
        &mut self,
        host: usize,
        request: &Request,
        _: Option<&Manifest>,
        bound: u64,
    ) -> Result<(Response, u64), Error> {
        self.asked.push((host, request.operation()));
        let (engine, mode) = &self.hosts[host];
        match mode {
            Mode::Missing => return Err(Error::ShareUnavailable),
            Mode::Uncertain if matches!(request, Request::Download { .. }) => {
                return Err(Error::Unknown);
            }
            _ => {}
        }
        let price = engine.quote(request)?.price;
        if price > bound {
            return Err(Error::Insufficient);
        }
        let mut response = engine.answer(request)?;
        if *mode == Mode::Corrupt
            && let Response::Download { data, .. } = &mut response
        {
            let last = data.len() - 1;
            data[last] ^= 1;
        }
        Ok((response, price))
    }
}

// A model with one engine per mode, all hosting the same two-piece file, and a fresh store.
fn world(
    name: &str,
    modes: &[Mode],
    narrow: bool,
) -> (Vec<Scratch>, Model, ShareId, Pieces, Scratch) {
    let mut guards = Vec::new();
    let mut hosts = Vec::new();
    let mut share = ShareId([0; 32]);
    for (n, mode) in modes.iter().enumerate() {
        let dir = Scratch::new(&format!("{name}-host{n}"));
        let source = Scratch::new(&format!("{name}-src{n}"));
        std::fs::write(source.0.join("a.bin"), content()).unwrap();
        let (engine, ids, _) = engine(&dir, &[&source]);
        share = ids[0];
        guards.extend([dir, source]);
        hosts.push((engine, *mode));
    }
    let out = Scratch::new(&format!("{name}-out"));
    let store = Pieces::open(&out.0, limits()).unwrap();
    (
        guards,
        Model {
            hosts,
            asked: Vec::new(),
            narrow,
        },
        share,
        store,
        out,
    )
}

// Generous bounds.
fn bounds() -> Bounds {
    Bounds {
        per_host: 100,
        total: 100,
    }
}

// A single honest host serves manifest and pieces once; the download completes and a second run asks nothing.
#[test]
fn a_single_host_completes_once() {
    let (_g, mut model, share, store, _out) = world("single", &[Mode::Honest], false);
    let report = download(share, &store, &mut model, bounds()).unwrap();
    assert!(report.complete);
    assert_eq!((report.stored, report.missing), (2, 0));
    assert_eq!(model.asked, vec![(0, "manifest"), (0, "download")]);
    model.asked.clear();
    let again = download(share, &store, &mut model, bounds()).unwrap();
    assert!(again.complete);
    assert!(model.asked.is_empty());
    assert_eq!(again.spent, vec![0]);
}

// With one piece per request, pieces come from hosts in turn; unavailable, unreachable and corrupting hosts are dropped,
// matching pieces are kept and the share still completes.
#[test]
fn pieces_spread_across_usable_hosts() {
    let (_g, mut model, share, store, _out) = world(
        "spread",
        &[Mode::Missing, Mode::Down, Mode::Honest, Mode::Honest],
        true,
    );
    let report = download(share, &store, &mut model, bounds()).unwrap();
    assert!(report.complete);
    assert_eq!(
        report.dropped,
        vec![(0, Dropped::Unavailable), (1, Dropped::Unreachable)]
    );
    let downloads: Vec<usize> = model
        .asked
        .iter()
        .filter(|(_, o)| *o == "download")
        .map(|(h, _)| *h)
        .collect();
    assert_eq!(downloads, vec![2, 3]);
    let (_g, mut model, share, store, _out) = corrupting("corrupt");
    let report = download(share, &store, &mut model, bounds()).unwrap();
    assert!(report.complete);
    assert_eq!(report.dropped, vec![(0, Dropped::Failed)]);
    assert_eq!(report.stored, 2);
}

// A corrupting first host followed by an honest one.
fn corrupting(name: &str) -> (Vec<Scratch>, Model, ShareId, Pieces, Scratch) {
    world(name, &[Mode::Corrupt, Mode::Honest], false)
}

// An uncertain invocation is not retried: its pieces are reported and left for a later explicit run, which resumes.
#[test]
fn uncertain_pieces_are_never_retried_automatically() {
    let (_g, mut model, share, store, _out) =
        world("uncertain", &[Mode::Uncertain, Mode::Honest], false);
    // The first host answers the manifest honestly and fails the download uncertainly.
    let report = download(share, &store, &mut model, bounds()).unwrap();
    assert!(!report.complete);
    assert_eq!(report.uncertain, vec![(0, 0), (0, 1)]);
    // One unknown outcome does not drop the host; its other ranges would still be asked.
    assert!(report.dropped.is_empty());
    assert_eq!(
        model.asked.iter().filter(|(_, o)| *o == "download").count(),
        1
    );
    // A later explicit run resumes; once the host answers, the download completes.
    model.hosts[0].1 = Mode::Honest;
    let resumed = download(share, &store, &mut model, bounds()).unwrap();
    assert!(resumed.complete && resumed.uncertain.is_empty());
}

// A host whose requests keep ending with unknown outcomes is dropped at the third, while other refusals drop it at once.
#[test]
fn repeated_unknown_outcomes_drop_the_host() {
    let (_g, mut model, _share, _store, _out) =
        world("uncertain-many", &[Mode::Uncertain, Mode::Honest], false);
    let mut run = Run {
        hosts: &mut model,
        bounds: bounds(),
        spent: vec![0; 2],
        terms: vec![None; 2],
        dropped: vec![None; 2],
        unknown: vec![0; 2],
    };
    run.refuse(0, Error::Unknown);
    run.refuse(0, Error::Unknown);
    assert_eq!(run.dropped[0], None);
    run.refuse(0, Error::Unknown);
    assert_eq!(run.dropped[0], Some(Dropped::Uncertain));
    run.refuse(1, Error::NotAvailable);
    assert_eq!(run.dropped[1], Some(Dropped::Refused));
}

// Per-host and total bounds stop spending, and a share nobody has yields no manifest and no charge.
#[test]
fn bounds_and_absent_shares_stop_the_download() {
    let (_g, mut model, share, store, _out) = world("bounds", &[Mode::Honest], false);
    let report = download(
        share,
        &store,
        &mut model,
        Bounds {
            // The manifest costs 2 and the two pieces 2 more: the remaining credit buys one piece, then the bound stops.
            per_host: 3,
            total: 100,
        },
    )
    .unwrap();
    assert!(!report.complete);
    assert_eq!((report.spent, report.stored), (vec![3], 1));
    assert_eq!(report.dropped, vec![(0, Dropped::Bound)]);
    let report = download(
        share,
        &store,
        &mut model,
        Bounds {
            per_host: 100,
            total: 0,
        },
    )
    .unwrap();
    assert_eq!(report.spent, vec![0]);
    let (_g, mut model, _, store, _out) = world("absent", &[Mode::Missing], false);
    let report = download(ShareId([7; 32]), &store, &mut model, bounds()).unwrap();
    assert!(!report.complete && report.missing == 0);
    assert_eq!(report.spent, vec![0]);
}
