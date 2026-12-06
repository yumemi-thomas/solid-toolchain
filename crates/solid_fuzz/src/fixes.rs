//! The fix check (FACTS.md X): every fix a lint rule offers keeps the output it promises.
//!
//! A fix is checked as an editor or `--fix` would apply it: the rule runs through the binding's
//! `check` under each mode's options (the compile's own render configuration: DOM, SSR, both
//! hydratable, dev, universal, dynamic), each suggestion it offers is applied alone, and so are
//! all of a run's first suggestions at once (`--fix`). Then, under every task of the mode
//! family the rule offered it in ([`fix_tasks`], [`Family`]):
//!
//! - the fixed source compiles wherever the original did;
//! - the rule reports fewer cases after the fix than before;
//! - the output is what the rule declares ([`Contract`], [`contract`]): by default the same
//!   code in every task. A rule whose fix changes code on purpose declares what may change, and
//!   the two sources are then run under Solid 2.0.4 by `solid_equiv` (client render, SSR, SSR
//!   with hydration, the client hydrating its own server's HTML), which must find no other
//!   difference.
//!
//! Test-time only: nothing here is linked into a shipped host. A new rule is gated by default
//! (every rule `checkRules` lists runs, with the strictest contract); it declares a looser
//! contract in [`DECLARED`] only for a fix whose purpose is to change what renders.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::Value;
use solid_diff::tasks::TaskKind;
use solid_diff::{Compiler, Input, InputKind, Outcome, Rebuilt, Task, all_tasks};
use solidjs_compiler::TransformOptions;

/// What a rule's fix promises about the output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Contract {
    /// Every task compiles the fixed source to the same code (`comments_may_move`: but for
    /// where the printer puts a comment the fix moved). A spelling fix.
    SameCode { comments_may_move: bool },
    /// The code may differ; the two run under `solid_equiv` and behave the same, but for the
    /// `changes` categories (`dom`, `html`, `calls`, `order`, ...).
    ///
    /// - [`Contract::SAME_BEHAVIOUR`]: no change at all, update steps included. A rewrite to an
    ///   equivalent form (a style string to an object).
    /// - `first_render_only`: only what renders before anything changes is compared (client
    ///   mount, SSR, hydration, the calls and errors of the elements' events on that state,
    ///   then disposal); what happens on updates is the fix's purpose (a read the compiler now
    ///   tracks, a branch that now follows its condition).
    /// - `renames`: the props the fix renames ([`Renames`]), read as renamed on both sides.
    /// - `changes` may name `reads`, no category: a call with no arguments made while
    ///   rendering (a getter's read) counts once however often it ran (a fix that reads a value
    ///   where it is used reads it there each time). Otherwise every call counts exactly.
    /// - `changes` may name `dom-reads`, no category either, with `first_render_only`: what a
    ///   handler reads of a native element's attributes and text after the mount may differ
    ///   where the runtime updated them, and nothing else. Before each event is dispatched,
    ///   each attribute and text node the runtime's updates (`flush`) wrote since the mount is
    ///   set back to what it held, through the DOM's own methods (taken before any module
    ///   runs), so a handler reads what the first render left (and its own writes, and the
    ///   earlier handlers'). Never where code of the run's could see the restore: not on a
    ///   custom element (`attributeChangedCallback`) or in one, not for an attribute that
    ///   starts the element's work or stands for a live property (`open`, `src`, `href`,
    ///   `value`, `checked`, …), and not at all in a run whose code made a `MutationObserver`.
    ///   What a handler reads of signals, props, locals and stores, every node the runtime
    ///   inserted or removed, and a property no attribute reflects stay as the update left
    ///   them and are compared exactly, as are the first render, the server and hydration.
    /// - `absent_props`: the client also renders every root with no props (each `undefined`),
    ///   which must render the same where the original renders it without an error: the else
    ///   branches and defaults a stub (always there, always truthy) never reaches.
    /// - `after_events`: with `first_render_only`, the DOM the events leave (every handler run
    ///   on the first render's state, the runtime's updates applied) is compared too: a fix
    ///   whose purpose is which elements an update keeps, not what they show.
    Runtime {
        first_render_only: bool,
        changes: &'static [&'static str],
        renames: Renames,
        absent_props: bool,
        after_events: bool,
    },
}

/// What a rename fix declares it renames: on both sides, the props its edits rename (by the
/// names in the original source, the rule's own mapping, never the edit's replacement) read as
/// the rule says they mean ([`fix_renames`], `solid_equiv::FixRename`); then nothing may
/// differ.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Renames {
    None,
    /// `className` is the attribute `class`, `htmlFor` is `for`, `key` is no attribute.
    ReactProps,
    /// A handler written as the attribute `on<event>` (`onclick={fn}`) is the listener for
    /// `<event>` (`ondoubleclick`: `dblclick`); a handler bound as `onDoubleClick` is the
    /// listener for `dblclick`; a constant a spread gives `on<Event>` is the attribute
    /// `on<event>`.
    EventHandlers,
    /// `solid/style-prop`'s fixes. A style string written as an object literal declares no
    /// rename: the two forms print the same text in every mode, so the two sides are compared
    /// as written, `style` included. A camelCase key renamed to its kebab spelling (`fontSize`
    /// to `"font-size"`) declares that one rename (`solid_equiv::FixRename::style_renames`): on
    /// the element the edit touches, the fixed side's declaration block is the original's plus
    /// what the destination writes, the original must not write the destination already, the
    /// server's bytes differ by that one name, and every CSSOM write is the same but for it.
    Styles,
    /// `solid/imports`' and `solid/removed-api`'s fixes, which only a project host offers (the
    /// original does not link under Solid 2.0.4): each specifier an edit touches (or whose
    /// declaration's module an edit rewrites) is read on the original's side as the rule's
    /// table says it means ([`fix_renames`], `solid_equiv::FixRename::imports`): a name
    /// `solid/imports` places in the other module from that module
    /// (`solid_check::preferred_source`), 1.x's `equalFn` as `isEqual` from the same module
    /// ([`REMOVED_API_RENAMES`]). Then nothing may differ.
    Imports,
}

/// `solid/removed-api`'s one fix, by the rule's table (`Entry::Same`): a 1.x name and the
/// Solid 2 name of the same function, from the same module.
pub const REMOVED_API_RENAMES: &[(&str, &str)] = &[("equalFn", "isEqual")];

impl Contract {
    pub const SAME_BEHAVIOUR: Contract = Contract::Runtime {
        first_render_only: false,
        changes: &[],
        renames: Renames::None,
        absent_props: true,
        after_events: false,
    };
    pub const SAME_FIRST_RENDER: Contract = Contract::Runtime {
        first_render_only: true,
        changes: &[],
        renames: Renames::None,
        absent_props: true,
        after_events: false,
    };
    /// [`Contract::SAME_FIRST_RENDER`], a read (a render-time call with no arguments) counted
    /// once, and a handler's read of what the runtime updated in the DOM since the mount not
    /// compared (`dom-reads`): a fix that reads a prop where it is used. The update is the
    /// fix's purpose: an attribute or a text node that now follows the prop shows its new value
    /// to a handler reading it (`e.currentTarget.title`) after a write, where the original's
    /// kept the first one. Only that read: a handler's read of the prop itself, or of a local
    /// computed from it, is compared exactly (#224).
    pub const SAME_FIRST_RENDER_READS: Contract = Contract::Runtime {
        first_render_only: true,
        changes: &["reads", "dom-reads"],
        renames: Renames::None,
        absent_props: true,
        after_events: false,
    };
}

/// A rule's declared contract for the fixes whose message starts with `fix` (every fix when
/// empty).
pub struct Declared {
    pub rule: &'static str,
    pub fix: &'static str,
    pub contract: Contract,
    /// What the rule's message promises, in its words.
    pub why: &'static str,
}

