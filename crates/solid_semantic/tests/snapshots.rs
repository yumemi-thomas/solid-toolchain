//! The snapshot fact (`solid_semantic::snapshots`): which `const`s of a component hold a value
//! read once, which computations re-run, which functions run after their anchor, and linear
//! cost on many captures, many closures, deep nesting and long derived chains. Runtime agreement
//! (the captured value stale, the read at the use fresh, under Solid 2.0.4) is
//! `solid_equiv/tests/stale_captures.rs`.

use std::fmt::Write as _;

use oxc_allocator::Allocator;
use oxc_ast::ast::{Expression, Function};
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;
use solid_kernel::Document;
use solid_semantic::calls::{Calls, FnId, Host, Scheduled};
use solid_semantic::components::ComponentShapes;
use solid_semantic::evaluation::{Evaluation, Inputs, Slots};
use solid_semantic::snapshots::{
    After, Captures, Imported, Inline, Placements, Premises, Settled, Snapshot, Source, Sources,
    Stores, Timing, Unproven, Unsafe, Unwritten, may_be_opaque, written,
};
use solid_semantic::{AnalysisOptions, Imports, Needs, Origins, Values, analyze, build_scoping};

#[path = "../../solid_check/tests/support/scaling.rs"]
mod scaling;

/// Every input built eagerly (the host builds them on first use).
struct Eager {
    scoping: Scoping,
    imports: Imports,
    calls: Calls,
    values: Values,
    origins: Origins,
    evaluation: Evaluation,
    stores: Stores,
    written: std::cell::RefCell<rustc_hash::FxHashMap<SymbolId, bool>>,
}

impl Sources for Eager {
    fn scoping(&self) -> &Scoping {
        &self.scoping
    }
    fn imports(&self) -> &Imports {
        &self.imports
    }
    fn origins(&self) -> &Origins {
        &self.origins
    }
    fn calls(&self) -> &Calls {
        &self.calls
    }
    fn slots(&self, expression: &Expression<'_>) -> Slots {
        let inputs = Inputs {
            scoping: &self.scoping,
            calls: &self.calls,
            values: &self.values,
            origins: &self.origins,
            imports: &self.imports,
        };
        self.evaluation.slots(&inputs, expression)
    }
    fn written(&self, symbol: SymbolId) -> bool {
        *self
            .written
            .borrow_mut()
            .entry(symbol)
            .or_insert_with(|| written(&self.scoping, symbol))
    }
    fn stores(&self) -> &Stores {
        &self.stores
    }
    fn solid(&self) -> Imported {
        Imported::of(&self.imports)
    }
}

struct Facts {
    source: String,
    eager: Eager,
    settled: Settled,
    placements: Placements,
    /// The module's timing.
    timing: Option<Timing>,
    /// Each component's function and captures.
    components: Vec<(FnId, Captures)>,
}

fn facts(source: &str) -> Facts {
    facts_with(source, Premises::default())
}

fn facts_with(source: &str, premises: Premises) -> Facts {
    let source = format!("{source}\nexport {{}};");
    let allocator = Allocator::default();
    let document = Document::new(&source, "test.tsx");
    let module = solid_syntax::parse(&allocator, &document).unwrap();
    let scoping = build_scoping(&module);
    let imports = Imports::find(&module.program);
    let calls = Calls::find(&module.program, &scoping, &imports, Host::SOLID);
    let values = Values::find(&module.program, &scoping, &imports, None, false);
    let origins = Origins::find(&module.program, &scoping, &imports);
    let opaque = may_be_opaque(&module.program, &scoping);
    let stores = Stores::find(&module.program, &scoping, &calls);
    let eager = Eager {
        scoping,
        imports,
        calls,
        values,
        origins,
        evaluation: Evaluation::new(),
        stores,
        written: Default::default(),
    };
    let analyzed = analyze(&module, Needs::JSX, &AnalysisOptions::default());
    let placements = Placements::find(&module.program, analyzed.jsx(), &eager);
    let shapes = ComponentShapes::find(&module.program);
    let settled = Settled::find(&eager.calls, &eager.stores, &placements);
    struct Found<'e> {
        shapes: &'e ComponentShapes,
        eager: &'e Eager,
        opaque: bool,
        found: Vec<(FnId, Captures)>,
    }
    impl<'a> Visit<'a> for Found<'_> {
        fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
            if self.shapes.contains(function.node_id())
                && let Some(body) = &function.body
            {
                let captures =
                    Captures::find(&function.params, &body.statements, self.eager, self.opaque);
                let id = self.eager.calls.function(function.node_id()).unwrap();
                self.found.push((id, captures));
            }
            walk::walk_function(self, function, flags);
        }
    }
    let mut found = Found {
        shapes: &shapes,
        eager: &eager,
        opaque,
        found: Vec::new(),
    };
    found.visit_program(&module.program);
    let components = found.found;
    let timing = (!eager.calls.opaque())
        .then(|| Timing::find(&eager.calls, &eager.stores, &placements, &settled, premises));
    Facts {
        source,
        eager,
        settled,
        placements,
        timing,
        components,
    }
}

impl Facts {
    fn symbol(&self, name: &str) -> SymbolId {
        self.eager
            .scoping
            .symbol_ids()
            .find(|&symbol| self.eager.scoping.symbol_name(symbol) == name)
            .unwrap_or_else(|| panic!("no binding {name}"))
    }

