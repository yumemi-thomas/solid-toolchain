//! The runtime-equivalence harness (`solid-equiv`): two compilers' outputs of the same inputs,
//! executed in Node + jsdom against the pinned Solid runtime, compared by behaviour (DOM after
//! each update step, SSR HTML, hydration of each side's HTML by either side's client, and the
//! order of component bodies, effects, cleanups, refs and stub calls with their `this`).
//!
//! Rust builds the cases (compiles each module of an input's graph on both sides in every mode,
//! finds the free names and roots) and drives a pool of Node workers (`runner/worker.cjs`), one
//! case per line each way. See `README.md` and ARCHITECTURE.md §3.8.
#![cfg(feature = "harness")]

pub mod backend;
pub mod graph;
pub mod pairs;
pub mod report;

use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;

pub use backend::{Backend, Mode};
pub use graph::{CaseInput, build_case};

/// One difference the runner found.
#[derive(Clone, Debug)]
pub struct Difference {
    pub scenario: String,
    pub category: String,
    pub a: String,
    pub b: String,
    /// A hash of the category's whole entries on both sides (compare.cjs): the difference
    /// exactly, for a pin.
    pub digest: String,
}

/// One case's result.
#[derive(Clone, Debug, Default)]
pub struct CaseResult {
    pub key: String,
    pub kind: String,
    pub runs: usize,
    pub ms: u64,
    pub differences: Vec<Difference>,
    /// Facts that are not differences: both sides failing to compile a mode, A/A hydration that
    /// does not reuse every element.
    pub notes: Vec<String>,
    /// The runner failed on the case.
    pub crash: Option<String>,
    /// Every run's log (`--dump`).
    pub logs: Option<Value>,
    /// What side A's runs exercised (`rendered`, `updated`, `hydrated`, `loadError`, and for
    /// specs `tests`, `passed`, `expects`).
    pub stats: Value,
}

impl CaseResult {
    pub fn equal(&self) -> bool {
        self.differences.is_empty() && self.crash.is_none()
    }

    /// The code under test never returned (on both sides alike, or the first side to run): not
    /// comparable, and not a harness failure.
    pub fn timed_out(&self) -> bool {
        self.crash
            .as_deref()
            .is_some_and(|crash| crash.starts_with("never finished"))
    }

    /// The runner failed on the case.
    pub fn crashed(&self) -> bool {
        self.crash.is_some() && !self.timed_out()
    }
}

/// What a run compares.
pub struct Config<'a> {
    pub a: &'a Backend,
    pub b: &'a Backend,
    pub threads: usize,
    pub save_a: Option<PathBuf>,
    pub normalize_keys: bool,
    /// The two sides are one source before and after a lint fix (`solid_fuzz::fixes`):
    /// [`FixRun`]'s comparison instead of two compilers'.
    pub fix_check: Option<FixRun>,
    pub dump: bool,
    /// Progress on stderr.
    pub progress: bool,
}

/// How a fix check runs a case (`Config::fix_check`): side A is the original source, side B the
/// fixed one, both compiled by one compiler. One build's server and client always come from the
/// same source, so each client hydrates only its own server's HTML (no cross-build hydration).
/// Stubs behave as their two-item array under array methods (`items.map(f)` and `<For
/// each={items}>` render the same items), and the runtime's own components (`<For>`, `<Show>`)
/// are not logged as component bodies: a fix that rewrites a `.map` into `<For>`, or an early
/// return into `<Show>`, changes which built-in renders, not what user code runs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FixRun {
    /// No update step: each run renders, its elements are given their events on the first
    /// render's state (the calls and errors that makes are kept, with the handlers' own console
    /// output and DOM writes), then it is disposed. For a fix whose declared difference is what
    /// happens on updates.
    pub first_render: bool,
    /// Per case, by its index in the cases run (missing: the default).
    pub cases: Vec<FixCase>,
}