/// The contracts rules declare. A rule or fix not listed must keep the same code
/// ([`Contract::SameCode`], comments in place).
pub const DECLARED: &[Declared] = &[
    Declared {
        rule: "solid/self-closing-comp",
        fix: "",
        contract: Contract::SameCode {
            comments_may_move: true,
        },
        why: "spelling only: `<div></div>` and `<div />` are one element",
    },
    Declared {
        rule: "solid/components-return-once",
        fix: "",
        contract: Contract::SAME_FIRST_RENDER,
        why: "a component body runs once: the early return shows its first branch forever, the fix's <Show>/fragment shows the same first, then follows the condition",
    },
    Declared {
        rule: "solid/reactivity",
        fix: "",
        contract: Contract::SAME_FIRST_RENDER_READS,
        why: "the JSX shows the value captured when the component ran; read where the compiler tracks it, it shows the same first, then updates; read there, a getter runs once more (a read, counted once); a handler reading the DOM an update changed reads the new value, the update the fix is for (dom-reads)",
    },
    Declared {
        rule: "solid/no-destructure",
        fix: "",
        contract: Contract::SAME_FIRST_RENDER_READS,
        why: "destructured props are read once; read as `props.x` where used they show the same first, then update; read there, a getter runs once per use (a read, counted once); a handler reading the DOM an update changed reads the new value, the update the fix is for (dom-reads)",
    },
    Declared {
        rule: "solid/prefer-for",
        fix: "",
        contract: Contract::Runtime {
            first_render_only: true,
            changes: &["order"],
            renames: Renames::None,
            absent_props: false,
            after_events: true,
        },
        why: "`<For>` renders the same list, then keeps the items that stay instead of re-creating every element; it creates each row in an owner of its own, after the elements around it, so the rows' component bodies, refs and effects run in another order. An absent list is no list: `.map` on it throws (an error boundary shows it), `<For>` renders nothing. What the rows show after an update is the same: `.map` creates them again from the current items, indexes and reads, `<For>` keeps a row only where what it shows follows them (the index read as an accessor where the compiler tracks it, nothing else tracked read once), so the DOM the events leave is compared",
    },
    Declared {
        rule: "solid/no-react-specific-props",
        fix: "",
        contract: Contract::Runtime {
            first_render_only: false,
            changes: &[],
            renames: Renames::ReactProps,
            absent_props: true,
            after_events: false,
        },
        why: "`className`/`htmlFor` are written as the attributes `classname`/`htmlfor`, `key` as an attribute: the fix writes `class`/`for`, or no attribute, and nothing else",
    },
    Declared {
        rule: "solid/style-prop",
        fix: "",
        contract: Contract::Runtime {
            first_render_only: false,
            changes: &[],
            renames: Renames::Styles,
            absent_props: true,
            after_events: false,
        },
        why: "a string of plain declarations and the object of them print the same text in the DOM's template and the server's markup, so nothing differs at all; `setProperty` and the CSS parser drop a camelCase name (no CSS property), so the renamed key, the only definition of its name beside keys that write nothing, now sets its property and nothing else changes",
    },
    Declared {
        rule: "solid/no-restated-default-options",
        fix: "",
        contract: Contract::SAME_BEHAVIOUR,
        why: "the option or prop it removes is the value Solid 2.0.4 uses without it (`solid_semantic::defaults`): the props object or the options object loses one property every build reads through `?.` or by its truth, so nothing renders, runs or hydrates differently",
    },
    Declared {
        rule: "solid/no-innerhtml",
        fix: "Use `textContent`",
        contract: Contract::SAME_BEHAVIOUR,
        why: "a constant with no markup (no `<` or `&`, no carriage return or NUL, truthy) in an element whose content is ordinary content leaves one text node holding its text as `innerHTML` and as `textContent`: the same DOM, the same server markup (raw, or escaped then parsed back), the same hydration; the attribute is the only content writer in both modes, its DOM write is final (a value known at compile time, written when the element is built) and the module has no `ref`, spread or custom element whose code could run with the element first and see which property is set",
    },
    // The host-only fixes (#138): offered only by a project host over installed packages, so
    // the gate's `every_fix_keeps_its_contract` never reaches them; `tests/fixes.rs`'
    // `host_only_fixes_keep_their_contract` does.
    Declared {
        rule: "solid/imports",
        fix: "Import it from ",
        contract: Contract::Runtime {
            first_render_only: false,
            changes: &[],
            renames: Renames::Imports,
            absent_props: true,
            after_events: false,
        },
        why: "the original does not link (no module exports the name where it is written); read as the import meant, the name from the module eslint-plugin-solid's table places it in, it behaves as the fix: the specifier moves as written (its local name kept), and nothing else changes",
    },
    Declared {
        rule: "solid/removed-api",
        fix: "Rename 'equalFn' to 'isEqual'",
        contract: Contract::Runtime {
            first_render_only: false,
            changes: &[],
            renames: Renames::Imports,
            absent_props: true,
            after_events: false,
        },
        why: "the original does not link (Solid 2.0.4 exports no `equalFn`); read as 1.x's `equalFn`, which is Solid 2's `isEqual` (`a === b`), it behaves as the fix: only the imported name changes, the local name is kept",
    },
    Declared {
        rule: "solid/event-handlers",
        fix: "",
        contract: Contract::Runtime {
            first_render_only: false,
            changes: &[],
            renames: Renames::EventHandlers,
            absent_props: true,
            after_events: false,
        },
        why: "the attribute becomes the listener it was meant to be, for the event the rule names (or the throwing listener the attribute), and nothing else: the original read with that rename behaves as the fix, every bound event dispatched",
    },
];

/// The contract of `rule`'s fix `message` ([`DECLARED`]; [`Contract::SameCode`] otherwise).
pub fn contract(rule: &str, message: &str) -> Contract {
    DECLARED
        .iter()
        .find(|declared| declared.rule == rule && message.starts_with(declared.fix))
        .map_or(
            Contract::SameCode {
                comments_may_move: false,
            },
            |declared| declared.contract,
        )
}

/// A family of tasks one project builds together: a fix offered under one of its tasks is
/// applied to the source every task of the family compiles.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Family {
    /// `generate: "dom"` and `"ssr"`: a web app's client and server builds.
    Web,
    Universal,
    /// `generate: "dynamic"`, with SSR for its server build.
    Dynamic,
}

/// The `transform` tasks a fix compiles under: every mode (DOM, SSR, both hydratable, dev,
/// universal, dynamic) and the options with their own code paths (`lowerShow` off for the
/// `<Show>` fixes). No source-map task: any edit moves positions.
pub fn fix_tasks() -> Vec<Task> {
    const NAMES: &[&str] = &[
        "jsx/dom",
        "jsx/dom-hydratable",
        "jsx/dom-hydratable-dev",
        "jsx/dom/dev",
        "jsx/dom/source-names",
        "jsx/dom/no-wrap-conditionals",
        "jsx/dom/lower-show-off",
        "jsx/ssr",
        "jsx/ssr-hydratable",
        "jsx/ssr/dev",
        "jsx/ssr/hoist-props-off",
        "jsx/universal",
        "jsx/universal/effect-wrapper-off",
        "jsx/universal/lower-show-off",
        "jsx/dynamic",
        "jsx/dynamic-hydratable",
    ];
    let tasks: Vec<Task> = all_tasks()
        .into_iter()
        .filter(|task| NAMES.contains(&task.name.as_str()))
        .collect();
    assert_eq!(tasks.len(), NAMES.len(), "a fix task was renamed");
    tasks
}

/// `task`'s options for `filename` (as `solid_diff` builds them).
fn options(task: &Task, filename: &str) -> TransformOptions {
    let TaskKind::Transform(adjust) = &task.kind else {
        unreachable!("fix tasks are transform tasks")
    };
    let mut options = TransformOptions {
        filename: Some(filename.to_owned()),
        ..Default::default()
    };
    adjust(&mut options);
    options
}

fn generate(task: &Task) -> String {
    options(task, "input.tsx")
        .generate
        .unwrap_or_else(|| "dom".to_owned())
}

/// The families `task` belongs to.
fn families_of(task: &Task) -> Vec<Family> {
    match generate(task).as_str() {
        "universal" => vec![Family::Universal],
        "dynamic" => vec![Family::Dynamic],
        "ssr" => vec![Family::Web, Family::Dynamic],
        _ => vec![Family::Web],
    }
}

/// The family a rule run under `task` speaks for.
fn family_checked(task: &Task) -> Family {
    match generate(task).as_str() {
        "universal" => Family::Universal,
        "dynamic" => Family::Dynamic,
        _ => Family::Web,
    }
}

/// One edit, in byte offsets of the source.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Edit {
    pub start: usize,
    pub end: usize,
    pub replacement: String,
}

/// A fix a rule offered on an input.
#[derive(Clone, Debug)]
pub struct Offer {
    pub rule: String,
    /// The diagnostic's message (the first one, for `--fix`).
    pub diagnostic: String,
    /// The suggestion's message, or `--fix` for every first suggestion at once.
    pub fix: String,
    pub edits: Vec<Edit>,
    /// The families it was offered in.
    pub families: BTreeSet<Family>,
    /// The task it was first offered under, and how many reports the rule made there.
    pub task: String,
    pub reports: usize,
}

impl Offer {
    /// The source with the edits applied (disjoint, in any order): one forward construction,
    /// linear in the source and the replacements.
    pub fn apply(&self, source: &str) -> String {
        let mut edits: Vec<&Edit> = self.edits.iter().collect();
        edits.sort_by_key(|edit| (edit.start, edit.end));
        let mut out = String::with_capacity(
            source.len()
                + edits
                    .iter()
                    .map(|edit| edit.replacement.len())
                    .sum::<usize>(),
        );
        let mut at = 0;
        for edit in edits {
            solid_kernel::work::tick();
            out.push_str(&source[at..edit.start.max(at)]);
            out.push_str(&edit.replacement);
            at = at.max(edit.end);
        }
        out.push_str(&source[at..]);
        out
    }

    pub fn contract(&self) -> Contract {
        contract(&self.rule, &self.fix)
    }
}

/// How an input is checked: `check_js` as the host would pass it.
#[derive(Clone, Debug)]
pub struct Case {
    /// The input's key: its path, `<test file>#<hash>` for a rule test's literal, or
    /// `fuzz/<seed>/<index>`.
    pub key: String,
    pub input: Input,
    pub check_js: Option<bool>,
}

/// Every rule's diagnostics on `source` under `task`, by rule: (message, suggestions), each
/// suggestion (message, edits in bytes).
type Reports = BTreeMap<String, Vec<(String, Vec<(String, Vec<Edit>)>)>>;