    fn snapshot(&self, name: &str) -> Option<&Snapshot> {
        let symbol = self.symbol(name);
        self.components
            .iter()
            .find_map(|(_, captures)| captures.snapshot(symbol))
    }

    /// The source a snapshot named `name` was read from, if it is one (intended ones too; one
    /// that waits on a computed source only if that changes).
    fn source(&self, name: &str) -> Option<Source> {
        let snapshot = self.snapshot(name)?;
        let changes = match &self.timing {
            Some(timing) => {
                snapshot.waits_on_a_change(true, |computed| timing.changes(&self.settled, computed))
            }
            None => snapshot.pending.is_empty(),
        };
        if !changes {
            return None;
        }
        Some(snapshot.source)
    }

    fn at(&self, marker: &str) -> FnId {
        let offset = self
            .source
            .find(marker)
            .unwrap_or_else(|| panic!("no {marker}"));
        self.eager.calls.enclosing(offset as u32)
    }

    fn timing(&self) -> &Timing {
        self.timing.as_ref().expect("a timing")
    }

    /// Why `name` is no snapshot.
    fn unproven(&self, name: &str) -> Option<Unproven> {
        let symbol = self.symbol(name);
        self.components
            .iter()
            .find_map(|(_, captures)| captures.unproven(symbol))
    }

    /// The role `After` names for the function holding `marker`, when its anchor is inside the
    /// first component.
    fn later(&self, marker: &str) -> Option<Scheduled> {
        let After { role, anchor } = self.after_any(marker)?;
        self.settled
            .within(self.components.last()?.0, anchor)
            .then_some(role)
    }

    fn reruns(&self, marker: &str) -> Option<solid_semantic::snapshots::Rerun> {
        self.timing().reruns(&self.settled, self.at(marker))
    }

    fn after_any(&self, marker: &str) -> Option<After> {
        self.timing().after(self.at(marker))
    }

    /// The role `After` names for the function holding `marker`, when its anchor is the
    /// function holding `anchor`.
    fn after(&self, marker: &str, anchor: &str) -> Option<Scheduled> {
        let After { role, anchor: at } = self.after_any(marker)?;
        (at == self.at(anchor)).then_some(role)
    }
}

/// Research 2.2: only a write `Calls::changes` shows (`Changes::Shown`) seeds what changes
/// (`Timing::changes`); a source not shown to change and one proven never to seed nothing, so a
/// memo over only them is not shown to change either (silence). A signal `Calls::never` proves
/// inert seeds as on `main`: the timing never asks that proof (#166).
#[test]
fn only_a_shown_write_seeds_what_changes() {
    for (declaration, changes) in [
        (
            "const [a, setA] = createSignal(0);\nsetTimeout(() => setA(1));",
            true,
        ),
        (
            "const [a, setA] = createSignal(0);\nfunction never() { setA(1); }",
            true,
        ),
        ("const [a] = createSignal(0);", false),
        ("const [a, setA] = createSignal(0);", false),
        ("const [a] = createOptimistic(0);", false),
        ("const [a] = createSignal(() => 0);", false),
    ] {
        let f = facts(&format!(
            "import {{ createSignal, createOptimistic, createMemo }} from 'solid-js';\n{declaration}\nconst m = createMemo(() => a() + 1);"
        ));
        assert_eq!(
            f.timing().changes(&f.settled, f.symbol("m")),
            changes,
            "{declaration}"
        );
    }
}

#[test]
fn sources() {
    let f = facts(
        "import { createSignal, createMemo, createStore, merge } from 'solid-js';\nexport function A(raw) {\n  'body';\n  const props = merge({ a: 1 }, raw);\n  const [count, setCount] = createSignal(0);\n  const [state, setState] = createStore({ user: { name: '' } });\n  const double = createMemo(() => count() * 2);\n  const overProp = createMemo(() => raw.n);\n  const [still] = createSignal(1);\n  setCount(1); setState((draft) => { draft.user.name = 'b'; });\n  const p = raw.a;\n  const m = props.a;\n  const c = count();\n  const d = double();\n  const o = overProp();\n  const s = state.user.name;\n  const { name } = state.user;\n  const [first] = [count()];\n  const never = still();\n  const sum = count() + raw.a;\n  const late = SIZE ? raw.a : 0;\n  const both = raw.a ? raw.b : 0;\n  const mixed = `${raw.a}-${raw.data.type}`;\n  const alone = `${raw.data.type}`;\n  const opaque = `${raw.data.type}${compute(raw.a)}`;\n  return <i />;\n}\nconst SIZE = 1;",
    );
    assert_eq!(f.source("p"), Some(Source::Props));
    assert_eq!(f.source("m"), Some(Source::Props));
    assert_eq!(f.source("c"), Some(Source::Signal));
    assert_eq!(f.source("d"), Some(Source::Memo));
    // A memo over a prop changes when its function re-runs (the props premise).
    assert_eq!(f.source("o"), Some(Source::Memo));
    assert_eq!(f.source("s"), Some(Source::Store));
    assert_eq!(f.source("name"), Some(Source::Store));
    let name = f.snapshot("name").unwrap();
    assert_eq!(name.member.as_deref(), Some("name"));
    // One proven source's read: the read can be written at a use.
    for exact in ["p", "m", "c", "d", "o", "s", "name"] {
        assert_eq!(f.snapshot(exact).unwrap().inline, Inline::Exact, "{exact}");
    }
    // An array literal is no read; a signal nothing writes never changes.
    assert_eq!(f.source("first"), None);
    assert_eq!(f.source("never"), None);
    // The first source in evaluation order; derived from more than one read: never inlined.
    let sum = f.snapshot("sum").unwrap();
    assert_eq!(sum.source, Source::Signal);
    assert!(sum.derived);
    assert_eq!(sum.inline, Inline::Unproven(Unsafe::Computed));
    // A member of a value beside a prop: no evidence, and the value is stale by the prop.
    let mixed = f.snapshot("mixed").unwrap();
    assert_eq!(mixed.source, Source::Props);
    assert_eq!(mixed.inline, Inline::Unproven(Unsafe::Computed));
    assert_eq!(f.source("alone"), None);
    assert_eq!(f.unproven("alone"), Some(Unproven::Field));
    // A leaf the fact does not read at all still decides nothing.
    assert_eq!(f.source("opaque"), None);
    assert_eq!(f.unproven("opaque"), None);
    // A read only on a branch that may not run is no evidence; the test's is.
    assert_eq!(f.source("late"), None);
    assert_eq!(f.source("both"), Some(Source::Props));
    // The component's snapshots, in source order (`never` waits on a signal nothing writes).
    let names: Vec<&str> = f.components[0]
        .1
        .iter()
        .map(|(symbol, _)| f.eager.scoping.symbol_name(symbol))
        .collect();
    assert_eq!(
        names,
        [
            "p", "m", "c", "d", "o", "s", "name", "never", "sum", "both", "mixed"
        ]
    );
}