/// How one case of a fix check runs ([`FixRun::cases`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FixCase {
    /// The renames the fix declares: both sides read the named props and attributes as
    /// renamed, so the fix may differ by them and nothing else.
    pub renames: FixRename,
    /// The client also renders every root with no props at all (each `undefined`: the else
    /// branches and defaults a stub never takes), compared where the original renders that
    /// without an error.
    pub absent_props: bool,
    /// The calls that are not a render's reads are compared in order too (a contract that does
    /// not declare `order`).
    pub calls_ordered: bool,
    /// A call with no arguments made while rendering (a getter's read) counts once however
    /// often it ran (a contract that declares `reads`: a fix that moves a read into a tracked
    /// scope or to each place it is used); otherwise every call counts exactly, so a
    /// render-time `props.init()` called twice shows.
    pub reads_once: bool,
    /// With [`FixRun::first_render`]: before each event is dispatched, the attributes and
    /// text nodes of native elements the runtime's updates wrote since the mount are set back
    /// to what they held (never where code of the run's could see it: runner `restoreUpdates`),
    /// so a handler reads the DOM the first render left (a contract that declares
    /// `dom-reads`: a fix whose update an attribute now shows). Everything else a handler
    /// reads stays as the update left it.
    pub first_render_dom: bool,
    /// With [`FixRun::first_render`]: the DOM the events leave (every handler run, the
    /// runtime's updates applied) is compared too. For a fix whose rows must show what the
    /// original's show after an update, the elements kept or not (`solid/prefer-for`).
    pub after_events: bool,
}

/// The renames a fix declares ([`FixRun::renames`]; the runner's `renameProps` and
/// `serialize.cjs`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FixRename {
    /// An attribute (its name in any case) read as another name, or left out (`None`), in the
    /// DOM and HTML compared: `className` as `class`, `key` gone.
    pub attributes: Vec<(String, Option<String>)>,
    /// A prop or attribute named exactly so, given a handler, is the listener for the event:
    /// `onclick={fn}` binds `click`, `onDoubleClick={fn}` binds `dblclick`.
    pub handlers: Vec<(String, String)>,
    /// A prop named exactly so, given a constant, is the attribute: a spread's
    /// `onClick="code"` is the attribute `onclick`.
    pub constants: Vec<(String, String)>,
    /// A style object's key renamed (`fontSize` to `font-size`: the key as written, the
    /// property): on the marked elements `style` is read as its declaration block, the
    /// original's whole and the fixed side's without what the destination writes (the runner's
    /// `readStyleBlock`), the original's HTML bytes with that one declaration renamed, and
    /// every CSSOM write of the run is compared with the key under its new name. A style
    /// string's object form declares none: its `style` is compared as written.
    pub style_renames: Vec<(String, String)>,
    /// An import the original does not link, read on the original's side (side A) as the rule
    /// says it means: `(module, name, meant module, meant name)`, the original's `name` from
    /// `module` is the runtime's `meant name` from `meant module` (`solid/imports`: `useHead`
    /// from `solid-js` is `@solidjs/web`'s; `solid/removed-api`: 1.x's `equalFn` is
    /// `isEqual`). Only the runtime's own modules (`solid-js`, `@solidjs/web`, ...).
    pub imports: Vec<(String, String, String, String)>,
}

impl FixRename {
    pub fn is_empty(&self) -> bool {
        self.attributes.is_empty()
            && self.handlers.is_empty()
            && self.constants.is_empty()
            && self.style_renames.is_empty()
            && self.imports.is_empty()
    }

    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "attributes": self.attributes,
            "handlers": self.handlers,
            "constants": self.constants,
            "styleRenames": self.style_renames,
            "imports": self.imports,
        })
    }
}

/// The runner's directory.
pub fn runner_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("runner")
}

/// How long one case may take before its worker is killed and the case reported (a synchronous
/// infinite loop in the code under test cannot be interrupted from inside the worker).
pub const CASE_TIMEOUT: Duration = Duration::from_secs(20);

/// The crash message of a case that ran out of [`CASE_TIMEOUT`].
pub const TIMED_OUT: &str = "never finished: timed out (a synchronous loop that never ends?)";
/// The crash message of a case whose worker ran out of memory (a microtask loop that never
/// yields grows until the heap limit).
pub const OUT_OF_MEMORY: &str = "never finished: out of memory (a loop that never yields?)";

struct Worker {
    child: Child,
    stdin: BufWriter<ChildStdin>,
    /// Reply lines, read on a thread of their own so a reply can be waited for with a timeout.
    replies: Receiver<String>,
    /// Set when the worker reported running out of memory on stderr.
    out_of_memory: Arc<AtomicBool>,
}

/// Which published build of Solid's runtime the runs execute against ([`run_in`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Build {
    /// The production entries (`run`'s).
    #[default]
    Production,
    /// The `development` entries: the strict-read warnings and the pending-read and
    /// owned-write errors only that build has, logged as the run's console output.
    Development,
}