fn reports(case: &Case, source: &str, task: &Task, rules: &str) -> Option<Reports> {
    let mut options = options(task, &case.input.filename);
    options.check_js = case.check_js;
    let json =
        solidjs_compiler::check_json(source.to_owned(), Some(options), Some(rules.into())).ok()?;
    let value: Value = serde_json::from_str(&json).ok()?;
    if value.get("error").is_some() {
        return None;
    }
    let bytes = utf16_to_bytes(source);
    let at = |value: &Value| -> usize {
        let unit = value.as_u64().unwrap_or_default() as usize;
        bytes[unit.min(bytes.len() - 1)]
    };
    let mut out = Reports::new();
    for diagnostic in value["diagnostics"].as_array().into_iter().flatten() {
        let code = diagnostic["code"].as_str().unwrap_or_default();
        if !code.starts_with("solid/") {
            continue;
        }
        let suggestions = diagnostic["suggestions"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|suggestion| {
                let edits = suggestion["edits"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|edit| Edit {
                        start: at(&edit["start"]),
                        end: at(&edit["end"]),
                        replacement: edit["replacement"].as_str().unwrap_or_default().to_owned(),
                    })
                    .collect();
                (
                    suggestion["message"]
                        .as_str()
                        .unwrap_or_default()
                        .to_owned(),
                    edits,
                )
            })
            .collect();
        out.entry(code.to_owned()).or_default().push((
            diagnostic["message"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            suggestions,
        ));
    }
    Some(out)
}

/// The byte offset of every UTF-16 offset of `source`, its end included.
fn utf16_to_bytes(source: &str) -> Vec<usize> {
    let mut map = Vec::with_capacity(source.len() + 1);
    for (byte, ch) in source.char_indices() {
        for _ in 0..ch.len_utf16() {
            map.push(byte);
        }
    }
    map.push(source.len());
    map
}

/// The rules the binding's `check` runs, as its configuration (`{ id: "warn" }`), and their
/// ids.
pub fn every_rule() -> (String, Vec<String>) {
    let ids: Vec<String> = solidjs_compiler::check_rules_json()
        .into_iter()
        .map(|rule| rule[0].clone())
        .collect();
    let json = format!(
        "{{{}}}",
        ids.iter()
            .map(|id| format!("{id:?}:\"warn\""))
            .collect::<Vec<_>>()
            .join(",")
    );
    (json, ids)
}

/// One rule only.
pub fn one_rule(id: &str) -> String {
    format!("{{{id:?}:\"warn\"}}")
}

/// Every fix the rules (`rules`, a configuration) offer on `case`, under every check task
/// ([`fix_tasks`]), each once with the families it was offered in.
pub fn offers(case: &Case, tasks: &[Task], rules: &str) -> Vec<Offer> {
    let mut found: Vec<Offer> = Vec::new();
    let mut index: HashMap<(String, String, Vec<Edit>), usize> = HashMap::new();
    let mut add = |offer: Offer, family: Family| {
        let key = (offer.rule.clone(), offer.fix.clone(), offer.edits.clone());
        match index.get(&key) {
            Some(&at) => {
                found[at].families.insert(family);
            }
            None => {
                index.insert(key, found.len());
                let mut offer = offer;
                offer.families.insert(family);
                found.push(offer);
            }
        }
    };
    for task in tasks {
        let Some(reports) = reports(case, &case.input.source, task, rules) else {
            continue;
        };
        let family = family_checked(task);
        for (rule, diagnostics) in &reports {
            let count = diagnostics.len();
            let offer = |diagnostic: &str, fix: &str, edits: Vec<Edit>| Offer {
                rule: rule.clone(),
                diagnostic: diagnostic.to_owned(),
                fix: fix.to_owned(),
                edits,
                families: BTreeSet::new(),
                task: task.name.clone(),
                reports: count,
            };
            for (message, suggestions) in diagnostics {
                for (fix, edits) in suggestions {
                    add(offer(message, fix, edits.clone()), family);
                }
            }
            // `--fix`: each report's first suggestion, the overlapping ones left out. The kept
            // edits' ranges (an empty one counts one byte), by start: each check is a lookup of
            // the one kept range that can overlap (O(log n), not a scan of every kept edit). An
            // edit identical to a kept one (two fixes adding the same import) is shared, as the
            // language server's "fix all" shares it: no overlap, written once.
            let mut all: Vec<Edit> = Vec::new();
            let mut shared: BTreeSet<&Edit> = BTreeSet::new();
            let mut kept: BTreeMap<usize, usize> = BTreeMap::new();
            let mut first = None;
            let mut fixes = 0;
            let range = |edit: &Edit| (edit.start, edit.end.max(edit.start + 1));
            for (message, suggestions) in diagnostics {
                let Some((_, edits)) = suggestions.first() else {
                    continue;
                };
                let overlaps = edits.iter().any(|edit| {
                    solid_kernel::work::tick();
                    if shared.contains(edit) {
                        return false;
                    }
                    let (start, end) = range(edit);
                    kept.range(..end)
                        .next_back()
                        .is_some_and(|(_, &kept_end)| kept_end > start)
                });
                if overlaps {
                    continue;
                }
                first.get_or_insert(message.as_str());
                for edit in edits {
                    if !shared.insert(edit) {
                        continue;
                    }
                    let (start, end) = range(edit);
                    let entry = kept.entry(start).or_insert(end);
                    *entry = (*entry).max(end);
                    all.push(edit.clone());
                }
                fixes += 1;
            }
            if fixes > 1 {
                all.sort();
                add(offer(first.unwrap_or_default(), "--fix", all), family);
            }
        }
    }
    found
}

/// Why a fix fails its check.
#[derive(Clone, Debug)]
pub enum Failure {
    /// The fixed source does not compile under `task`, where the original does.
    Breaks { task: String, error: String },
    /// The rule reports as much after the fix as before (under the task it offered it).
    StillReported { before: usize, after: usize },
    /// A comment that applies to the node after it (`@ts-expect-error`,
    /// `eslint-disable-next-line`, `deno-fmt-ignore`, `@__PURE__`, ...:
    /// [`NEXT_NODE_DIRECTIVES`]) precedes another node after the fix: the
    /// node it preceded was removed, or text was written before it (#60). Under any contract: no
    /// compiler output shows what a linter or formatter reads.
    Directive { comment: String },
    /// [`Contract::SameCode`]: `task` compiles the two to different code.
    Code {
        task: String,
        before: String,
        after: String,
    },
    /// The fixed source never finishes where the original does (a loop the fix adds).
    NeverFinishes,
    /// A TypeScript configuration accepts the original (a TypeScript file it checks) and
    /// reports `error` on the fixed source ([`typecheck`]: TypeScript 6 and 7, each with
    /// `strictNullChecks` on and off).
    Types { error: String },
    /// A runtime contract: `solid_equiv` found an undeclared difference (the first; `all`:
    /// every undeclared one's `scenario [category] #digest`, in the runner's order: the digest
    /// is the category's whole entries on both sides, so a pin is that difference exactly).
    Behaviour {
        scenario: String,
        category: String,
        before: String,
        after: String,
        all: Vec<String>,
    },
}

impl Failure {
    /// What kind of failure, and where: what a minimized input must keep, and what a known
    /// failure is pinned by (every undeclared difference of a behaviour failure, so another
    /// difference on a known input is a new failure).
    pub fn signature(&self) -> String {
        match self {
            Failure::Breaks { task, .. } => format!("breaks {task}"),
            Failure::StillReported { .. } => "still reported".to_owned(),
            Failure::Code { task, .. } => format!("code {task}"),
            Failure::Behaviour { all, .. } => format!("behaviour {}", all.join(", ")),
            Failure::NeverFinishes => "never finishes".to_owned(),
            Failure::Types { .. } => "types".to_owned(),
            Failure::Directive { .. } => "directive".to_owned(),
        }
    }

    pub fn describe(&self) -> String {
        match self {
            Failure::Breaks { task, error } => format!("{task}: the fix does not compile: {error}"),
            Failure::StillReported { before, after } => {
                format!("the rule still reports {after} case(s) after the fix ({before} before)")
            }
            Failure::NeverFinishes => {
                "the fixed source never finishes where the original does".to_owned()
            }
            Failure::Types { error } => {
                format!("TypeScript accepts the original, not the fixed source: {error}")
            }
            Failure::Directive { comment } => {
                format!("`{comment}` applies to another node after the fix")
            }
            Failure::Code {
                task,
                before,
                after,
            } => {
                let (line, a, b) = first_different_line(before, after);
                format!("{task}: different code at line {line}:\n  before: {a}\n  after:  {b}")
            }
            Failure::Behaviour {
                scenario,
                category,
                before,
                after,
                all,
            } => {
                let also = if all.len() > 1 {
                    format!("\n  (undeclared: {})", all.join(", "))
                } else {
                    String::new()
                };
                format!(
                    "{scenario} [{category}]:\n  before: {}\n  after:  {}{also}",
                    clip(before),
                    clip(after)
                )
            }
        }
    }
}

fn clip(text: &str) -> String {
    let text = text.replace('\n', "⏎");
    if text.chars().count() > 300 {
        text.chars().take(300).collect::<String>() + "…"
    } else {
        text
    }
}

fn first_different_line<'a>(a: &'a str, b: &'a str) -> (usize, &'a str, &'a str) {
    let (mut x, mut y) = (a.lines(), b.lines());
    let mut line = 1;
    loop {
        match (x.next(), y.next()) {
            (Some(p), Some(q)) if p == q => line += 1,
            (p, q) => return (line, p.unwrap_or("(end)"), q.unwrap_or("(end)")),
        }
    }
}

/// `code` reprinted without its comments, and its comments' texts in order: what is left when
/// the printer places a comment differently. The printer lays out the code itself, so
/// whitespace between tokens is its own and every string, template and regular expression
/// keeps its text (`"a b"` is not `"ab"`). A comment may move, never be added, removed or
/// rewritten (`@__PURE__`, `webpackChunkName`, a legal comment: fable-pr50 X1). The
/// annotations a bundler reads (`@__PURE__` and `@__NO_SIDE_EFFECTS__` on the call or function
/// they precede, `webpackChunkName`, `@vite-ignore`) stay in the reprint where they apply: one
/// moved to another call changes what tree-shaking drops (#58). `None` when it does not parse.
fn without_comments(code: &str) -> Option<(String, Vec<&str>)> {
    let allocator = oxc_allocator::Allocator::default();
    let module =
        solid_syntax::parse_source(&allocator, code, solid_kernel::SourceType::mjs()).ok()?;
    let comments = module
        .comments()
        .iter()
        .map(|comment| comment.span.source_text(code))
        .collect();
    Some((
        oxc_codegen::Codegen::new()
            .with_options(oxc_codegen::CodegenOptions {
                comments: oxc_codegen::CommentOptions {
                    annotation: true,
                    ..oxc_codegen::CommentOptions::disabled()
                },
                ..oxc_codegen::CodegenOptions::default()
            })
            .build(&module.program)
            .code,
        comments,
    ))
}

/// `code` with the source locations dev builds and source names embed (`"input.tsx:12:37"`)
/// masked: an edit moves every location after it, which is no output change. Only the ones the
/// compiler wrote: a location whose text is in `source` (a string the user wrote, `title=
/// "input.tsx:12:37"`) is kept as is, so a fix that changes it changes the code.
fn without_locations(code: &str, filename: &str, source: &str) -> String {
    let needle = format!("{filename}:");
    // Each `filename:line:column` in `text`, as (its start, its length).
    let locations = |text: &str| -> Vec<(usize, usize)> {
        let digits = |text: &str| text.bytes().take_while(u8::is_ascii_digit).count();
        text.match_indices(&needle)
            .filter_map(|(at, _)| {
                let tail = &text[at + needle.len()..];
                let line = digits(tail);
                (line > 0 && tail[line..].starts_with(':'))
                    .then(|| digits(&tail[line + 1..]))
                    .filter(|&column| column > 0)
                    .map(|column| (at, needle.len() + line + 1 + column))
            })
            .collect()
    };
    // The ones the source itself holds (strings the user wrote): kept. One scan of each text.
    let written: std::collections::HashSet<&str> = locations(source)
        .into_iter()
        .map(|(at, length)| &source[at..at + length])
        .collect();
    let mut out = String::with_capacity(code.len());
    let mut copied = 0;
    for (at, length) in locations(code) {
        let token = &code[at..at + length];
        if written.contains(token) {
            continue;
        }
        out.push_str(&code[copied..at + needle.len()]);
        out.push_str("#:#");
        copied = at + length;
    }
    out.push_str(&code[copied..]);
    out
}