/// A change to a source is not a change to every value read from it (review of PR #4,
/// blocker 5): each of these reads a source, and none is a snapshot.
#[test]
fn a_changed_source_is_not_a_changed_value() {
    let f = facts(
        "import { createSignal, createMemo, createStore, createProjection, merge, omit } from 'solid-js';\nexport function A(props) {\n  const [user, setUser] = createSignal({ name: '' });\n  const [items, setItems] = createSignal([]);\n  const [state, setState] = createStore({ n: 1, fixed: 1, user: { name: '' }, list: [] });\n  const [made] = createStore((d) => { d.n = user().name; }, { n: '' });\n  const projected = createProjection((d) => { d.n = user().name; }, { n: '' });\n  setUser({ name: 'b' }); setItems([1]);\n  setState((d) => { d.n = 2; d.user.name = 'b'; d.list.push(1); });\n  const rest = omit(props, 'n');\n  const shadowed = merge(props, { n: 1 });\n  const defaulted = merge({ n: 1 }, props);\n  const unknown = merge(props, other);\n  const constant = createMemo(() => { user(); return 'FIXED'; });\n  const discarded = createMemo(() => (user(), 'FIXED'));\n  const voided = createMemo(() => void user());\n  const computed = createMemo(() => user().name);\n  const later = createMemo(async () => { await 0; return user(); });\n  const deep = props.user.name;\n  const field = user().name;\n  const { name } = user();\n  const [first] = items();\n  const hidden = rest.n;\n  const kept = rest.m;\n  const shadow = shadowed.n;\n  const open = shadowed.m;\n  const fallback = defaulted.n;\n  const lost = unknown.n;\n  const untouched = state.fixed;\n  const written = state.n;\n  const identity = state.user;\n  const inner = state.user.name;\n  const list = state.list;\n  const length = state.list.length;\n  const { fixed, n } = state;\n  const derived = made.n;\n  const projection = projected.n;\n  const same = constant();\n  const comma = discarded();\n  const nothing = voided();\n  const fresh = computed();\n  const awaited = later();\n  return <i />;\n}",
    );
    // A member of a value: the prop or the signal may be replaced while the member stays.
    for name in ["deep", "field", "name"] {
        assert_eq!(f.source(name), None, "{name}");
        assert_eq!(f.unproven(name), Some(Unproven::Field), "{name}");
    }
    // An array pattern reads through the iterator.
    assert_eq!(f.source("first"), None);
    assert_eq!(f.unproven("first"), Some(Unproven::Iterated));
    // `omit`'s key, a key a later argument of `merge` defines.
    for name in ["hidden", "shadow"] {
        assert_eq!(f.source(name), None, "{name}");
        assert_eq!(f.unproven(name), Some(Unproven::Hidden), "{name}");
    }
    for name in ["kept", "open", "fallback"] {
        assert_eq!(f.source(name), Some(Source::Props), "{name}");
    }
    // `merge` with an argument the fact does not read derives nothing.
    assert_eq!(f.source("lost"), None);
    // A store's path: written at it or above it, not below it and not beside it.
    for name in ["untouched", "identity", "list", "fixed"] {
        assert_eq!(f.source(name), None, "{name}");
        assert_eq!(
            f.unproven(name),
            Some(Unproven::Store(Unwritten::Path)),
            "{name}"
        );
    }
    for name in ["written", "inner", "length", "n"] {
        assert_eq!(f.source(name), Some(Source::Store), "{name}");
    }
    // A derived store and a projection write their own draft.
    assert_eq!(f.source("derived"), None);
    assert_eq!(
        f.unproven("derived"),
        Some(Unproven::Store(Unwritten::Computed))
    );
    assert_eq!(f.source("projection"), None);
    // A memo that re-runs and returns the same value; one whose result is computed from the
    // read; one that reads after an `await` (it subscribes nothing).
    for name in ["same", "comma", "nothing", "awaited"] {
        assert_eq!(f.source(name), None, "{name}");
    }
    assert_eq!(f.source("fresh"), Some(Source::Memo));
}