impl Worker {
    fn spawn(build: Build) -> Worker {
        let mut child = Command::new("node")
            .arg("--max-old-space-size=1024")
            .arg(runner_dir().join("worker.cjs"))
            .env(
                "SOLID_EQUIV_BUILD",
                match build {
                    Build::Production => "production",
                    Build::Development => "development",
                },
            )
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("start node (solid-equiv needs Node.js and `pnpm install`)");
        let mut stdout = BufReader::new(child.stdout.take().expect("stdout"));
        let (send, replies) = channel();
        std::thread::spawn(move || {
            loop {
                let mut line = String::new();
                match stdout.read_line(&mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        if send.send(line).is_err() {
                            break;
                        }
                    }
                }
            }
        });
        let out_of_memory = Arc::new(AtomicBool::new(false));
        let mut stderr = BufReader::new(child.stderr.take().expect("stderr"));
        let flag = out_of_memory.clone();
        std::thread::spawn(move || {
            let mut line = String::new();
            while stderr.read_line(&mut line).is_ok_and(|n| n > 0) {
                if line.contains("heap out of memory") {
                    flag.store(true, Ordering::Relaxed);
                }
                // Node's native stack dump after a fatal error is noise; the rest is the
                // worker's own stderr (traces).
                if !flag.load(Ordering::Relaxed) {
                    eprint!("{line}");
                }
                line.clear();
            }
        });
        Worker {
            stdin: BufWriter::new(child.stdin.take().expect("stdin")),
            replies,
            out_of_memory,
            child,
        }
    }

    /// The case's result; `Err` when the worker died or timed out (it must be replaced).
    fn run(&mut self, case: &Value) -> Result<Value, &'static str> {
        // One request per line: Node's `readline` also ends a line at U+2028 and U+2029, which
        // JSON leaves unescaped in strings.
        let line = serde_json::to_string(case)
            .expect("a case serializes")
            .replace('\u{2028}', "\\u2028")
            .replace('\u{2029}', "\\u2029");
        let sent = self
            .stdin
            .write_all(line.as_bytes())
            .and_then(|()| self.stdin.write_all(b"\n"))
            .and_then(|()| self.stdin.flush());
        if sent.is_err() {
            return Err("the worker exited");
        }
        match self.replies.recv_timeout(CASE_TIMEOUT) {
            Ok(reply) => {
                let reply: Value =
                    serde_json::from_str(&reply).map_err(|_| "the worker's reply did not parse")?;
                // A reply paired with another case would misattribute every later one.
                if reply["key"] != case["key"] {
                    return Err("the worker replied for another case");
                }
                Ok(reply)
            }
            Err(RecvTimeoutError::Timeout) => Err(TIMED_OUT),
            Err(RecvTimeoutError::Disconnected) => {
                // The stderr thread may still be reading the fatal error's lines.
                let _ = self.child.wait();
                std::thread::sleep(Duration::from_millis(50));
                if self.out_of_memory.load(Ordering::Relaxed) {
                    Err(OUT_OF_MEMORY)
                } else {
                    Err("the worker exited")
                }
            }
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Runs every case on a pool of `config.threads` Node workers; results in input order.
pub fn run(cases: &[CaseInput], config: &Config) -> Vec<CaseResult> {
    run_in(cases, config, Build::Production)
}

/// [`run`] against `build` of Solid's runtime (the compilers' own `dev` option is the
/// backends').
pub fn run_in(cases: &[CaseInput], config: &Config, build: Build) -> Vec<CaseResult> {
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let results: Mutex<Vec<Option<CaseResult>>> = Mutex::new(vec![None; cases.len()]);
    let started = Instant::now();
    if let Some(dir) = &config.save_a {
        std::fs::create_dir_all(dir).expect("create the --save directory");
    }
    std::thread::scope(|scope| {
        for _ in 0..config.threads.max(1).min(cases.len().max(1)) {
            scope.spawn(|| {
                let mut worker = Worker::spawn(build);
                loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some(case) = cases.get(index) else { break };
                    let mut json = build_case(
                        case,
                        config.a,
                        config.b,
                        config.save_a.as_deref(),
                        config.normalize_keys,
                        config.dump,
                    );
                    if let Some(fix) = &config.fix_check {
                        let case = fix.cases.get(index).cloned().unwrap_or_default();
                        json["fixCheck"] = serde_json::json!({
                            "firstRender": fix.first_render,
                            "renames": (!case.renames.is_empty()).then(|| case.renames.to_json()),
                            "absentProps": case.absent_props,
                            "callsOrdered": case.calls_ordered,
                            "readsOnce": case.reads_once,
                            "firstRenderDom": case.first_render_dom,
                            "afterEvents": case.after_events,
                        });
                    }
                    let kind = json["kind"].as_str().unwrap_or_default().to_owned();
                    let result = match worker.run(&json) {
                        Ok(reply) => parse_result(&case.key, kind, &reply),
                        Err(why) => {
                            // The worker died or hung: report the case, start a new worker.
                            worker = Worker::spawn(build);
                            CaseResult {
                                key: case.key.clone(),
                                kind,
                                crash: Some(why.to_owned()),
                                ..CaseResult::default()
                            }
                        }
                    };
                    results.lock().expect("results")[index] = Some(result);
                    let finished = done.fetch_add(1, Ordering::Relaxed) + 1;
                    if config.progress && (finished.is_multiple_of(100) || finished == cases.len())
                    {
                        eprintln!(
                            "solid-equiv: {finished}/{} cases ({:.1} s)",
                            cases.len(),
                            started.elapsed().as_secs_f64()
                        );
                    }
                }
            });
        }
    });
    results
        .into_inner()
        .expect("results")
        .into_iter()
        .map(|result| result.expect("every case ran"))
        .collect()
}