/// Whether `input` is a valid program: it parses, and its semantic analysis finds no error (a
/// name declared twice in one scope, which the fuzzer writes and the compiler accepts). A fix
/// to an invalid program proves nothing.
pub fn valid(input: &Input) -> bool {
    let allocator = oxc_allocator::Allocator::default();
    let document = solid_kernel::Document::new(&input.source, &input.filename);
    let Ok(module) = solid_syntax::parse(&allocator, &document) else {
        return false;
    };
    let built = oxc_semantic::SemanticBuilder::new()
        .with_check_syntax_error(true)
        .build(&module.program);
    if !built.diagnostics.is_empty() {
        return false;
    }
    // TypeScript's semantics let an import share a name with a declaration (a type may merge
    // with it), so the semantic analysis leaves `import { For }` beside `const For` to the type
    // checker (TS2440): a value declared twice all the same.
    use oxc_syntax::symbol::SymbolFlags;
    let scoping = built.semantic.scoping();
    !scoping.symbol_ids().any(|symbol| {
        let flags = scoping.symbol_flags(symbol);
        flags.contains(SymbolFlags::Import)
            && flags.intersects(SymbolFlags::Variable | SymbolFlags::Function | SymbolFlags::Class)
    })
}

/// What the static half decides of an offer.
#[derive(Debug)]
pub enum Verdict {
    Pass,
    Fail(Failure),
    /// The code differs under a runtime contract: run the two.
    Run,
}

/// The original's outcome per task, computed once per input.
pub struct Before<'t> {
    tasks: &'t [Task],
    outcomes: Vec<Outcome>,
}

impl<'t> Before<'t> {
    pub fn new(input: &Input, tasks: &'t [Task]) -> Self {
        let outcomes = tasks.iter().map(|task| Rebuilt.run(task, input)).collect();
        Self { tasks, outcomes }
    }
}

/// The static half of `offer`'s check on `case`: compiles, fewer reports, and under
/// [`Contract::SameCode`] the same code (dev locations masked).
pub fn check_offer(case: &Case, offer: &Offer, before: &Before<'_>) -> Verdict {
    let fixed = Input {
        source: offer.apply(&case.input.source),
        ..case.input.clone()
    };
    if let Some(comment) = moved_directive(&case.input, &offer.edits) {
        return Verdict::Fail(Failure::Directive { comment });
    }
    let contract = offer.contract();
    let mut differs = false;
    for (task, original) in before.tasks.iter().zip(&before.outcomes) {
        if !families_of(task)
            .iter()
            .any(|family| offer.families.contains(family))
        {
            continue;
        }
        if original.error.is_some() {
            continue;
        }
        let after = Rebuilt.run(task, &fixed);
        if let Some(error) = after.error {
            return Verdict::Fail(Failure::Breaks {
                task: task.name.clone(),
                error,
            });
        }
        let filename = &case.input.filename;
        let masked_after = || without_locations(&after.code, filename, &fixed.source);
        let masked_original = || without_locations(&original.code, filename, &case.input.source);
        let same = after.code == original.code
            || masked_after() == masked_original()
            || matches!(
                contract,
                Contract::SameCode {
                    comments_may_move: true
                }
            ) && {
                let (after, original) = (masked_after(), masked_original());
                without_comments(&after)
                    .is_some_and(|after| Some(after) == without_comments(&original))
            };
        if same {
            continue;
        }
        if matches!(contract, Contract::SameCode { .. }) {
            return Verdict::Fail(Failure::Code {
                task: task.name.clone(),
                before: original.code.clone(),
                after: after.code,
            });
        }
        // Only the web family runs under `solid_equiv`; a universal or dynamic renderer's
        // difference under a runtime contract is accepted (no runtime to run it on).
        if families_of(task).contains(&Family::Web) {
            differs = true;
        }
    }
    let task = before
        .tasks
        .iter()
        .find(|task| task.name == offer.task)
        .expect("the offering task");
    let one = one_rule(&offer.rule);
    let after = reports(case, &fixed.source, task, &one)
        .and_then(|mut reports| reports.remove(&offer.rule))
        .map_or(0, |diagnostics| diagnostics.len());
    if after >= offer.reports {
        return Verdict::Fail(Failure::StillReported {
            before: offer.reports,
            after,
        });
    }
    if differs { Verdict::Run } else { Verdict::Pass }
}

/// The next-node directives as their tools spell them (the comment's text without delimiters,
/// leading `*` and whitespace, runs of whitespace as one space): the fix check's own list, a
/// witness independent of the classifier it checks (`solid_syntax::comments`), so a directive
/// the classifier misses fails the check (#60).
const NEXT_NODE_DIRECTIVES: &[&str] = &[
    // TypeScript.
    "@ts-ignore",
    "@ts-expect-error",
    // Linters.
    "eslint-disable-next-line",
    "oxlint-disable-next-line",
    "biome-ignore",
    "rome-ignore",
    "deno-lint-ignore",
    "stylelint-disable-next-line",
    "noinspection",
    "$FlowFixMe",
    "$FlowIgnore",
    "$FlowIssue",
    "$FlowExpectedError",
    // Formatters.
    "prettier-ignore",
    "deno-fmt-ignore",
    "dprint-ignore",
    // Coverage.
    "istanbul ignore",
    "c8 ignore",
    "v8 ignore",
    "deno-coverage-ignore",
    // Minifiers.
    "@__PURE__",
    "#__PURE__",
    "@__NO_SIDE_EFFECTS__",
    "#__NO_SIDE_EFFECTS__",
];

/// Whether the comment spelled `text` is one of [`NEXT_NODE_DIRECTIVES`].
fn spelled_as_directive(text: &str, line: bool) -> bool {
    let body = if line {
        &text[2..]
    } else {
        &text[2..text.len() - 2]
    };
    let words: Vec<&str> = body
        .trim_start_matches(|c: char| c == '*' || c.is_whitespace())
        .split_whitespace()
        .collect();
    let normalized = words.join(" ");
    NEXT_NODE_DIRECTIVES
        .iter()
        .any(|directive| normalized.starts_with(directive))
}

/// The first comment of `input` that applies to the node after it (one of
/// [`NEXT_NODE_DIRECTIVES`]: not the classifier `solid_check::fix` refuses removals by, which
/// this checks) and, once `edits` are applied, no longer precedes the token it preceded: that
/// token was deleted (a removal of the node right after `// deno-fmt-ignore`), or text was
/// written between them. A token an edit rewrites in place (`className` → `class`) still
/// counts as the same node. The comment itself edited or removed is not this check's (the
/// removal refuses a meaningful comment inside what it deletes). `None` for a TSRX input or
/// one that does not parse.
pub fn moved_directive(input: &Input, edits: &[Edit]) -> Option<String> {
    if input.filename.ends_with(".tsrx") {
        return None;
    }
    let source = input.source.as_str();
    let allocator = oxc_allocator::Allocator::default();
    let document = solid_kernel::Document::new(source, &input.filename);
    let module = solid_syntax::parse(&allocator, &document).ok()?;
    let comments = module.comment_table();
    let directives: Vec<&solid_syntax::comments::Entry> = comments
        .entries()
        .iter()
        .filter(|entry| {
            let text = &source[entry.span.start as usize..entry.span.end as usize];
            spelled_as_directive(text, entry.line)
        })
        .collect();
    if directives.is_empty() {
        return None;
    }
    let mut edits: Vec<&Edit> = edits.iter().collect();
    edits.sort_by_key(|edit| (edit.start, edit.end));
    let fixed = {
        let mut out = String::with_capacity(source.len());
        let mut at = 0;
        for edit in &edits {
            out.push_str(&source[at..edit.start.max(at)]);
            out.push_str(&edit.replacement);
            at = at.max(edit.end);
        }
        out.push_str(&source[at..]);
        out
    };
    let fixed_allocator = oxc_allocator::Allocator::default();
    let fixed_document = solid_kernel::Document::new(&fixed, &input.filename);
    let fixed_module = solid_syntax::parse(&fixed_allocator, &fixed_document).ok()?;
    let fixed_comments = fixed_module.comment_table();
    // `at` in the fixed source: after every edit ending at or before it (an insertion at `at`
    // included: it is written before the text there).
    let shift = |at: usize| -> usize {
        edits
            .iter()
            .filter(|edit| edit.end <= at)
            .fold(at as isize, |at, edit| {
                at + edit.replacement.len() as isize - (edit.end - edit.start) as isize
            }) as usize
    };
    for directive in directives {
        let (start, end) = (directive.span.start as usize, directive.span.end as usize);
        if edits
            .iter()
            .any(|edit| edit.start < end && edit.end > start)
        {
            continue;
        }
        let token = next_token(source, comments, end);
        // Where the token is after the fix, `None` when an edit deletes it.
        let expected = match edits
            .iter()
            .find(|edit| edit.start <= token && token < edit.end)
        {
            None => Some(shift(token)),
            Some(edit) => {
                let written = edit.replacement.trim_start();
                (!written.is_empty())
                    .then(|| shift(edit.start) + edit.replacement.len() - written.len())
            }
        };
        if expected != Some(next_token(&fixed, fixed_comments, shift(end))) {
            return Some(source[start..end].to_owned());
        }
    }
    None
}

/// The first offset from `at` that is neither whitespace nor inside a comment.
fn next_token(
    source: &str,
    comments: solid_syntax::comments::Comments<'_>,
    mut at: usize,
) -> usize {
    loop {
        let rest = &source[at..];
        at += rest.len()
            - rest
                .trim_start_matches(|c| {
                    oxc_syntax::identifier::is_white_space(c)
                        || oxc_syntax::line_terminator::is_line_terminator(c)
                })
                .len();
        match comments.starting_at(at as u32) {
            Some(comment) => at = comment.span.end as usize,
            None => return at,
        }
    }
}

/// A fix to run under `solid_equiv`.
#[derive(Clone, Debug)]
pub struct Pair {
    pub case: Case,
    pub offer: Offer,
}