/// Store writes the fact does not read may write every path.
#[test]
fn store_writes_the_fact_does_not_read() {
    for write in [
        "setState((d) => ({ ...d, n: 2 }));",
        "setState((d) => { return next; });",
        "setState((d) => { mutate(d); });",
        "setState((d) => { const all = d; all.fixed = 2; });",
        "setState(reconcile(next));",
        "setState(async (d) => { d.n = 2; });",
        "run(setState);",
        "setState((d) => { d[key] = 2; });",
        "setState((d) => { Object.assign(d, next); });",
    ] {
        let f = facts(&format!(
            "import {{ createStore }} from 'solid-js';\nexport function A(props) {{\n  const [state, setState] = createStore({{ n: 1, fixed: 1 }});\n  {write}\n  const fixed = state.fixed;\n  return <i />;\n}}"
        ));
        assert_eq!(f.source("fixed"), Some(Source::Store), "{write}");
    }
    // Under a path: the object there keeps its identity, what is under it may change.
    for (write, whole, member) in [
        ("d.user.name = 'b';", false, true),
        ("d.user = next;", true, true),
        ("delete d.user;", true, true),
        ("d.user.tags.push(1);", false, false),
        ("mutate(d.user);", false, true),
        ("d.user[key] = 1;", false, true),
        ("d.other.name = 'b';", false, false),
    ] {
        let f = facts(&format!(
            "import {{ createStore }} from 'solid-js';\nexport function A(props) {{\n  const [state, setState] = createStore({{ user: {{ name: '', tags: [] }}, other: {{}} }});\n  setState((d) => {{ {write} }});\n  const whole = state.user;\n  const member = state.user.name;\n  return <i />;\n}}"
        ));
        assert_eq!(f.source("whole").is_some(), whole, "{write}");
        assert_eq!(f.source("member").is_some(), member, "{write}");
    }
}

/// Where a use is read: tracked JSX, marked static at any depth, read through, a tag.
#[test]
fn placements() {
    use solid_semantic::snapshots::Read;
    let f = facts(
        "export function A(props) {\n  const v = props.v;\n  const C = props.c;\n  return <p title={v} onClick={() => v} ref={v} {...v}>{v}{() => v}{/*@static*/ v}{() => <i>{/*@static*/ v}</i>}{v.a}{v()}{new v()}{v`x`}{{ v }}<C /><v.Item /></p>;\n}",
    );
    let scoping = &f.eager.scoping;
    let of = |name: &str| -> Vec<(Read, bool, bool)> {
        let mut uses: Vec<_> = scoping
            .get_resolved_reference_ids(f.symbol(name))
            .iter()
            .filter_map(|&reference| f.placements.of(reference))
            .collect();
        uses.sort_by_key(|placement| placement.span.start);
        uses.into_iter()
            .map(|placement| (placement.read, placement.tracked, placement.marked))
            .collect()
    };
    assert_eq!(
        of("v"),
        [
            (Read::Whole, true, false),     // title={v}
            (Read::Whole, false, false),    // onClick={() => v}
            (Read::Whole, false, false),    // ref={v}
            (Read::Whole, false, false),    // {...v}
            (Read::Whole, true, false),     // {v}
            (Read::Whole, false, false),    // {() => v}
            (Read::Whole, true, true),      // {/*@static*/ v}
            (Read::Whole, true, true),      // {() => <i>{/*@static*/ v}</i>}
            (Read::Through, true, false),   // {v.a}
            (Read::Through, true, false),   // {v()}
            (Read::Through, true, false),   // {new v()}
            (Read::Through, true, false),   // {v`x`}
            (Read::Shorthand, true, false), // {{ v }}
            (Read::Through, false, false),  // <v.Item />
        ]
    );
    assert_eq!(
        of("C"),
        [(Read::Tag, false, false)],
        "a self-closing tag is one reference"
    );
    // The module's components, with their props objects.
    let components = f.placements.components();
    assert_eq!(components.len(), 1);
    assert_eq!(components[0].props.len(), 1);
    assert_eq!(components[0].props[0].symbol, f.symbol("props"));
}