fn parse_result(key: &str, kind: String, reply: &Value) -> CaseResult {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    CaseResult {
        key: key.to_owned(),
        kind,
        runs: reply["runs"].as_u64().unwrap_or_default() as usize,
        ms: reply["ms"].as_u64().unwrap_or_default(),
        differences: reply["differences"]
            .as_array()
            .map(|list| {
                list.iter()
                    .map(|d| Difference {
                        scenario: text(&d["scenario"]),
                        category: text(&d["category"]),
                        a: text(&d["a"]),
                        b: text(&d["b"]),
                        digest: text(&d["digest"]),
                    })
                    .collect()
            })
            .unwrap_or_default(),
        notes: reply["notes"]
            .as_array()
            .map(|list| list.iter().map(text).collect())
            .unwrap_or_default(),
        crash: reply["crash"].as_str().map(str::to_owned),
        logs: reply.get("logs").cloned(),
        stats: reply.get("stats").cloned().unwrap_or(Value::Null),
    }
}

/// The input sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Set {
    /// `conformance/solid/` (fixtures, runtime specs, examples).
    Conformance,
    /// `crates/solid_diff/probes/`.
    Probes,
    /// The fetched real-world corpus.
    Corpus,
    /// `crates/solid_equiv/pairs/`: hand-written variant pairs (`pairs.rs`).
    Pairs,
}

impl Set {
    pub fn parse(name: &str) -> Option<Set> {
        Some(match name {
            "conformance" => Set::Conformance,
            "probes" => Set::Probes,
            "corpus" => Set::Corpus,
            "pairs" => Set::Pairs,
            _ => return None,
        })
    }
}

/// The cases of `sets`: JSX and TSRX entries (scripts load only as imports), keys containing
/// `filter`, and of the corpus every `stride`-th entry.
pub fn cases(sets: &[Set], filter: Option<&str>, corpus_stride: usize) -> Vec<CaseInput> {
    let mut out = Vec::new();
    let wants = |set| sets.contains(&set);
    if wants(Set::Conformance) || wants(Set::Probes) || wants(Set::Corpus) {
        let mut corpus_index = 0usize;
        for input in solid_diff::inputs::discover() {
            if input.kind == solid_diff::InputKind::Script {
                continue;
            }
            let key = input.key();
            let set = if key.starts_with("conformance/") {
                Set::Conformance
            } else if key.starts_with("crates/solid_diff/probes/") {
                Set::Probes
            } else if input.in_corpus() {
                Set::Corpus
            } else {
                continue;
            };
            if !wants(set) {
                continue;
            }
            if set == Set::Corpus {
                corpus_index += 1;
                if !(corpus_index - 1).is_multiple_of(corpus_stride.max(1)) {
                    continue;
                }
            }
            out.push(CaseInput::single(input));
        }
    }
    if wants(Set::Pairs) {
        out.extend(pairs::discover().into_iter().map(|pair| pair.case));
    }
    if let Some(filter) = filter {
        out.retain(|case| case.key.contains(filter));
    }
    out
}