/// The runtime half: each pair's original and fixed source, run by `solid_equiv` (this
/// compiler on both sides, keys normalized, no cross-build hydration; `first_render` for
/// a first-render-only contract). Returns each pair's failure, if any, and how many pairs
/// rendered something (the check's reach).
pub fn run_pairs(pairs: &[Pair], threads: usize) -> (Vec<Option<Failure>>, RuntimeStats) {
    let ours = solid_equiv::Backend::parse("ours").expect("this compiler");
    let mut results: Vec<Option<Failure>> = vec![None; pairs.len()];
    let mut stats = RuntimeStats::default();
    for first_render in [false, true] {
        let chosen: Vec<usize> = (0..pairs.len())
            .filter(|&index| {
                matches!(
                    pairs[index].offer.contract(),
                    Contract::Runtime { first_render_only, .. } if first_render_only == first_render
                )
            })
            .collect();
        if chosen.is_empty() {
            continue;
        }
        let renames: Vec<solid_equiv::FixRename> = chosen
            .iter()
            .map(|&index| fix_renames(&pairs[index].case, &pairs[index].offer))
            .collect();
        // Each pair's two sources, the elements its edits touch marked when it renames.
        let sources: Vec<(Input, Input)> = chosen
            .iter()
            .zip(&renames)
            .map(|(&index, renames)| {
                let pair = &pairs[index];
                let (original, fixed) = if renames.is_empty() {
                    (
                        pair.case.input.source.clone(),
                        pair.offer.apply(&pair.case.input.source),
                    )
                } else {
                    marked_sources(&pair.case.input, &pair.offer)
                };
                let input = |source: String| Input {
                    source,
                    ..pair.case.input.clone()
                };
                (input(original), input(fixed))
            })
            .collect();
        let case_inputs = |both: bool| -> Vec<solid_equiv::CaseInput> {
            chosen
                .iter()
                .zip(&sources)
                .map(|(&index, (original, fixed))| solid_equiv::CaseInput {
                    key: format!("fix/{index}/{}", original.filename),
                    entry: original.clone(),
                    variants: Some([
                        [Some(original.clone()), None],
                        [Some(if both { fixed } else { original }.clone()), None],
                    ]),
                })
                .collect()
        };
        let cases = case_inputs(true);
        let fix_cases: Vec<solid_equiv::FixCase> = chosen
            .iter()
            .zip(renames)
            .map(|(&index, renames)| {
                let Contract::Runtime {
                    absent_props,
                    changes,
                    after_events,
                    ..
                } = pairs[index].offer.contract()
                else {
                    unreachable!("a runtime pair")
                };
                solid_equiv::FixCase {
                    renames,
                    absent_props,
                    calls_ordered: !changes.contains(&"order"),
                    reads_once: changes.contains(&"reads"),
                    first_render_dom: changes.contains(&"dom-reads"),
                    after_events,
                }
            })
            .collect();
        let config = solid_equiv::Config {
            a: &ours,
            b: &ours,
            threads,
            save_a: None,
            normalize_keys: true,
            fix_check: Some(solid_equiv::FixRun {
                first_render,
                cases: fix_cases,
            }),
            dump: std::env::var_os("SOLID_FIX_TRACE").is_some(),
            progress: false,
        };
        let ran = solid_equiv::run(&cases, &config);
        // A pair that never finished: the original run alone (both sides the original). If it
        // finishes, the fix made the loop; if not, the pair is not comparable.
        let timed_out: Vec<usize> = ran
            .iter()
            .enumerate()
            .filter(|(_, result)| result.timed_out())
            .map(|(at, _)| at)
            .collect();
        let mut original_finishes: BTreeSet<usize> = BTreeSet::new();
        if !timed_out.is_empty() {
            let originals = case_inputs(false);
            let alone: Vec<solid_equiv::CaseInput> =
                timed_out.iter().map(|&at| originals[at].clone()).collect();
            let fix_cases: Vec<solid_equiv::FixCase> = {
                let all = &config.fix_check.as_ref().expect("a fix check").cases;
                timed_out.iter().map(|&at| all[at].clone()).collect()
            };
            let config = solid_equiv::Config {
                fix_check: Some(solid_equiv::FixRun {
                    first_render,
                    cases: fix_cases,
                }),
                dump: false,
                ..config
            };
            for (result, &at) in solid_equiv::run(&alone, &config).iter().zip(&timed_out) {
                if !result.timed_out() {
                    original_finishes.insert(at);
                }
            }
        }
        for (at, (result, &index)) in ran.into_iter().zip(&chosen).enumerate() {
            stats.pairs += 1;
            if result.stats["rendered"].as_bool() == Some(true) {
                stats.rendered += 1;
            }
            if original_finishes.contains(&at) {
                results[index] = Some(Failure::NeverFinishes);
                continue;
            }
            // Not comparable: the code never finished (the original too), or the original
            // renders no scenario (it throws on every first render: the comparison would be
            // of two errors). A scenario the original fails on its own is left out by the
            // runner; a later error is compared.
            if result.timed_out() || result.stats["errored"].as_bool() == Some(true) {
                if std::env::var_os("SOLID_FIX_TRACE").is_some() {
                    let errors: Vec<String> = result
                        .logs
                        .iter()
                        .flat_map(|logs| logs.as_object().into_iter().flatten())
                        .filter(|(run, _)| run.contains(" a:"))
                        .flat_map(|(_, entries)| entries.as_array().into_iter().flatten())
                        .filter_map(|entry| entry.as_str())
                        .filter(|entry| entry.starts_with("error "))
                        .map(str::to_owned)
                        .collect();
                    eprintln!(
                        "not comparable: {} ({}): {errors:?}",
                        pairs[index].case.key, pairs[index].offer.rule
                    );
                }
                stats.not_comparable += 1;
                continue;
            }
            if let Some(crash) = &result.crash {
                results[index] = Some(Failure::Behaviour {
                    scenario: "runner".to_owned(),
                    category: "crash".to_owned(),
                    before: crash.clone(),
                    after: String::new(),
                    all: vec!["runner [crash]".to_owned()],
                });
                continue;
            }
            let allowed: &[&str] = match pairs[index].offer.contract() {
                Contract::Runtime { changes, .. } => changes,
                _ => &[],
            };
            let undeclared: Vec<_> = result
                .differences
                .into_iter()
                .filter(|difference| !allowed.contains(&difference.category.as_str()))
                .collect();
            if std::env::var_os("SOLID_FIX_TRACE").is_some() {
                for difference in &undeclared {
                    eprintln!(
                        "{} {} [{}]\n  a: {}\n  b: {}",
                        pairs[index].case.key,
                        difference.scenario,
                        difference.category,
                        difference.a,
                        difference.b
                    );
                }
            }
            let all: Vec<String> = undeclared
                .iter()
                .map(|difference| {
                    format!(
                        "{} [{}] #{}",
                        difference.scenario, difference.category, difference.digest
                    )
                })
                .collect();
            results[index] = undeclared
                .into_iter()
                .next()
                .map(|difference| Failure::Behaviour {
                    scenario: difference.scenario,
                    category: difference.category,
                    before: difference.a,
                    after: difference.b,
                    all,
                });
        }
    }
    (results, stats)
}

/// The attribute both sources of a rename fix carry on every element whose own attributes its
/// edits rename (the runner's `MARKER`), naming those props: the declared renames apply there,
/// to those names only, so a fix that renames another element, another attribute of the same
/// element, or a listener added by hand, the same way is still a difference.
const MARKER: &str = "data-equiv-fix";

/// The original and fixed sources of `offer` with [`MARKER`]`="<names>"` written after the tag
/// name of each native element (lower-case tag) whose opening tag holds an edit that renames a
/// declared prop ([`declared_name`]; the innermost tag, when they nest: an element in an
/// attribute's value), naming the props its edits rename. An element whose tag name an edit
/// touches, or a component, gets none (renamed nowhere: compared strictly). One parse and one
/// sweep: the opening tags by start, a stack of the open ones; O((tags + edits) log).
fn marked_sources(input: &Input, offer: &Offer) -> (String, String) {
    let renames = match offer.contract() {
        Contract::Runtime { renames, .. } => renames,
        Contract::SameCode { .. } => Renames::None,
    };
    use oxc_ast_visit::Visit;
    struct Tags(Vec<(usize, usize, usize, bool)>);
    impl<'a> Visit<'a> for Tags {
        fn visit_jsx_opening_element(&mut self, element: &oxc_ast::ast::JSXOpeningElement<'a>) {
            let native = matches!(&element.name, oxc_ast::ast::JSXElementName::Identifier(name)
                if name.name.starts_with(|c: char| c.is_ascii_lowercase()));
            let name_end = oxc_span::GetSpan::span(&element.name).end as usize;
            self.0.push((
                element.span.start as usize,
                element.span.end as usize,
                name_end,
                native,
            ));
            oxc_ast_visit::walk::walk_jsx_opening_element(self, element);
        }
    }
    let source = &input.source;
    let allocator = oxc_allocator::Allocator::default();
    let document = solid_kernel::Document::new(source, &input.filename);
    let mut tags = Tags(Vec::new());
    if let Ok(module) = solid_syntax::parse(&allocator, &document) {
        tags.visit_program(&module.program);
    }
    tags.0.sort_unstable();
    let mut edits: Vec<&Edit> = offer.edits.iter().collect();
    edits.sort_by_key(|edit| (edit.start, edit.end));
    // Each edit's innermost enclosing opening tag: a sweep by position.
    let mut points: BTreeMap<usize, BTreeSet<String>> = BTreeMap::new();
    let mut open: Vec<(usize, usize, usize, bool)> = Vec::new();
    let mut next = 0;
    for edit in &edits {
        while next < tags.0.len() && tags.0[next].0 <= edit.start {
            let tag = tags.0[next];
            while open.last().is_some_and(|top| top.1 <= tag.0) {
                open.pop();
            }
            open.push(tag);
            next += 1;
        }
        while open.last().is_some_and(|top| top.1 < edit.end) {
            open.pop();
        }
        if let Some(&(_, _, name_end, native)) = open.last()
            && native
            && edit.start >= name_end
            && let Some(name) = declared_name(source, edit, renames)
        {
            let names = points.entry(name_end).or_default();
            match renames {
                // A style key's rename marks the element's `style`, which the runner reads as
                // its declaration block, and the key renamed there (`style:fontSize`): the
                // same key on another element is not renamed.
                Renames::Styles => {
                    names.insert("style".to_owned());
                    names.insert(format!("style:{name}"));
                }
                _ => {
                    names.insert(name.to_owned());
                }
            }
        }
    }
    // The original with the marks; the fixed source by the same walk, each mark moved by the
    // edits before it (an edit never spans a mark: it starts after its tag's name).
    let marks: Vec<String> = points
        .values()
        .map(|names| {
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            format!(" {MARKER}=\"{}\"", names.join(" "))
        })
        .collect();
    let mark = |text: &str, points: &mut dyn Iterator<Item = usize>| {
        let mut out =
            String::with_capacity(text.len() + marks.iter().map(String::len).sum::<usize>());
        let mut at = 0;
        for (point, mark) in points.zip(&marks) {
            out.push_str(&text[at..point]);
            out.push_str(mark);
            at = point;
        }
        out.push_str(&text[at..]);
        out
    };
    let original = mark(source, &mut points.keys().copied());
    let mut shift: isize = 0;
    let mut pending = edits.iter().peekable();
    let moved: Vec<usize> = points
        .keys()
        .map(|&point| {
            while let Some(edit) = pending.next_if(|edit| edit.end <= point) {
                shift += edit.replacement.len() as isize - (edit.end - edit.start) as isize;
            }
            (point as isize + shift) as usize
        })
        .collect();
    let fixed = mark(&offer.apply(source), &mut moved.into_iter());
    (original, fixed)
}