/// Owners the module does not show to outlive their code, and phases where a read is not a
/// plain read (review of PR #4, blockers 1 and 6).
#[test]
fn detached_and_strict() {
    let f = facts(
        "import { createEffect, createMemo, createRoot, runWithOwner, onCleanup, onSettled, untrack } from 'solid-js';\nexport function A(props) {\n  'body';\n  function register() { 'register'; onCleanup(() => { 'indirect'; }); }\n  function shared() { 'shared'; }\n  function fromEffect() { 'fromEffect'; }\n  function fromHandler() { 'fromHandler'; }\n  createRoot((dispose) => { 'root'; register(); createMemo(() => { 'rootedMemo'; return props.a; }); createEffect(() => props.a, () => { 'rootedEffect'; }); dispose(); });\n  runWithOwner(owner, () => { onCleanup(() => { 'owned'; }); });\n  onCleanup(() => { 'direct'; });\n  (() => { onCleanup(() => { 'iife'; }); })();\n  createMemo(() => { 'memo'; onCleanup(() => { 'inMemo'; }); return props.a; });\n  createEffect(() => props.a, () => { 'apply'; shared(); fromEffect(); untrack(() => { 'applyUntrack'; }); });\n  createMemo(() => props.a && untrack(() => { 'memoUntrack'; }));\n  setTimeout(() => { 'timer'; onCleanup(() => { 'inTimer'; }); });\n  shared();\n  return <button onClick={() => { 'handler'; shared(); fromHandler(); }}>{() => { 'child'; return props.a; }}</button>;\n}",
    );
    let timing = f.timing();
    let detached = |marker: &str| timing.detached(f.at(marker));
    let strict = |marker: &str| timing.strict(f.at(marker));
    // A cleanup registered through a helper a root's callback calls, a computation and an
    // effect created there: owned by the root, which the callback disposes.
    for marker in [
        "'root'",
        "'register'",
        "'rootedMemo'",
        "'timer'",
        "'handler'",
    ] {
        assert!(detached(marker), "{marker}");
    }
    for marker in ["'indirect'", "'owned'", "'rootedEffect'"] {
        assert_eq!(f.after_any(marker), None, "{marker}");
    }
    assert_eq!(
        f.reruns("'rootedMemo'").map(|rerun| rerun.premise),
        Some(true)
    );
    for marker in ["'body'", "'memo'", "'child'"] {
        assert!(!detached(marker), "{marker}");
    }
    for marker in ["'direct'", "'iife'", "'inMemo'"] {
        assert_eq!(f.later(marker), Some(Scheduled::Cleanup), "{marker}");
    }
    // Strict: the component's setup, an effect's callback, what they call or run at once.
    for marker in [
        "'body'",
        "'apply'",
        "'applyUntrack'",
        "'shared'",
        "'fromEffect'",
        "'register'",
        "'root'",
    ] {
        assert!(strict(marker), "{marker}");
    }
    for marker in [
        "'handler'",
        "'fromHandler'",
        "'timer'",
        "'direct'",
        "'memo'",
        "'memoUntrack'",
        "'child'",
    ] {
        assert!(!strict(marker), "{marker}");
    }
    // A helper a handler and the setup both call runs later, and is strict.
    assert_eq!(f.later("'shared'"), Some(Scheduled::Effect));
}

#[test]
fn not_snapshots() {
    let f = facts(
        "import { createSignal } from 'solid-js';\nexport function A(props) {\n  const [u, setU] = createSignal({ a: 1 });\n  setU({ a: 2 });\n  const call = compute(props.a);\n  const method = u().get();\n  const arg = u(1);\n  const optional = u?.();\n  const object = { a: props.a };\n  const whole = props;\n  const { a } = props;\n  const { b } = props.v;\n  const computed = props[key];\n  const written = props.a + step;\n  let step = 1; step = 2;\n  return <i />;\n}\nfunction lower(props) { const x = props.x; return <i />; }",
    );
    for name in [
        "call", "method", "arg", "optional", "object", "whole", "a", "b", "computed", "written",
        "x",
    ] {
        assert_eq!(f.source(name), None, "{name}");
    }
}

#[test]
fn intended_snapshots() {
    let f = facts(
        "export function A(props) {\n  const initialA = props.a;\n  const start = props.defaultValue;\n  const c = props.children;\n  const staticB = props.b;\n  const plain = props.b;\n  return <i />;\n}",
    );
    for name in ["initialA", "start", "c", "staticB"] {
        let snapshot = f.snapshot(name).unwrap();
        assert!(snapshot.intended, "{name}");
    }
    assert!(!f.snapshot("plain").unwrap().intended);
}

#[test]
fn candidates_for_the_type_layer() {
    let f = facts(
        "import * as lib from './lib';\nimport { make } from './make';\nexport function A(props) {\n  const value = make();\n  const member = lib.read();\n  const prop = props.count();\n  const unstable = get();\n  let f = make; const g = f();\n  return <i />;\n}",
    );
    for name in ["value", "member", "prop"] {
        let snapshot = f.snapshot(name).unwrap();
        assert_eq!(snapshot.source, Source::Accessor, "{name}");
        assert_eq!(snapshot.candidates.len(), 1, "{name}");
    }
    let member = f.snapshot("member").unwrap();
    assert_eq!(member.candidates[0].property.as_deref(), Some("read"));
    // A global, a binding written: not stable.
    assert_eq!(f.source("unstable"), None);
    assert_eq!(f.source("g"), None);
}

#[test]
fn reruns() {
    let f = facts(
        "import { createSignal, createMemo, createEffect, createStore, untrack } from 'solid-js';\nexport function A(props) {\n  const [n, setN] = createSignal(0);\n  const [still] = createSignal(0);\n  const [state, setState] = createStore({ a: 1 });\n  setN(1); setState('a', 2);\n  createMemo(() => { 'signal'; return n(); });\n  createMemo(() => { 'prop'; return props.a; });\n  createMemo(() => { 'store'; return state.a; });\n  createMemo(() => { 'still'; return still(); });\n  createMemo(() => { 'branch'; return x && n(); });\n  createMemo(() => { 'untracked'; return untrack(() => n()); });\n  const m = createMemo(() => props.b);\n  createMemo(() => { 'chain'; return m(); });\n  createEffect(() => { 'compute'; return props.c; }, () => {});\n  return <p>{() => { 'inserted'; return n(); }}</p>;\n}",
    );
    let reruns = |marker: &str| f.reruns(marker);
    assert!(!reruns("'signal'").unwrap().premise);
    assert!(reruns("'prop'").unwrap().premise);
    assert!(reruns("'store'").is_some());
    assert!(reruns("'chain'").is_some());
    assert!(reruns("'compute'").is_some());
    assert!(reruns("'inserted'").is_some());
    assert_eq!(reruns("'still'"), None);
    assert_eq!(reruns("'branch'"), None);
    assert_eq!(reruns("'untracked'"), None);
    assert_eq!(
        f.settled.tracking(f.at("'inserted'")),
        Some(Scheduled::Inserted)
    );
}