/// The renames `offer` declares ([`Renames`]): each edit's original text names the prop it
/// renames (`className`, `"onclick"`, a `key={…}` it removes); what that prop means renamed is
/// the rule's mapping, so an edit that writes another name (another event) is not excused.
/// Linear in the edits' text.
pub fn fix_renames(case: &Case, offer: &Offer) -> solid_equiv::FixRename {
    let Contract::Runtime { renames, .. } = offer.contract() else {
        return solid_equiv::FixRename::default();
    };
    if renames == Renames::Imports {
        return solid_equiv::FixRename {
            imports: import_renames(case, offer),
            ..solid_equiv::FixRename::default()
        };
    }
    // Sets: a `--fix` of many edits stays linear.
    let mut attributes = BTreeSet::new();
    let mut handlers = BTreeSet::new();
    let mut constants = BTreeSet::new();
    let mut style_renames = BTreeSet::new();
    let source = &case.input.source;
    for edit in &offer.edits {
        let Some(name) = declared_name(source, edit, renames) else {
            continue;
        };
        match renames {
            Renames::None => {}
            Renames::ReactProps => {
                let to = match name {
                    "className" => Some("class"),
                    "htmlFor" => Some("for"),
                    "key" => None,
                    _ => continue,
                };
                attributes.insert((name.to_owned(), to.map(str::to_owned)));
            }
            Renames::EventHandlers => {
                let bytes = name.as_bytes();
                let event = name[2..].to_ascii_lowercase();
                // React's double click is the DOM's `dblclick`.
                let expected = if event == "doubleclick" {
                    "dblclick".to_owned()
                } else {
                    event.clone()
                };
                if bytes[2].is_ascii_lowercase() {
                    // An attribute: the handler it was meant to be.
                    handlers.insert((name.to_owned(), expected));
                } else {
                    // A listener: React's spelling binds the DOM's event; a constant a spread
                    // binds is the attribute.
                    if event == "doubleclick" {
                        handlers.insert((name.to_owned(), expected));
                    }
                    constants.insert((name.to_owned(), name.to_ascii_lowercase()));
                }
            }
            Renames::Styles => {
                style_renames.insert((name.to_owned(), kebab_case(name)));
            }
            Renames::Imports => {}
        }
    }
    solid_equiv::FixRename {
        attributes: attributes.into_iter().collect(),
        handlers: handlers.into_iter().collect(),
        constants: constants.into_iter().collect(),
        style_renames: style_renames.into_iter().collect(),
        imports: Vec::new(),
    }
}

/// [`Renames::Imports`]: the value specifiers of the original's imports of `solid-js` and
/// `@solidjs/web` that an edit of `offer` touches (overlaps the specifier, or the declaration's
/// module, which a move rewrites when the specifier is alone), each with what the rule's table
/// says it means: `(module, name, meant module, meant name)`. Read from the original and the
/// rule's table, never from what the edits write, so a fix that moves another name, or to
/// another module, is not excused. One pass over the module's top-level statements.
fn import_renames(case: &Case, offer: &Offer) -> Vec<(String, String, String, String)> {
    use oxc_ast::ast::{ImportDeclarationSpecifier, Statement};
    let source = case.input.source.as_str();
    let allocator = oxc_allocator::Allocator::default();
    let document = solid_kernel::Document::new(source, &case.input.filename);
    let Ok(module) = solid_syntax::parse(&allocator, &document) else {
        return Vec::new();
    };
    let touched = |span: oxc_span::Span| {
        let (start, end) = (span.start as usize, span.end as usize);
        offer
            .edits
            .iter()
            .any(|edit| edit.start < end && edit.end > start)
    };
    let mut found = BTreeSet::new();
    for statement in &module.program.body {
        let Statement::ImportDeclaration(declaration) = statement else {
            continue;
        };
        let Some(written @ ("solid-js" | "@solidjs/web")) = declaration.source.value.as_str()
        else {
            continue;
        };
        if declaration.import_kind.is_type() {
            continue;
        }
        let moved = touched(declaration.source.span);
        for specifier in declaration.specifiers.iter().flatten() {
            let ImportDeclarationSpecifier::ImportSpecifier(specifier) = specifier else {
                continue;
            };
            if specifier.import_kind.is_type() || !(moved || touched(specifier.span)) {
                continue;
            }
            let name = specifier.imported.name();
            let meant = match offer.rule.as_str() {
                "solid/imports" => solid_check::preferred_source(&name)
                    .filter(|preferred| *preferred != written)
                    .map(|preferred| (preferred, name.as_str())),
                "solid/removed-api" => REMOVED_API_RENAMES
                    .iter()
                    .find(|(old, _)| *old == name.as_str())
                    .map(|(_, new)| (written, *new)),
                _ => None,
            };
            if let Some((module, meant)) = meant {
                found.insert((
                    written.to_owned(),
                    name.to_string(),
                    module.to_owned(),
                    meant.to_owned(),
                ));
            }
        }
    }
    found.into_iter().collect()
}

/// A camelCase name's kebab spelling, as `solid/style-prop` maps it: `-` and the lowercase
/// letter for each ASCII uppercase one (`WebkitTransform`: `-webkit-transform`).
fn kebab_case(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 4);
    for c in name.chars() {
        if c.is_ascii_uppercase() {
            out.push('-');
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// The prop `edit` renames, by its name in the original source, when the contract declares it
/// (`className`, `htmlFor`, `key`; `on<event>`) and the edit writes what the rule maps it to:
/// `None` for any other edit.
fn declared_name<'s>(source: &'s str, edit: &Edit, renames: Renames) -> Option<&'s str> {
    let text = source.get(edit.start..edit.end)?;
    let text = text.trim_start().trim_start_matches(['"', '\'']);
    let end = text
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '$' || c == '-'))
        .unwrap_or(text.len());
    let name = &text[..end];
    // The replacement writes what the rule maps the name to: `class`, `for`, nothing for `key`
    // (an edit that rewrites `key="a"` as `key="b"` renames nothing), another `on` name.
    let replacement = edit.replacement.trim_start();
    let declared = match renames {
        Renames::None | Renames::Imports => false,
        Renames::ReactProps => match name {
            "className" => {
                replacement.starts_with("class") && !replacement.starts_with("className")
            }
            "htmlFor" => replacement.starts_with("for"),
            "key" => edit.replacement.trim().is_empty(),
            _ => false,
        },
        Renames::EventHandlers => {
            name.len() >= 3
                && name.starts_with("on")
                && name.bytes().all(|byte| byte.is_ascii_alphabetic())
                && replacement
                    .trim_start_matches(['"', '\''])
                    .starts_with("on")
        }
        // The key, quoted or not, as its kebab spelling in double quotes (a shorthand keeps
        // its value: `"font-size": fontSize`).
        Renames::Styles => {
            let renamed = format!("\"{}\"", kebab_case(name));
            name.bytes().any(|byte| byte.is_ascii_uppercase())
                && (replacement == renamed
                    || replacement.strip_prefix(&renamed).is_some_and(|rest| {
                        rest.trim_start().strip_prefix(':').map(str::trim) == Some(name)
                    }))
        }
    };
    declared.then_some(name)
}

#[derive(Clone, Copy, Debug, Default)]
pub struct RuntimeStats {
    /// Pairs run.
    pub pairs: usize,
    /// Of them, pairs whose original rendered a non-empty DOM.
    pub rendered: usize,
    /// Pairs not comparable: the code never finished, the original throws on its first
    /// render, or the input is a runtime spec.
    pub not_comparable: usize,
}

/// A fix that failed its check.
#[derive(Clone, Debug)]
pub struct Finding {
    pub case: Case,
    pub offer: Offer,
    pub failure: Failure,
}

impl Finding {
    /// The finding's identity in a known list: rule, input key, fix message.
    pub fn id(&self) -> (String, String, String) {
        (
            self.offer.rule.clone(),
            self.case.key.clone(),
            self.offer.fix.clone(),
        )
    }
}

#[derive(Clone, Debug, Default)]
pub struct Stats {
    pub cases: usize,
    /// Of them, inputs that are no valid program (a name declared twice: the fuzzer writes
    /// some, the compiler accepts them), left out.
    pub invalid: usize,
    /// Fixes checked, by rule.
    pub fixes: BTreeMap<String, usize>,
    /// Of them, fixes that changed the code and ran under `solid_equiv`.
    pub runtime: RuntimeStats,
    /// Of them, fixes the type half compared: to a TypeScript file TypeScript accepts.
    pub typed: usize,
    /// The inputs on which TypeScript 6's and 7's pragma scanners disagree ([`pragmas`]).
    pub pragmas: Vec<Pragma>,
}

/// An input on which the two pinned TypeScripts disagree on whether they check it: their
/// pragma scanners read its leading comments differently (`@ts-nocheck` after a no-break space,
/// `@ts-nocheck2`). A rule that relies on TypeScript checking a file must answer Unknown there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pragma {
    pub key: String,
    /// Whether TypeScript 6.0.3 checks the input.
    pub ts6: bool,
    /// Whether TypeScript 7.0.2 checks the input.
    pub ts7: bool,
}

/// The whole check on `cases`: every rule's every fix. `threads` compile in parallel and run
/// `solid_equiv`'s workers.
pub fn check(cases: &[Case], rules: &str, threads: usize) -> (Stats, Vec<Finding>) {
    let tasks = fix_tasks();
    let next = AtomicUsize::new(0);
    let findings = Mutex::new(Vec::new());
    let pairs = Mutex::new(Vec::new());
    let fixes = Mutex::new(BTreeMap::<String, usize>::new());
    // The offers the type half checks: by case index, each fix that passed the static half.
    let typed = Mutex::new(Vec::<(usize, Offer)>::new());
    let specs = AtomicUsize::new(0);
    let invalid = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..threads.max(1) {
            scope.spawn(|| {
                loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some(case) = cases.get(index) else { break };
                    if !valid(&case.input) {
                        invalid.fetch_add(1, Ordering::Relaxed);
                        continue;
                    }
                    let offers = offers(case, &tasks, rules);
                    if offers.is_empty() {
                        continue;
                    }
                    let before = Before::new(&case.input, &tasks);
                    let checked = type_checked(case);
                    for offer in offers {
                        *fixes.lock().unwrap().entry(offer.rule.clone()).or_default() += 1;
                        let verdict = check_offer(case, &offer, &before);
                        if checked && !matches!(verdict, Verdict::Fail(_)) {
                            typed.lock().unwrap().push((index, offer.clone()));
                        }
                        match verdict {
                            Verdict::Pass => {}
                            Verdict::Fail(failure) => findings.lock().unwrap().push(Finding {
                                case: case.clone(),
                                offer,
                                failure,
                            }),
                            // A runtime spec's tests pin implementation details (hydration
                            // keys' bytes): no oracle for a fix. Its static half still ran.
                            Verdict::Run
                                if solid_equiv::graph::spec_mode(&case.input).is_some() =>
                            {
                                specs.fetch_add(1, Ordering::Relaxed);
                            }
                            Verdict::Run => pairs.lock().unwrap().push(Pair {
                                case: case.clone(),
                                offer,
                            }),
                        }
                    }
                }
            });
        }
    });
    let mut findings = findings.into_inner().unwrap();
    let mut pairs = pairs.into_inner().unwrap();
    pairs.sort_by(|a, b| {
        (&a.case.key, &a.offer.rule, &a.offer.fix, &a.offer.edits).cmp(&(
            &b.case.key,
            &b.offer.rule,
            &b.offer.fix,
            &b.offer.edits,
        ))
    });
    let (results, mut runtime) = run_pairs(&pairs, threads);
    runtime.not_comparable += specs.into_inner();
    for (pair, failure) in pairs.into_iter().zip(results) {
        if let Some(failure) = failure {
            findings.push(Finding {
                case: pair.case,
                offer: pair.offer,
                failure,
            });
        }
    }
    // The type half, on the offers no other half failed: one finding per offer.
    let failed: BTreeSet<(String, String, String, Vec<Edit>)> = findings
        .iter()
        .map(|finding| {
            let (rule, key, fix) = finding.id();
            (rule, key, fix, finding.offer.edits.clone())
        })
        .collect();
    let mut typed = typed.into_inner().unwrap();
    typed.sort_by_key(|(index, _)| *index);
    let mut groups: Vec<(usize, Vec<Offer>)> = Vec::new();
    for (index, offer) in typed {
        match groups.last_mut() {
            Some((last, offers)) if *last == index => offers.push(offer),
            _ => groups.push((index, vec![offer])),
        }
    }
    let asked: Vec<(&Case, Vec<String>)> = groups
        .iter()
        .map(|(index, offers)| {
            let case = &cases[*index];
            let fixed = offers
                .iter()
                .map(|offer| offer.apply(&case.input.source))
                .collect();
            (case, fixed)
        })
        .collect();
    let answers = typecheck(&asked);
    let mut typed_compared = 0;
    for ((index, offers), answers) in groups.into_iter().zip(answers) {
        for (offer, answer) in offers.into_iter().zip(answers) {
            if answer != Typed::NotCompared {
                typed_compared += 1;
            }
            let Typed::Rejected(error) = answer else {
                continue;
            };
            let case = &cases[index];
            let id = (
                offer.rule.clone(),
                case.key.clone(),
                offer.fix.clone(),
                offer.edits.clone(),
            );
            if failed.contains(&id) {
                continue;
            }
            findings.push(Finding {
                case: case.clone(),
                offer,
                failure: Failure::Types { error },
            });
        }
    }
    findings.sort_by(|a, b| a.id().cmp(&b.id()).then(a.offer.edits.cmp(&b.offer.edits)));
    let stats = Stats {
        cases: cases.len(),
        invalid: invalid.into_inner(),
        fixes: fixes.into_inner().unwrap(),
        runtime,
        typed: typed_compared,
        pragmas: pragmas(cases),
    };
    (stats, findings)
}

/// Whether the type half compares `case`: a TypeScript dialect (`.ts`, `.tsx`, `.mts`, `.cts`)
/// that does not open with the canonical `// @ts-nocheck` line, which every TypeScript reads.
/// Any other spelling (`// @ts-nocheck2`, `//\u{a0}@ts-nocheck`: one TypeScript version's
/// pragma and not another's) is left to the type half's TypeScript, which checks the original
/// and the fixed source alike.
pub fn type_checked(case: &Case) -> bool {
    let name = &case.input.filename;
    [".ts", ".tsx", ".mts", ".cts"]
        .iter()
        .any(|extension| name.ends_with(extension))
        && !case.input.source.starts_with("// @ts-nocheck\n")
}

/// The inputs of `cases` on which TypeScript 6's and 7's pragma scanners disagree
/// (`typecheck.cjs`'s pragma probe): every TypeScript or JavaScript input that writes `@ts-`,
/// each distinct leading comment region probed once by each version.
pub fn pragmas(cases: &[Case]) -> Vec<Pragma> {
    let asked: Vec<&Case> = cases
        .iter()
        .filter(|case| {
            let name = &case.input.filename;
            [".ts", ".tsx", ".mts", ".cts", ".js", ".jsx", ".mjs", ".cjs"]
                .iter()
                .any(|extension| name.ends_with(extension))
                && case.input.source.to_ascii_lowercase().contains("@ts-")
        })
        .collect();
    if asked.is_empty() {
        return Vec::new();
    }
    let input = serde_json::json!({
        "pragmas": asked
            .iter()
            .map(|case| serde_json::json!({
                "filename": case.input.filename,
                "source": case.input.source,
            }))
            .collect::<Vec<_>>(),
    });
    let answers: Vec<Value> =
        serde_json::from_slice(&type_half(&input)).expect("the pragma probe's answers");
    answers
        .into_iter()
        .map(|answer| Pragma {
            key: asked[answer["index"].as_u64().expect("an index") as usize]
                .key
                .clone(),
            ts6: answer["ts6"].as_bool().expect("ts6"),
            ts7: answer["ts7"].as_bool().expect("ts7"),
        })
        .collect()
}

/// Runs `typecheck.cjs` on `input`: its stdout.
fn type_half(input: &Value) -> Vec<u8> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("typecheck.cjs");
    let mut child = Command::new("node")
        .arg(&script)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("node runs the type half (`pnpm install` first)");
    let mut stdin = child.stdin.take().expect("stdin");
    let text = input.to_string();
    let writer = std::thread::spawn(move || stdin.write_all(text.as_bytes()));
    let output = child.wait_with_output().expect("the type half");
    writer
        .join()
        .expect("the type half's input")
        .expect("the type half reads its input");
    assert!(
        output.status.success(),
        "the type half failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

/// What the type half says of a fixed source ([`typecheck`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Typed {
    /// Every configuration rejects the original: a fix to it is not compared.
    NotCompared,
    /// Every configuration that accepts the original accepts the fixed source.
    Accepted,
    /// A configuration accepts the original and reports this on the fixed source (its first
    /// diagnostic: `TS<code> <line>:<column> <message> (tsc <version>, strictNullChecks
    /// <on|off>)`).
    Rejected(String),
}

/// The type half (`typecheck.cjs`, TypeScript 6.0.3 and 7.0.2 from `packages/compiler`'s
/// devDependencies, as the runtime half's Node packages): for each case, what TypeScript says
/// of each of its fixed sources, under `strict` with Solid 2.0.4's JSX types
/// (`jsxImportSource: "@solidjs/web"`), in four configurations (each version, with
/// `strictNullChecks` on and off). A fix is rejected when a configuration that accepts the
/// original rejects it. Per configuration two programs: every original, then every fixed source
/// of an accepted one, each file a module of its own.
pub fn typecheck(cases: &[(&Case, Vec<String>)]) -> Vec<Vec<Typed>> {
    if cases.is_empty() {
        return Vec::new();
    }
    let input = serde_json::json!({
        "cases": cases
            .iter()
            .map(|(case, fixed)| serde_json::json!({
                "filename": case.input.filename,
                "source": case.input.source,
                "fixed": fixed,
            }))
            .collect::<Vec<_>>(),
    });
    let answers: Vec<Vec<Value>> =
        serde_json::from_slice(&type_half(&input)).expect("the type half's answers");
    assert_eq!(answers.len(), cases.len(), "an answer per case");
    answers
        .into_iter()
        .map(|answers| {
            answers
                .into_iter()
                .map(|answer| match answer {
                    Value::Bool(false) => Typed::NotCompared,
                    Value::String(error) => Typed::Rejected(error),
                    _ => Typed::Accepted,
                })
                .collect()
        })
        .collect()
}

/// A smaller input on which `finding`'s rule still offers a fix with the same message that
/// fails the same way (whole lines, then characters). Runtime failures rerun `solid_equiv`
/// for every candidate: slow, for reports only.
pub fn minimize(finding: &Finding) -> Case {
    let tasks = fix_tasks();
    let rules = one_rule(&finding.offer.rule);
    let want = finding.failure.signature();
    let keeps = |source: &str| -> bool {
        let case = Case {
            input: Input {
                source: source.to_owned(),
                ..finding.case.input.clone()
            },
            ..finding.case.clone()
        };
        let offers: Vec<Offer> = offers(&case, &tasks, &rules)
            .into_iter()
            .filter(|offer| offer.fix == finding.offer.fix)
            .collect();
        if offers.is_empty() {
            return false;
        }
        let before = Before::new(&case.input, &tasks);
        for offer in offers {
            let fixed = offer.apply(&case.input.source);
            let failure = match check_offer(&case, &offer, &before) {
                Verdict::Pass => None,
                Verdict::Fail(failure) => Some(failure),
                Verdict::Run => {
                    let pair = Pair {
                        case: case.clone(),
                        offer,
                    };
                    run_pairs(std::slice::from_ref(&pair), 1).0.remove(0)
                }
            };
            let failure = failure.or_else(|| {
                if want != "types" || !type_checked(&case) {
                    return None;
                }
                match typecheck(&[(&case, vec![fixed])]).remove(0).remove(0) {
                    Typed::Rejected(error) => Some(Failure::Types { error }),
                    _ => None,
                }
            });
            if failure.is_some_and(|failure| failure.signature() == want) {
                return true;
            }
        }
        false
    };
    let mut source = finding.case.input.source.clone();
    for unit_is_line in [true, false] {
        let mut units: Vec<String> = if unit_is_line {
            source.split_inclusive('\n').map(str::to_owned).collect()
        } else {
            source.chars().map(String::from).collect()
        };
        if !unit_is_line && units.len() > 1_500 {
            break;
        }
        let mut chunk = (units.len() / 2).max(1);
        loop {
            let mut start = 0;
            let mut removed = false;
            while start < units.len() {
                let end = (start + chunk).min(units.len());
                let candidate: String = units[..start].concat() + &units[end..].concat();
                if keeps(&candidate) {
                    units.drain(start..end);
                    removed = true;
                } else {
                    start = end;
                }
            }
            if chunk == 1 && !removed {
                break;
            }
            if !removed {
                chunk = (chunk / 2).max(1);
            }
        }
        source = units.concat();
    }
    Case {
        input: Input {
            source,
            ..finding.case.input.clone()
        },
        ..finding.case.clone()
    }
}