#[test]
fn after() {
    let f = facts(
        "import { createEffect, createMemo, createRoot, onCleanup, onSettled, untrack } from 'solid-js';\nexport function A(props) {\n  'body';\n  const send = () => { 'helper'; };\n  setTimeout(() => { 'timer'; });\n  queueMicrotask(() => { 'micro'; });\n  new ResizeObserver(() => { 'observer'; });\n  onCleanup(() => { 'cleanup'; });\n  createRoot((dispose) => { onCleanup(() => { 'rooted'; }); dispose(); });\n  createEffect(() => props.page, () => { 'effect'; });\n  createEffect(() => 0, () => { 'once'; });\n  createMemo(() => props.on && untrack(() => { 'untracked'; }));\n  createMemo(() => untrack(() => { 'never'; }));\n  onSettled(() => { setTimeout(() => { 'settled'; }); });\n  (() => { 'iife'; })();\n  return <button onClick={() => { 'handler'; send(); (() => { 'nested'; })(); helper(() => { 'passed'; }); }} />;\n}",
    );
    assert_eq!(f.after("'handler'", "'body'"), Some(Scheduled::Handler));
    assert_eq!(f.after("'helper'", "'body'"), Some(Scheduled::Handler));
    assert_eq!(f.after("'nested'", "'body'"), Some(Scheduled::Handler));
    assert_eq!(f.after("'timer'", "'body'"), Some(Scheduled::Timer));
    assert_eq!(f.after("'observer'", "'body'"), Some(Scheduled::Observer));
    assert_eq!(f.after("'cleanup'", "'body'"), Some(Scheduled::Cleanup));
    assert_eq!(f.after("'effect'", "'body'"), Some(Scheduled::Effect));
    assert_eq!(
        f.after("'untracked'", "'body'"),
        Some(Scheduled::Computation)
    );
    // Anchored at the function that registers it.
    assert!(f.after_any("'settled'").is_some());
    for marker in [
        "'micro'", "'rooted'", "'once'", "'never'", "'iife'", "'passed'", "'body'",
    ] {
        assert_eq!(f.after_any(marker), None, "{marker}");
    }
    // A universal renderer binds event props its own way.
    let f = facts_with(
        "export function A() { return <box onClick={() => { 'handler'; }} />; }",
        Premises { universal: true },
    );
    assert_eq!(f.after_any("'handler'"), None);
}

#[test]
fn opaque_modules_decide_nothing() {
    let f = facts("export function A(props) { const id = props.id; eval('x'); return <i />; }");
    assert_eq!(f.source("id"), None);
}

/// Many captures, many closures, deep nesting of closures, long derived chains: each answer is
/// linear in the module.
#[test]
fn linear() {
    fn measure(source: &str) {
        let facts = facts(source);
        std::hint::black_box(facts.components.len());
    }
    // Many captures, each used in a handler.
    scaling::assert_linear(
        "snapshots many-captures",
        200,
        |n| {
            let mut source = String::from("export function A(props) {\n");
            for index in 0..n {
                writeln!(source, "  const c{index} = props.p{index};").unwrap();
            }
            source.push_str("  return <button onClick={() => log(");
            for index in 0..n {
                write!(source, "c{index}, ").unwrap();
            }
            source.push_str(")} />;\n}");
            source
        },
        |source| measure(source),
    );
    // Many closures reading one capture.
    scaling::assert_linear(
        "snapshots many-closures",
        200,
        |n| {
            let mut source = String::from(
                "import { createMemo, onCleanup } from 'solid-js';\nexport function A(props) {\n  const id = props.id;\n",
            );
            for index in 0..n {
                writeln!(
                    source,
                    "  setTimeout(() => log(id, {index})); onCleanup(() => log(id)); createMemo(() => props.x{index} && untrack(() => id));"
                )
                .unwrap();
            }
            source.push_str("  return <i />;\n}");
            source
        },
        |source| measure(source),
    );
    // Closures nested deep, each in a handler's helper.
    scaling::assert_linear(
        "snapshots deep-closures",
        100,
        |n| {
            let mut source = String::from(
                "export function A(props) {\n  const id = props.id;\n  const f0 = () => log(id);\n",
            );
            for index in 1..n {
                writeln!(source, "  const f{index} = () => f{}();", index - 1).unwrap();
            }
            writeln!(
                source,
                "  return <button onClick={{() => f{}()}} />;\n}}",
                n - 1
            )
            .unwrap();
            source
        },
        |source| measure(source),
    );
    scaling::assert_linear(
        "snapshots nested-arrows",
        24,
        |n| {
            let mut source = String::from(
                "export function A(props) {\n  const id = props.id;\n  return <button onClick={() => ",
            );
            for _ in 0..n {
                source.push_str("(() => ");
            }
            source.push_str("log(id)");
            for _ in 0..n {
                source.push_str(")()");
            }
            source.push_str("} />;\n}");
            source
        },
        |source| measure(source),
    );
    // A long derived chain: one initializer of n reads.
    scaling::assert_linear(
        "snapshots derived-chain",
        200,
        |n| {
            let mut source = String::from("export function A(props) {\n  const sum = props.a0");
            for index in 1..n {
                write!(source, " + props.a{index}").unwrap();
            }
            source.push_str(";\n  return <i>{sum}</i>;\n}");
            source
        },
        |source| measure(source),
    );
    // Many components, each with its captures and closures: one timing per component.
    scaling::assert_linear(
        "snapshots many-components",
        100,
        |n| {
            let mut source = String::from("import { createMemo, onCleanup } from 'solid-js';\n");
            for index in 0..n {
                writeln!(
                    source,
                    "export function C{index}(props) {{ const id = props.id; createMemo(() => props.x && untrack(() => id)); onCleanup(() => log(id)); return <button onClick={{() => log(id)}} />; }}"
                )
                .unwrap();
            }
            source
        },
        |source| measure(source),
    );
    // Many captures reading one shared binding: whether it is written is asked once.
    scaling::assert_linear(
        "snapshots shared-references",
        200,
        |n| {
            let mut source =
                String::from("const table = { offset: 0 };\nexport function A(props) {\n");
            for index in 0..n {
                writeln!(source, "  const v{index} = props.n + table.offset;").unwrap();
            }
            source.push_str("  return <button onClick={() => log([");
            for index in 0..n {
                write!(source, "v{index}, ").unwrap();
            }
            source.push_str("])} />;\n}");
            source
        },
        |source| measure(source),
    );
    // Components nested in components: one use index and one timing for the module.
    scaling::assert_linear(
        "snapshots nested-components",
        24,
        |n| {
            let mut source = String::new();
            for index in 0..n {
                writeln!(
                    source,
                    "function C{index}(p) {{ const v = p.n; createMemo(() => p.x && untrack(() => v));"
                )
                .unwrap();
            }
            for _ in 0..n {
                source.push_str("return <button onClick={() => log(v)} />; }\n");
            }
            source
        },
        |source| measure(source),
    );
    // Many stores' paths written and read.
    scaling::assert_linear(
        "snapshots store-paths",
        100,
        |n| {
            let mut source = String::from(
                "import { createStore } from 'solid-js';\nexport function A(props) {\n  const [state, setState] = createStore({});\n",
            );
            for index in 0..n {
                writeln!(
                    source,
                    "  setState((d) => {{ d.k{index}.a.b = 1; }}); const v{index} = state.k{index}.a.b;"
                )
                .unwrap();
            }
            source.push_str("  return <i />;\n}");
            source
        },
        |source| measure(source),
    );
    // Memos computed from memos: the re-run fixed point.
    scaling::assert_linear(
        "snapshots memo-chain",
        200,
        |n| {
            let mut source = String::from(
                "import { createMemo } from 'solid-js';\nexport function A(props) {\n  const m0 = createMemo(() => props.a);\n",
            );
            for index in 1..n {
                writeln!(
                    source,
                    "  const m{index} = createMemo(() => m{}());",
                    index - 1
                )
                .unwrap();
            }
            writeln!(
                source,
                "  const v = m{}();\n  return <i>{{v}}</i>;\n}}",
                n - 1
            )
            .unwrap();
            source
        },
        |source| measure(source),
    );
}

#[test]
fn derived_functions() {
    let f = facts(
        "import { createSignal, createMemo } from 'solid-js';\nexport function A(props) {\n  const [count, setCount] = createSignal(0);\n  const still = createMemo(() => { count(); return 1; });\n  setCount(1);\n  const full = () => props.a;\n  const twice = () => count() * 2;\n  const deep = () => props.user.name;\n  const flat = () => still();\n  const chained = () => full();\n  const later = () => props.b;\n  const x = full();\n  const y = full();\n  const z = twice();\n  const w = deep();\n  const v = flat();\n  const u = chained();\n  const argued = full(1);\n  const summed = full() + 1;\n  return <i />;\n}",
    );
    for name in ["x", "y"] {
        let snapshot = f.snapshot(name).expect(name);
        assert_eq!(snapshot.source, Source::Props);
        assert_eq!(snapshot.inline, Inline::Exact);
        assert_eq!(snapshot.through, Some(f.symbol("full")));
        assert_eq!(
            snapshot.roots,
            [(snapshot.roots[0].0, Some(f.symbol("full")))]
        );
    }
    let z = f.snapshot("z").expect("z");
    assert_eq!((z.source, z.derived), (Source::Signal, true));
    assert_eq!(z.inline, Inline::Unproven(Unsafe::Computed));
    // A member of a prop's value: declined with the body's reason.
    assert_eq!(f.unproven("w"), Some(Unproven::Field));
    // A memo whose value never changes: not a source.
    assert_eq!(f.source("v"), None);
    // Not followed: another derived function's call, an argument, a larger initializer.
    for name in ["u", "argued", "summed", "later"] {
        assert!(f.snapshot(name).is_none(), "{name}");
    }
}

#[test]
fn called_in_place() {
    let f = facts(
        "export function A(props) {\n  const t = (() => {\n    const a = props.a;\n    const inner = (function () { const b = props.b; return b; })();\n    return a;\n  })();\n  (() => { const c = props.c; })();\n  const v = (() => props.v)();\n  const w = (() => props.w * 2)();\n  const later = cond ? (() => { const d = props.d; return d; })() : 0;\n  const lazy = async () => { const e = props.e; };\n  const g = (function* () { const h = props.h; })();\n  const argued = ((k) => props.k)(1);\n  return <i />;\n}",
    );
    for name in ["a", "b", "c", "v"] {
        let snapshot = f.snapshot(name).expect(name);
        assert_eq!(snapshot.source, Source::Props, "{name}");
        assert_eq!(snapshot.inline, Inline::Exact, "{name}");
    }
    let w = f.snapshot("w").expect("w");
    assert_eq!(w.inline, Inline::Unproven(Unsafe::Computed));
    // Not run with the body (a branch, a function not called, a generator), or not the value
    // form (an argument).
    for name in ["d", "e", "h", "argued", "t", "inner"] {
        assert!(f.snapshot(name).is_none(), "{name}");
    }
}