// The inputs.

/// The in-repo inputs `solid_diff` reads (conformance, probes, pass fixtures): JSX only, never
/// the fetched corpus (so the check is the same in every checkout). Checked as a project that
/// does not type-check JavaScript (`check_js: false`).
pub fn golden_cases() -> Vec<Case> {
    solid_diff::inputs::discover()
        .into_iter()
        .filter(|input| input.kind == InputKind::Jsx && !input.in_corpus())
        .map(|input| Case {
            key: input.key(),
            check_js: Some(false),
            input,
        })
        .collect()
}

/// The fetched real-world corpus's JSX files (`node packages/compiler/scripts/corpus.mjs
/// fetch`): for a manual run, never the gate's.
pub fn corpus_cases() -> Vec<Case> {
    solid_diff::inputs::discover()
        .into_iter()
        .filter(|input| input.kind == InputKind::Jsx && input.in_corpus())
        .map(|input| Case {
            key: input.key(),
            check_js: Some(false),
            input,
        })
        .collect()
}

/// The `.tsx`/`.jsx` files of `dir` (reproductions), sorted.
pub fn dir_cases(dir: &Path) -> Vec<Case> {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "tsx" || extension == "jsx")
        })
        .collect();
    paths.sort();
    paths
        .into_iter()
        .map(|path| {
            let filename = path.file_name().unwrap().to_string_lossy().into_owned();
            Case {
                key: path.to_string_lossy().into_owned(),
                check_js: Some(false),
                input: Input {
                    source: std::fs::read_to_string(&path).expect("a reproduction"),
                    kind: InputKind::of(&filename),
                    filename,
                    path,
                },
            }
        })
        .collect()
}

/// The reproductions of fixes that failed their check (`crates/solid_fuzz/fixes/`), keyed by
/// their path in the repository: the gate keeps them failing until their rule is fixed.
pub fn reproduction_cases() -> Vec<Case> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixes");
    dir_cases(&dir)
        .into_iter()
        .map(|case| Case {
            key: case.input.key(),
            ..case
        })
        .collect()
}

/// The fuzzer's inputs `start..start + iterations` of `seed` (generated and mutated: the mutation
/// seeds leave out the corpus, as [`golden_cases`]).
pub fn fuzz_cases(seed: u64, start: u64, iterations: u64) -> Vec<Case> {
    let seeds: Vec<Input> = crate::seeds()
        .into_iter()
        .filter(|input| !input.in_corpus())
        .collect();
    (start..start + iterations)
        .map(|index| {
            let input = crate::input(seed, index, crate::Mode::Both, &seeds);
            Case {
                key: format!("fuzz/{seed:x}/{index}"),
                check_js: Some(false),
                input,
            }
        })
        .collect()
}

/// The sources the rules' own tests check (`crates/solid_check/tests/**/*.rs`): every string
/// literal that may be a module, each as TSX, as TSX under `// @ts-nocheck`, and as JavaScript
/// no program type-checks (the rules that report only what TypeScript accepts look at those).
pub fn rule_test_cases() -> Vec<Case> {
    let dir = solid_diff::repo_dir().join("crates/solid_check/tests");
    let mut files = Vec::new();
    collect_rs(&dir, &mut files);
    files.sort();
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for file in files {
        let text = std::fs::read_to_string(&file).expect("a test file");
        let key = file
            .strip_prefix(solid_diff::repo_dir())
            .unwrap_or(&file)
            .to_string_lossy()
            .replace('\\', "/");
        for literal in string_literals(&text) {
            if literal.len() < 8 || !(literal.contains('<') || literal.contains("props")) {
                continue;
            }
            if !seen.insert(literal.clone()) {
                continue;
            }
            let hash = fnv(&literal);
            for (suffix, filename, source, check_js) in [
                ("", "input.tsx", literal.clone(), None),
                (
                    "/nocheck",
                    "input.tsx",
                    format!("// @ts-nocheck\n{literal}"),
                    None,
                ),
                ("/js", "input.jsx", literal.clone(), Some(false)),
            ] {
                out.push(Case {
                    key: format!("{key}#{hash:08x}{suffix}"),
                    check_js,
                    input: Input {
                        path: PathBuf::from(format!("{key}#{hash:08x}{suffix}")),
                        filename: filename.to_owned(),
                        kind: InputKind::Jsx,
                        source,
                    },
                });
            }
        }
    }
    out
}

fn collect_rs(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_rs(&path, out);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            out.push(path);
        }
    }
}

fn fnv(text: &str) -> u32 {
    let mut hash: u32 = 0x811c_9dc5;
    for byte in text.bytes() {
        hash ^= u32::from(byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash
}

/// The string literals of Rust source `text`, their escapes decoded (`"…"`, `r"…"`, `r#"…"#`;
/// comments and character literals skipped).
pub fn string_literals(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    let identifier = |c: char| c.is_alphanumeric() || c == '_';
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if c == '/' && next == Some('/') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
        } else if c == '/' && next == Some('*') {
            let mut depth = 0;
            while i < chars.len() {
                if chars[i] == '/' && chars.get(i + 1) == Some(&'*') {
                    depth += 1;
                    i += 2;
                } else if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
                    depth -= 1;
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    i += 1;
                }
            }
        } else if c == 'r'
            && (next == Some('"') || next == Some('#'))
            && (i == 0 || !identifier(chars[i - 1]))
        {
            let mut j = i + 1;
            let mut hashes = 0;
            while chars.get(j) == Some(&'#') {
                hashes += 1;
                j += 1;
            }
            if chars.get(j) != Some(&'"') {
                i += 1;
                continue;
            }
            j += 1;
            let start = j;
            loop {
                if j >= chars.len() {
                    break;
                }
                if chars[j] == '"' && (1..=hashes).all(|k| chars.get(j + k) == Some(&'#')) {
                    break;
                }
                j += 1;
            }
            out.push(chars[start..j.min(chars.len())].iter().collect());
            i = j + 1 + hashes;
        } else if c == '"' {
            let mut j = i + 1;
            let mut value = String::new();
            while j < chars.len() && chars[j] != '"' {
                if chars[j] == '\\' {
                    j += 1;
                    match chars.get(j) {
                        Some('n') => value.push('\n'),
                        Some('t') => value.push('\t'),
                        Some('r') => value.push('\r'),
                        Some('0') => value.push('\0'),
                        Some('\\') => value.push('\\'),
                        Some('"') => value.push('"'),
                        Some('\'') => value.push('\''),
                        Some('\n') => {
                            while chars.get(j + 1).is_some_and(|c| c.is_whitespace()) {
                                j += 1;
                            }
                        }
                        Some('x') => {
                            let hex: String =
                                chars[j + 1..(j + 3).min(chars.len())].iter().collect();
                            if let Ok(code) = u8::from_str_radix(&hex, 16) {
                                value.push(code as char);
                            }
                            j += 2;
                        }
                        Some('u') => {
                            let close = chars[j..].iter().position(|&c| c == '}').map(|p| j + p);
                            if let Some(close) = close {
                                let hex: String = chars[j + 2..close].iter().collect();
                                if let Some(ch) =
                                    u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32)
                                {
                                    value.push(ch);
                                }
                                j = close;
                            }
                        }
                        Some(other) => value.push(*other),
                        None => {}
                    }
                    j += 1;
                } else {
                    value.push(chars[j]);
                    j += 1;
                }
            }
            out.push(value);
            i = j + 1;
        } else if c == '\'' {
            // A character literal (`'"'`, `'\''`) or a lifetime.
            if next == Some('\\') {
                let close = chars[i + 2..].iter().position(|&c| c == '\'');
                i = close.map_or(i + 1, |p| i + 2 + p + 1);
            } else if chars.get(i + 2) == Some(&'\'') {
                i += 3;
            } else {
                i += 1;
            }
        } else {
            i += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literals() {
        let text = r####"let a = "x\"y"; // "not"
let b = r#"<div a="1" />"#; let c = '"'; let d = '\''; fn f<'a>() {}
/* "no" */ let e = "multi\
    line";"####;
        assert_eq!(
            string_literals(text),
            vec!["x\"y", "<div a=\"1\" />", "multiline"]
        );
    }

    #[test]
    fn utf16_offsets() {
        assert_eq!(utf16_to_bytes("a😀b"), vec![0, 1, 1, 5, 6]);
    }
}

#[cfg(test)]
mod location_tests {
    #[test]
    fn locations_are_masked() {
        assert_eq!(
            super::without_locations(
                r#"f("a.tsx:12:37", "a.tsx:x", "b.tsx:1:2")"#,
                "a.tsx",
                "f()"
            ),
            r#"f("a.tsx:#:#", "a.tsx:x", "b.tsx:1:2")"#
        );
    }

    /// sol-pr40 P1: a location the source itself writes (a string the user wrote) is kept, so a
    /// fix that changes it changes the code; the compiler's own beside it is masked.
    #[test]
    fn written_locations_are_kept() {
        let source = r#"<b title="a.tsx:12:37" />"#;
        assert_eq!(
            super::without_locations(r#"t("a.tsx:12:37", { loc: "a.tsx:3:4" })"#, "a.tsx", source),
            r#"t("a.tsx:12:37", { loc: "a.tsx:#:#" })"#
        );
    }
}

#[cfg(test)]
mod valid_tests {
    use super::*;

    fn input(source: &str) -> Input {
        Input {
            path: PathBuf::from("input.tsx"),
            filename: "input.tsx".to_owned(),
            source: source.to_owned(),
            kind: InputKind::Jsx,
        }
    }

    #[test]
    fn redeclarations_are_invalid() {
        for source in [
            "import { For } from \"solid-js\";\nconst For = (p) => p.children;",
            "const a = 1; const a = 2;",
        ] {
            assert!(!valid(&input(source)), "{source}");
        }
        assert!(valid(&input("const For = (p) => p.children;")));
    }
}