/// A named `function` expression that refers to its name can call itself again later (a polling
/// loop): its block is not run once, with the body (opus-pr7 B1). One that never refers to its
/// name is.
#[test]
fn called_in_place_named_function() {
    let f = facts(
        "export function A(props) {\n  (function tick(n) {\n    const id = props.id;\n    setTimeout(() => { log(id); if (n < 3) tick(n + 1); }, 20);\n  })(0);\n  (function once() { const label = props.label; })();\n  return <i />;\n}",
    );
    assert!(f.snapshot("id").is_none());
    let label = f.snapshot("label").expect("label");
    assert_eq!(label.source, Source::Props);
}

/// An alias of a props object is a props object: the same getters, the same hidden keys
/// (shared, not copied); a `let` never written holds its initializer's read as a `const` does.
#[test]
fn props_aliases_and_unwritten_lets() {
    let f = facts(
        "import { merge } from 'solid-js';\nexport function A(props) {\n  const p = props;\n  let q = p;\n  const m = merge(q, { k: 1 });\n  const n = m;\n  let w = props; w = other;\n  const c = cond ? props : other;\n  const viaAlias = q.a;\n  const hidden = n.k;\n  let unwritten = p.b;\n  let later = p.b; later = 1;\n  return <i />;\n}",
    );
    let components = f.placements.components();
    let props = &components[0].props;
    let symbols: Vec<_> = props.iter().map(|object| object.symbol).collect();
    for name in ["props", "p", "q", "m", "n"] {
        assert!(symbols.contains(&f.symbol(name)), "{name}");
    }
    assert_eq!(props.len(), 5, "not `w` (written) nor `c` (a conditional)");
    let hidden = |name: &str| {
        props
            .iter()
            .find(|object| object.symbol == f.symbol(name))
            .unwrap()
            .hidden
            .clone()
    };
    assert_eq!(&*hidden("n"), ["k".to_owned()]);
    assert!(std::sync::Arc::ptr_eq(&hidden("m"), &hidden("n")));
    assert_eq!(f.source("viaAlias"), Some(Source::Props));
    assert_eq!(f.source("unwritten"), Some(Source::Props));
    for name in ["hidden", "later"] {
        assert_eq!(f.source(name), None, "{name}");
    }
}

/// Research C6 (#189): a choice whose branch is JSX is a snapshot of its test (the branch it
/// chose, read once), marked `rendered`; JSX elsewhere, or a test that reads nothing that
/// changes, is none. A read on a branch stays no evidence, JSX or not.
#[test]
fn rendered_choices() {
    let f = facts(
        "import { createSignal } from 'solid-js';\nexport function A(props) {\n  const [b, setB] = createSignal(false);\n  const [still] = createSignal(false);\n  setB(true);\n  const both = b() ? <i>x</i> : <b>y</b>;\n  const fragment = b() ? <>x</> : null;\n  const and = b() && <i />;\n  const or = props.label || (<Default />);\n  const nested = props.on ? (b() ? <i /> : <b />) : <u />;\n  const wrapped = b() ? (<i /> as any) : <b />;\n  const literal = b() ? 'x' : 'y';\n  const onBranch = cond ? <i>{b()}</i> : b();\n  const dead = false ? b() : <i />;\n  const unchanging = still() ? <i /> : <b />;\n  const left = <i /> || b();\n  const alone = <i />;\n  const pick = () => b() ? <i /> : <b />;\n  const picked = pick();\n  const plain = () => props.a;\n  const unread = () => cond ? <i /> : <b />;\n  return <i />;\n}",
    );
    for (name, source) in [
        ("both", Source::Signal),
        ("fragment", Source::Signal),
        ("and", Source::Signal),
        ("or", Source::Props),
        ("nested", Source::Props),
        ("wrapped", Source::Signal),
        ("picked", Source::Signal),
    ] {
        let snapshot = f.snapshot(name).expect(name);
        assert_eq!(snapshot.source, source, "{name}");
        assert!(snapshot.rendered, "{name}");
        assert!(snapshot.derived, "{name}");
        assert_eq!(
            snapshot.inline,
            Inline::Unproven(Unsafe::Computed),
            "{name}"
        );
    }
    // `main`'s snapshot, not rendered.
    assert!(!f.snapshot("literal").unwrap().rendered);
    // No evidence in a test (a branch's read, a dead branch, a signal nothing writes), JSX not
    // as a branch.
    for name in ["onBranch", "dead", "unchanging", "left", "alone"] {
        assert_eq!(f.source(name), None, "{name}");
    }
    // A derived function whose body is a choice: what a call of it holds, called or not.
    let captures = &f.components[0].1;
    let pick = captures.derived(f.symbol("pick")).expect("pick");
    assert_eq!((pick.source, pick.rendered), (Source::Signal, true));
    assert!(
        captures.derived(f.symbol("plain")).is_none(),
        "not a choice"
    );
    assert!(captures.derived(f.symbol("unread")).is_none(), "no source");
}
