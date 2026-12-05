//! `solid/prefer-structured-class` against Solid 2.0.4: every reported shape, and the
//! not-reported shapes the reviews of PR #33 found (gate-pr33, opus-pr33, rev-facts-pr33
//! through rev6, sol-facts-pr33 through sol3, sol-pr33), each beside the structured form its
//! report claims leaves the same class tokens in the same order (the same parts as a class
//! array; a join's receiver, its `.filter(Boolean)` kept).
//!
//! Each probe writes `class={EXPR}` on an element under a `<section>` whose `ref` keeps the
//! element (so the probe's own element has no `ref`: the rule reads that source as it is). The
//! signals `read`, `active` and `n` start from one of the states `true, false, 0, 1, "", "x",
//! null, undefined`, the server from one and the client from another ([`INITIAL`]: `isServer`
//! picks, so a hydrating client meets markup of a state it does not compute). A timer chain
//! then writes them through [`STEPS`] (each signal on its own schedule, so one changes while
//! another stays), the store's `on` with `read`, and logs the class after each write, with the
//! `<section>`'s `data-from` (`server` when the element is the server's, adopted).
//!
//! Both forms run in the fresh client (DOM), the server (SSR, read back through the HTML
//! parser) and the hydrating client (hydratable SSR, then `hydrate`, then the writes), and
//! their class tokens are compared at every state **as a sequence**: as HTML splits them, in
//! order, repeats kept (what `classList` and a selector on the attribute's tokens read; the
//! white space around them is not compared, and differs in most reports: `"btn "` and `"btn"`).
//!
//! - a **reported** probe must be reported under a DOM compile that may hydrate, and its two
//!   forms must hold the same sequence everywhere, the mismatched hydrations included;
//! - a **fresh** probe must be reported only where the host says nothing hydrates
//!   (`hydratable: false`); its two forms must agree in the fresh client and on the server,
//!   and differ in some hydration (the witness that the silence is needed there);
//! - a **silent** probe must not be reported, under either host; when it is marked `differs`,
//!   its two forms must differ somewhere; otherwise the silence is a missed report (an
//!   `untrack`, closed data, a correlated pair, a source nothing changes) and nothing is held.
//!
//! No run may throw, both forms must log every state, and a hydration must have adopted the
//! server's element. `effectWrapper: false` has its own test: the class is written once, and
//! the rule is silent.
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_diff::{Input, InputKind};
use solid_equiv::{Backend, CaseInput, Config, run};
use solid_kernel::{Document, Severity};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Host, Known, OutputMode, RenderConfig};

const RULE: &str = "solid/prefer-structured-class";

/// The states the signals take.
const STATES: &str = r#"[true, false, 0, 1, "", "x", null, undefined]"#;

/// The writes of the timer chain: the indexes into [`STATES`] of `read` (and the store's
/// `on`), `active` and `n`. Each of `read` and `active` turns truthy while the other stays
/// truthy, and falsy while the other stays falsy.
const STEPS: &str = "[[0,3,2],[1,4,3],[2,5,4],[3,5,5],[4,6,6],[5,7,7],[6,0,0],[7,0,1],[0,0,0],[1,1,1],[0,1,3],[0,3,3]]";

/// The writes of the timer chain (the logs after each, and the first before any).
const STEPS_LEN: usize = 12;

/// The initial states each probe starts from: the server's and the client's (indexes into
/// [`STATES`]). Two agree, three do not (the last: the server holds a third value, then the
/// client's first write is neither).
const INITIAL: [(usize, usize); 5] = [(0, 0), (1, 1), (0, 1), (1, 0), (5, 1)];

/// A probe: its id, its declarations, its tag and extra attributes, the original value, the
/// structured form, and what is expected.
struct Probe {
    id: &'static str,
    declarations: &'static str,
    tag: &'static str,
    extra: &'static str,
    original: &'static str,
    structured: &'static str,
    expect: Expect,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Expect {
    Reported,
    /// Reported only where nothing hydrates: the same in the fresh client and on the server,
    /// different in some hydration.
    Fresh,
    /// Silent, and the two forms differ somewhere.
    Differs,
    /// Silent (a missed report or a decline with no witness here).
    Silent,
}

const fn probe(
    id: &'static str,
    original: &'static str,
    structured: &'static str,
    expect: Expect,
) -> Probe {
    Probe {
        id,
        declarations: "",
        tag: "div",
        extra: "",
        original,
        structured,
        expect,
    }
}

const PROBES: &[Probe] = &[
    // ---- Reported: the plugin's shapes and the reviews' reported controls.
    probe(
        "plus",
        r#""btn " + (read() ? "active" : "")"#,
        r#"["btn ", read() ? "active" : ""]"#,
        Expect::Reported,
    ),
    probe(
        "template",
        r#"`btn ${read() ? "active" : ""}`"#,
        r#"["btn ", read() ? "active" : ""]"#,
        Expect::Reported,
    ),
    probe(
        "template-first",
        r#"`${read() ? "on" : "off"} btn`"#,
        r#"[read() ? "on" : "off", " btn"]"#,
        Expect::Differs,
    ),
    probe(
        "plus-both",
        r#""btn " + (read() ? "on" : "off")"#,
        r#"["btn ", read() ? "on" : "off"]"#,
        Expect::Reported,
    ),
    probe(
        "comparison",
        r#""btn " + (n() > 0 ? 'many' : '')"#,
        r#"["btn ", n() > 0 ? "many" : ""]"#,
        Expect::Reported,
    ),
    probe(
        "filtered-join",
        r#"["base", read() && "on"].filter(Boolean).join(" ")"#,
        r#"["base", read() && "on"].filter(Boolean)"#,
        Expect::Reported,
    ),
    probe(
        "filtered-number",
        r#"["base", n() && "on"].filter(Boolean).join(" ")"#,
        r#"["base", n() && "on"].filter(Boolean)"#,
        Expect::Reported,
    ),
    probe(
        "join",
        r#"["base", read() ? "on" : ""].join(" ")"#,
        r#"["base", read() ? "on" : ""]"#,
        Expect::Reported,
    ),
    probe(
        "branch-boundary",
        r#""comment" + (read() ? " collapsed" : "")"#,
        r#"["comment", read() ? " collapsed" : ""]"#,
        Expect::Reported,
    ),
    probe(
        "memo",
        r#""btn " + (memo() ? "on" : "")"#,
        r#"["btn ", memo() ? "on" : ""]"#,
        Expect::Reported,
    ),
    probe(
        "store",
        r#""btn " + (store.on ? "on" : "")"#,
        r#"["btn ", store.on ? "on" : ""]"#,
        Expect::Reported,
    ),
    Probe {
        declarations: r#"const BASE = "btn"; const SEP = " ";"#,
        ..probe(
            "const-join",
            r#"[BASE, read() ? "on" : ""].join(SEP)"#,
            r#"[BASE, read() ? "on" : ""]"#,
            Expect::Reported,
        )
    },
    probe(
        "tab",
        r#""a\t" + (read() ? "b" : "")"#,
        r#"["a\t", read() ? "b" : ""]"#,
        Expect::Reported,
    ),
    probe(
        "form-feed",
        r#""a\u000C" + (read() ? "b" : "")"#,
        r#"["a\u000C", read() ? "b" : ""]"#,
        Expect::Reported,
    ),
    probe(
        "newline-join",
        r#"["a", read() ? "b" : ""].join("\n")"#,
        r#"["a", read() ? "b" : ""]"#,
        Expect::Reported,
    ),
    probe(
        "number-prefix",
        r#"1 + (read() ? 2 : 3) + " btn""#,
        r#"[1 + (read() ? 2 : 3), " btn"]"#,
        Expect::Differs,
    ),
    probe(
        "two-parts",
        r#"`${read() ? "a" : "b"} ${active() ? "c" : "d"}`"#,
        r#"[read() ? "a" : "b", " ", active() ? "c" : "d"]"#,
        Expect::Differs,
    ),
    Probe {
        tag: "svg",
        ..probe(
            "svg",
            r#""btn " + (read() ? "on" : "")"#,
            r#"["btn ", read() ? "on" : ""]"#,
            Expect::Reported,
        )
    },
    probe(
        "hole",
        r#"["base", , read() ? "on" : ""].join(" ")"#,
        r#"["base", , read() ? "on" : ""]"#,
        Expect::Reported,
    ),
    probe(
        "null-item",
        r#"["base", null, read() ? "on" : ""].join(" ")"#,
        r#"["base", null, read() ? "on" : ""]"#,
        Expect::Reported,
    ),
    probe(
        "undefined-item",
        r#"["base", undefined, read() ? "on" : ""].join(" ")"#,
        r#"["base", undefined, read() ? "on" : ""]"#,
        Expect::Reported,
    ),
    probe(
        "undefined-branch",
        r#"["base", read() ? "on" : undefined].join(" ")"#,
        r#"["base", read() ? "on" : undefined]"#,
        Expect::Reported,
    ),
    probe(
        "null-filtered",
        r#"["base", read() ? "on" : null].filter(Boolean).join(" ")"#,
        r#"["base", read() ? "on" : null].filter(Boolean)"#,
        Expect::Reported,
    ),
    probe(
        "empty-glue",
        r#""btn" + "" + (read() ? " on" : "")"#,
        r#"["btn", "", read() ? " on" : ""]"#,
        Expect::Reported,
    ),
    probe(
        "neighbour-space",
        r#"`a${read() ? " b " : " c "}${active() ? "x" : "y"}`"#,
        r#"["a", read() ? " b " : " c ", active() ? "x" : "y"]"#,
        Expect::Differs,
    ),
    probe(
        "numbers",
        r#""btn " + (read() ? 10 : 2)"#,
        r#"["btn ", read() ? 10 : 2]"#,
        Expect::Differs,
    ),
    probe(
        "zero-item",
        r#"["btn", read() ? 0 : 1].join(" ")"#,
        r#"["btn", read() ? 0 : 1]"#,
        Expect::Differs,
    ),
    Probe {
        declarations: "const o = { on: true } as const;",
        ..probe(
            "closed-and-signal",
            r#""base " + (read() && o.on ? "on" : "")"#,
            r#"["base ", read() && o.on ? "on" : ""]"#,
            Expect::Reported,
        )
    },
    Probe {
        declarations: r#"const text = "ab";"#,
        ..probe(
            "string-call",
            r#""base " + (read() ? String(text) : "off")"#,
            r#"["base ", read() ? String(text) : "off"]"#,
            Expect::Reported,
        )
    },
    probe(
        "trim",
        r#"["base", read() ? " on ".trim() : "off"].join(" ")"#,
        r#"["base", read() ? " on ".trim() : "off"]"#,
        Expect::Reported,
    ),
    probe(
        "duplicate-token",
        r#""on " + (read() ? "on" : "")"#,
        r#"["on ", read() ? "on" : ""]"#,
        Expect::Differs,
    ),
    probe(
        "multi-token",
        r#""a  b " + (read() ? " c  d" : "")"#,
        r#"["a  b ", read() ? " c  d" : ""]"#,
        Expect::Reported,
    ),
    probe(
        "escaped",
        r#""a&b " + (read() ? "<x>" : "'q'")"#,
        r#"["a&b ", read() ? "<x>" : "'q'"]"#,
        Expect::Reported,
    ),
    probe(
        "numeric-keys",
        r#""10 2 " + (read() ? "1" : "")"#,
        r#"["10 2 ", read() ? "1" : ""]"#,
        Expect::Differs,
    ),
    // ---- Reported only where the host says nothing hydrates: the same on a fresh client and
    // on the server, and a class only the server's value held stays after hydration.
    probe(
        "three-way",
        r#""base " + (read() === true ? "t" : read() === false ? "f" : "o")"#,
        r#"["base ", read() === true ? "t" : read() === false ? "f" : "o"]"#,
        Expect::Fresh,
    ),
    // sol-pr33 #2: a class only the server renders, behind a read that proves the re-run.
    Probe {
        declarations: "const [server] = createSignal(isServer);",
        ..probe(
            "server-only-after",
            r#"`base ${read() ? "later" : server() ? "server" : "client"}`"#,
            r#"["base ", read() ? "later" : server() ? "server" : "client"]"#,
            Expect::Fresh,
        )
    },
    probe(
        "server-only-join-after",
        r#"["base", read() ? "later" : isServer ? "server" : "client"].join(" ")"#,
        r#"["base", read() ? "later" : isServer ? "server" : "client"]"#,
        Expect::Fresh,
    ),
    // ---- Silent, the two forms differ: the declines.
    // sol-pr33 #2 as reviewed: the server's class stays after hydration. Silent wherever it is
    // compiled: its first read is of a signal nothing writes, the next one is on a branch.
    Probe {
        declarations: "const [server] = createSignal(isServer);",
        ..probe(
            "server-only",
            r#"`base ${server() ? "server" : read() ? "later" : "client"}`"#,
            r#"["base ", server() ? "server" : read() ? "later" : "client"]"#,
            Expect::Differs,
        )
    },
    probe(
        "server-only-join",
        r#"["base", isServer ? "server" : read() ? "later" : "client"].join(" ")"#,
        r#"["base", isServer ? "server" : read() ? "later" : "client"]"#,
        Expect::Differs,
    ),
    // sol-pr33 #1: a name a plain object inherits is never removed by the array form.
    probe(
        "inherited-to-string",
        r#"`base ${read() ? "toString" : ""}`"#,
        r#"["base ", read() ? "toString" : ""]"#,
        Expect::Differs,
    ),
    probe(
        "inherited-value-of",
        r#""base " + (read() ? "valueOf" : "")"#,
        r#"["base ", read() ? "valueOf" : ""]"#,
        Expect::Differs,
    ),
    probe(
        "inherited-has-own-property",
        r#"["base", read() ? "hasOwnProperty" : ""].join(" ")"#,
        r#"["base", read() ? "hasOwnProperty" : ""]"#,
        Expect::Differs,
    ),
    probe(
        "inherited-is-prototype-of",
        r#"["base", read() && "isPrototypeOf"].filter(Boolean).join(" ")"#,
        r#"["base", read() && "isPrototypeOf"].filter(Boolean)"#,
        Expect::Differs,
    ),
    probe(
        "inherited-property-is-enumerable",
        r#"`base ${read() ? "propertyIsEnumerable" : ""}`"#,
        r#"["base ", read() ? "propertyIsEnumerable" : ""]"#,
        Expect::Differs,
    ),
    probe(
        "inherited-to-locale-string",
        r#"`base ${read() ? "toLocaleString" : ""}`"#,
        r#"["base ", read() ? "toLocaleString" : ""]"#,
        Expect::Differs,
    ),
    probe(
        "inherited-define-getter",
        r#"`base ${read() ? "__defineGetter__" : ""}`"#,
        r#"["base ", read() ? "__defineGetter__" : ""]"#,
        Expect::Differs,
    ),
    probe(
        "inherited-define-setter",
        r#"`base ${read() ? "__defineSetter__" : ""}`"#,
        r#"["base ", read() ? "__defineSetter__" : ""]"#,
        Expect::Differs,
    ),
    probe(
        "inherited-lookup-getter",
        r#"`base ${read() ? "__lookupGetter__" : ""}`"#,
        r#"["base ", read() ? "__lookupGetter__" : ""]"#,
        Expect::Differs,
    ),
    probe(
        "inherited-lookup-setter",
        r#"`base ${read() ? "__lookupSetter__" : ""}`"#,
        r#"["base ", read() ? "__lookupSetter__" : ""]"#,
        Expect::Differs,
    ),
    probe(
        "inherited-constructor",
        r#"`base ${read() ? "constructor" : ""}`"#,
        r#"["base ", read() ? "constructor" : ""]"#,
        Expect::Differs,
    ),
    probe(
        "inherited-among-others",
        r#"`base ${read() ? "on toString" : "off"}`"#,
        r#"["base ", read() ? "on toString" : "off"]"#,
        Expect::Differs,
    ),
    // sol-pr33 #3: a class that stays moves against the ones that change.
    probe(
        "shared-token",
        r#"`base ${read() ? "on shared" : "shared"}`"#,
        r#"["base ", read() ? "on shared" : "shared"]"#,
        Expect::Differs,
    ),
    probe(
        "shared-token-last",
        r#"`base ${read() ? "shared on" : "shared"}`"#,
        r#"["base ", read() ? "shared on" : "shared"]"#,
        Expect::Silent,
    ),
    probe(
        "changing-first",
        r#"`${read() ? "on" : ""} base`"#,
        r#"[read() ? "on" : "", " base"]"#,
        Expect::Differs,
    ),
    probe(
        "changing-middle",
        r#"`base ${read() ? "on" : ""} end`"#,
        r#"["base ", read() ? "on" : "", " end"]"#,
        Expect::Differs,
    ),
    probe(
        "two-toggles",
        r#"["base", read() && "a", active() && "b"].filter(Boolean).join(" ")"#,
        r#"["base", read() && "a", active() && "b"].filter(Boolean)"#,
        Expect::Differs,
    ),
    probe(
        "reordered-branches",
        r#"`base ${read() ? "x y" : "y x"}`"#,
        r#"["base ", read() ? "x y" : "y x"]"#,
        Expect::Differs,
    ),
    probe(
        "index-key",
        r#"`base ${read() ? "1" : "0"}`"#,
        r#"["base ", read() ? "1" : "0"]"#,
        Expect::Differs,
    ),
    probe(
        "index-key-fixed",
        r#"`base 7 ${read() ? "on" : ""}`"#,
        r#"["base 7 ", read() ? "on" : ""]"#,
        Expect::Differs,
    ),
    // sol-pr33 #6: a repeat of a class already there is no second class.
    probe(
        "anchor-repeated",
        r#"`base ${read() ? "base" : ""}`"#,
        r#"["base ", read() ? "base" : ""]"#,
        Expect::Differs,
    ),
    probe(
        "membership-constant",
        r#"`base on off ${read() ? "on" : "off"}`"#,
        r#"["base on off ", read() ? "on" : "off"]"#,
        Expect::Differs,
    ),
    probe(
        "repeat-in-branch",
        r#"`base ${read() ? "on on" : "off"}`"#,
        r#"["base ", read() ? "on on" : "off"]"#,
        Expect::Differs,
    ),
    probe(
        "nbsp",
        r#""a " + (read() ? "b" : "")"#,
        r#"["a ", read() ? "b" : ""]"#,
        Expect::Differs,
    ),
    probe(
        "nbsp-branch",
        r#""base " + (read() ? "a b" : "off")"#,
        r#"["base ", read() ? "a b" : "off"]"#,
        Expect::Differs,
    ),
    probe(
        "nbsp-nested-quasi",
        r#""base " + `a ${read() ? "b" : "c"}`"#,
        r#"["base ", `a ${read() ? "b" : "c"}`]"#,
        Expect::Differs,
    ),
    probe(
        "nbsp-string-call",
        r#""base " + (read() ? String("a b") : "off")"#,
        r#"["base ", read() ? String("a b") : "off"]"#,
        Expect::Differs,
    ),
    Probe {
        declarations: r#"const text = "a b";"#,
        ..probe(
            "nbsp-string-alias",
            r#""base " + (read() ? String(text) : "off")"#,
            r#"["base ", read() ? String(text) : "off"]"#,
            Expect::Differs,
        )
    },
    probe(
        "vertical-tab",
        r#""a\u000b" + (read() ? "b" : "")"#,
        r#"["a\u000b", read() ? "b" : ""]"#,
        Expect::Differs,
    ),
    probe(
        "undefined-token",
        r#""btn " + (read() ? "undefined" : "")"#,
        r#"["btn ", read() ? "undefined" : ""]"#,
        Expect::Differs,
    ),
    probe(
        "proto-token",
        r#""btn " + (read() ? "__proto__" : "")"#,
        r#"["btn ", read() ? "__proto__" : ""]"#,
        Expect::Differs,
    ),
    probe(
        "glued-undefined",
        r#"`un${read() ? "defined" : "known"} ${read() ? "on" : "off"}`"#,
        r#"["un" + (read() ? "defined" : "known"), read() ? "on" : "off"]"#,
        Expect::Differs,
    ),
    probe(
        "converted-logical",
        r#"`base ${read() && "on"}`"#,
        r#"["base ", read() && "on"]"#,
        Expect::Differs,
    ),
    probe(
        "false-item",
        r#"[false, "a", read() ? "b" : ""].join(" ")"#,
        r#"[false, "a", read() ? "b" : ""]"#,
        Expect::Differs,
    ),
    probe(
        "logical-item",
        r#"["a", read() && "b"].join(" ")"#,
        r#"["a", read() && "b"]"#,
        Expect::Differs,
    ),
    probe(
        "true-filtered",
        r#"["a", read() ? true : "b"].filter(Boolean).join(" ")"#,
        r#"["a", read() ? true : "b"].filter(Boolean)"#,
        Expect::Differs,
    ),
    probe(
        "null-converted",
        r#""btn " + (read() ? null : "x")"#,
        r#"["btn ", read() ? null : "x"]"#,
        Expect::Differs,
    ),
    probe(
        "nan",
        r#""btn " + (read() ? NaN : 1)"#,
        r#"["btn ", read() ? NaN : 1]"#,
        Expect::Differs,
    ),
    probe(
        "one-name",
        r#""btn-" + (read() ? "a" : "b")"#,
        r#"["btn-", read() ? "a" : "b"]"#,
        Expect::Differs,
    ),
    probe(
        "nested-array",
        r#"["base", [read() ? "x" : "y", "z"]].join(" ")"#,
        r#"["base", [read() ? "x" : "y", "z"]]"#,
        Expect::Differs,
    ),
    Probe {
        declarations: r#"function nested(): string[] { return ["a b", "also"]; }"#,
        ..probe(
            "array-call",
            r#"["base", read() ? nested() : "off"].join(" ")"#,
            r#"["base", read() ? nested() : "off"]"#,
            Expect::Differs,
        )
    },
    probe(
        "spread-undefined",
        r#"["base", ...["undefined"], read() ? "on" : ""].join(" ")"#,
        r#"["base", ...["undefined"], read() ? "on" : ""]"#,
        Expect::Differs,
    ),
    Probe {
        extra: r#"ref={(el: any) => { el.classList.add("external"); }}"#,
        ..probe(
            "ref",
            r#""base " + (read() ? "on" : "")"#,
            r#"["base ", read() ? "on" : ""]"#,
            Expect::Differs,
        )
    },
    Probe {
        declarations: r#"const setup = (el: any) => { el.classList.add("external"); };"#,
        extra: "ref={setup}",
        ..probe(
            "ref-named",
            r#""base " + (read() ? "on" : "")"#,
            r#"["base ", read() ? "on" : ""]"#,
            Expect::Differs,
        )
    },
    // ---- Silent, no witness: missed reports and declines whose forms agree here.
    probe(
        "untrack",
        r#"["base", untrack(read) ? "on" : ""].join(" ")"#,
        r#"["base", untrack(read) ? "on" : ""]"#,
        Expect::Silent,
    ),
    Probe {
        declarations: "const o = { on: true } as const;",
        ..probe(
            "closed-data",
            r#""base " + (o.on ? "on" : "")"#,
            r#"["base ", o.on ? "on" : ""]"#,
            Expect::Silent,
        )
    },
    probe(
        "correlated",
        r#"[read() ? "on" : "", read() ? "" : "off"].join(" ")"#,
        r#"[read() ? "on" : "", read() ? "" : "off"]"#,
        Expect::Silent,
    ),
    probe(
        "unreachable-leaf",
        r#"["base", (read() && "on") && ""].filter(Boolean).join(" ")"#,
        r#"["base", (read() && "on") && ""].filter(Boolean)"#,
        Expect::Silent,
    ),
    probe(
        "single-class",
        r#"[" ", read() ? "on" : "off"].join(" ")"#,
        r#"[" ", read() ? "on" : "off"]"#,
        Expect::Silent,
    ),
    Probe {
        extra: r#"{...{ class: "override" }}"#,
        ..probe(
            "spread-after",
            r#""base " + (read() ? "on" : "")"#,
            r#"["base ", read() ? "on" : ""]"#,
            Expect::Silent,
        )
    },
    // sol-pr33 #5: sources nothing changes prove no re-run (`evaluation.rs` holds the counts).
    Probe {
        declarations: "const fixed = createMemo(() => untrack(read));",
        ..probe(
            "memo-over-untrack",
            r#"`base ${fixed() ? "on" : ""}`"#,
            r#"["base ", fixed() ? "on" : ""]"#,
            Expect::Silent,
        )
    },
    Probe {
        declarations: "const always = createMemo(() => true);",
        ..probe(
            "memo-over-constant",
            r#"`base ${always() ? "on" : ""}`"#,
            r#"["base ", always() ? "on" : ""]"#,
            Expect::Silent,
        )
    },
    Probe {
        declarations: "const [idle] = createSignal(true);",
        ..probe(
            "signal-never-written",
            r#"`base ${idle() ? "on" : ""}`"#,
            r#"["base ", idle() ? "on" : ""]"#,
            Expect::Silent,
        )
    },
    probe(
        "carriage-return",
        r#""base " + (read() ? "a\rb" : "off")"#,
        r#"["base ", read() ? "a\rb" : "off"]"#,
        Expect::Silent,
    ), // ---- Fact C7 (#70 item 3): a derived accessor's call reads its body (`Slots::derived`).
    Probe {
        declarations: "const on = () => read();",
        ..probe(
            "derived-plus",
            r#""btn " + (on() ? "active" : "")"#,
            r#"["btn ", on() ? "active" : ""]"#,
            Expect::Reported,
        )
    },
    Probe {
        declarations: "const big = () => memo();",
        ..probe(
            "derived-memo-template",
            r#"`btn ${big() ? "on" : "off"}`"#,
            r#"["btn ", big() ? "on" : "off"]"#,
            Expect::Reported,
        )
    },
    Probe {
        declarations: "const st = () => store.on;",
        ..probe(
            "derived-store-join",
            r#"["base", st() ? "on" : ""].join(" ")"#,
            r#"["base", st() ? "on" : ""]"#,
            Expect::Reported,
        )
    },
    Probe {
        declarations: "const many = () => n() > 0;",
        ..probe(
            "derived-compare",
            r#""btn " + (many() ? "many" : "")"#,
            r#"["btn ", many() ? "many" : ""]"#,
            Expect::Reported,
        )
    },
    Probe {
        declarations: "const ut = () => read(); untrack(ut);",
        ..probe(
            "derived-passed-to-untrack",
            r#""btn " + (ut() ? "active" : "")"#,
            r#"["btn ", ut() ? "active" : ""]"#,
            Expect::Silent,
        )
    },
    Probe {
        declarations: "const inner = () => read(); const outer = () => inner();",
        ..probe(
            "derived-nested",
            r#""btn " + (outer() ? "active" : "")"#,
            r#"["btn ", outer() ? "active" : ""]"#,
            Expect::Silent,
        )
    },
    Probe {
        declarations: "const [idle2] = createSignal(true); const off = () => idle2();",
        ..probe(
            "derived-never-written",
            r#""btn " + (off() ? "active" : "")"#,
            r#"["btn ", off() ? "active" : ""]"#,
            Expect::Silent,
        )
    },
];

/// The probe's module: the signals from the server's and the client's initial states, the
/// timer chain, and the element writing `class={value}`.
fn source(probe: &Probe, value: &str, (server, client): (usize, usize)) -> String {
    let tag = probe.tag;
    format!(
        r#"import {{ createSignal, createMemo, createStore, untrack }} from "solid-js";
import {{ isServer }} from "@solidjs/web";
import {{ log }} from "solid-equiv";
const __states: any[] = {STATES};
const __steps: number[][] = {STEPS};
const __at = isServer ? {server} : {client};
const [read, setRead] = createSignal<any>(__states[__at]);
const [active, setActive] = createSignal<any>(__states[(__at + 3) % __states.length]);
const [n, setN] = createSignal<any>(__states[(__at + 2) % __states.length]);
const memo = createMemo(() => read());
const [store, setStore] = createStore<any>({{ on: __states[__at] }});
{declarations}
let __el: any;
let __i = 0;
const __step = () => {{
  if (__el) log("cls " + JSON.stringify([__el.getAttribute("class"), __el.parentNode.getAttribute("data-from")]));
  if (__i < __steps.length) {{
    const [r, a, m] = __steps[__i++];
    setRead(__states[r]);
    setActive(__states[a]);
    setN(__states[m]);
    setStore((s: any) => {{ s.on = __states[r]; }});
    setTimeout(__step);
  }}
}};
setTimeout(__step);
export const App = () => <section data-from={{isServer ? "server" : "client"}} ref={{(el: any) => (__el = el.firstChild)}}><{tag} class={{{value}}} {extra} /></section>;
"#,
        declarations = probe.declarations,
        extra = probe.extra,
    )
}

/// A DOM compile's host: the effect wrapper on, and whether it hydrates (`None`: not known).
fn host(hydratable: Option<bool>, effect_wrapper: bool) -> RenderConfig {
    RenderConfig {
        generate: Known::Known(OutputMode::Dom),
        hydratable: hydratable.into(),
        effect_wrapper: Known::Known(effect_wrapper),
        ..RenderConfig::UNKNOWN
    }
}

/// Whether the rule reports on `source` under the host configuration `render`.
fn reported(source: &str, render: &RenderConfig) -> bool {
    let allocator = Allocator::default();
    let document = Document::new(source, "probe.tsx");
    let module = solid_syntax::parse(&allocator, &document).expect("a probe parses");
    let options = AnalysisOptions {
        host: Host {
            render,
            ..Host::default()
        },
        ..AnalysisOptions::default()
    };
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let check = solid_check::rule(RULE).expect("the rule");
    let diagnostics = solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Warning)],
    );
    !diagnostics.is_empty()
}

/// The class tokens of `class` as HTML splits them, in order, repeats kept (`None`: no
/// attribute).
fn classes(class: Option<&str>) -> Vec<String> {
    class
        .unwrap_or("")
        .split(['\t', '\n', '\u{c}', '\r', ' '])
        .filter(|token| !token.is_empty())
        .map(str::to_owned)
        .collect()
}

/// The `class` attribute of the probe's element in a serialized tree (`<tag a="v" .p=v>`).
fn class_in(tree: &str, tag: &str) -> Option<Option<String>> {
    let start = tree.find(&format!("<{tag}"))? + tag.len() + 1;
    let bytes = tree.as_bytes();
    let mut at = start;
    while at < bytes.len() && bytes[at] == b' ' {
        at += 1;
        let eq = tree[at..].find('=')? + at;
        let name = tree[at..eq].to_owned();
        at = eq + 1;
        let value = if bytes[at] == b'"' {
            let begin = at;
            at += 1;
            while bytes[at] != b'"' {
                if bytes[at] == b'\\' {
                    at += 1;
                }
                at += 1;
            }
            at += 1;
            serde_json::from_str::<String>(&tree[begin..at]).ok()?
        } else {
            let begin = at;
            while at < bytes.len() && !matches!(bytes[at], b' ' | b'>') {
                at += 1;
            }
            tree[begin..at].to_owned()
        };
        if name.eq_ignore_ascii_case("class") {
            return Some(Some(value));
        }
    }
    Some(None)
}

/// What one mode of a run left: the class tokens at each observed state, and where the
/// element came from at each logged one (`server`: adopted; `client`: created).
#[derive(Debug, PartialEq, Eq)]
struct Observed {
    states: Vec<Vec<String>>,
    from: Vec<String>,
}

/// What a run left, per mode (DOM, hydration, SSR).
fn observed(logs: &serde_json::Value, tag: &str) -> [Option<Observed>; 3] {
    let lines = |run: &str| -> Option<Vec<String>> {
        let (_, lines) = logs
            .as_object()?
            .iter()
            .find(|(name, _)| name.starts_with(run))?;
        Some(
            lines
                .as_array()?
                .iter()
                .filter_map(|line| line.as_str().map(str::to_owned))
                .collect(),
        )
    };
    let client = |run: &str, settled: &str| -> Option<Observed> {
        let lines = lines(run)?;
        let mut states = Vec::new();
        let mut from = Vec::new();
        for state in lines
            .iter()
            .filter_map(|line| line.strip_prefix("order log cls "))
        {
            let (class, origin): (Option<String>, Option<String>) =
                serde_json::from_str(state).expect("a JSON state");
            states.push(classes(class.as_deref()));
            from.push(origin.unwrap_or_default());
        }
        let tree = lines.iter().find_map(|line| line.strip_prefix(settled))?;
        states.push(classes(class_in(tree, tag)?.as_deref()));
        Some(Observed { states, from })
    };
    let server = || -> Option<Observed> {
        let lines = lines("server a:ssr #")?;
        let tree = lines.iter().find_map(|line| line.strip_prefix("html "))?;
        Some(Observed {
            states: vec![classes(class_in(tree, tag)?.as_deref())],
            from: Vec::new(),
        })
    };
    [
        client("client a:dom", "dom settled: "),
        client("hydrate a:domH", "dom hydrated: "),
        server(),
    ]
}

fn cases(sources: &[String]) -> Vec<CaseInput> {
    sources
        .iter()
        .enumerate()
        .map(|(index, source)| {
            CaseInput::single(Input {
                path: format!("structured-class/{index}.tsx").into(),
                filename: format!("structured-class-{index}.tsx"),
                source: source.clone(),
                kind: InputKind::Jsx,
            })
        })
        .collect()
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn reported_shapes_render_the_same_as_their_structured_form() {
    let ours = Backend::parse("ours").unwrap();
    // One case per probe, form and pair of initial states.
    let mut sources = Vec::new();
    for probe in PROBES {
        for initial in INITIAL {
            sources.push(source(probe, probe.original, initial));
            sources.push(source(probe, probe.structured, initial));
        }
    }
    let cases = cases(&sources);
    let config = Config {
        a: &ours,
        b: &ours,
        threads: 8,
        save_a: None,
        normalize_keys: false,
        fix_check: None,
        dump: true,
        progress: false,
    };
    let results = run(&cases, &config);
    let mut failures = Vec::new();
    let (mut reported_probes, mut fresh_probes, mut witnesses, mut compared) =
        (0usize, 0usize, 0usize, 0usize);
    let (may_hydrate, never_hydrates) = (host(None, true), host(Some(false), true));
    let (hydrates, wrapper_unknown, wrapper_off) = (
        host(Some(true), true),
        RenderConfig {
            effect_wrapper: Known::Unknown,
            ..host(Some(false), true)
        },
        host(Some(false), false),
    );
    let server_compile = RenderConfig {
        generate: Known::Known(OutputMode::Ssr),
        ..host(Some(false), true)
    };
    for (index, probe) in PROBES.iter().enumerate() {
        let module = &sources[index * INITIAL.len() * 2];
        let lint = reported(module, &may_hydrate);
        let lint_fresh = reported(module, &never_hydrates);
        let (expected, expected_fresh) = match probe.expect {
            Expect::Reported => (true, true),
            Expect::Fresh => (false, true),
            Expect::Differs | Expect::Silent => (false, false),
        };
        if (lint, lint_fresh) != (expected, expected_fresh) {
            failures.push(format!(
                "{}: reported {lint} (may hydrate), {lint_fresh} (never hydrates), expected {:?}",
                probe.id, probe.expect
            ));
        }
        // A host that hydrates is one that may; no effect, or a compile for the server: silent.
        if reported(module, &hydrates) != lint
            || reported(module, &wrapper_unknown)
            || reported(module, &wrapper_off)
            || reported(module, &server_compile)
            || reported(module, &RenderConfig::UNKNOWN)
        {
            failures.push(format!("{}: the host premises are not held", probe.id));
        }
        let (mut differs, mut hydration_differs) = (false, false);
        for (step, initial) in INITIAL.iter().enumerate() {
            let at = (index * INITIAL.len() + step) * 2;
            let (original, structured) = (&results[at], &results[at + 1]);
            for (form, result) in [("original", original), ("structured", structured)] {
                if result.crashed() {
                    failures.push(format!(
                        "{} ({form}, from {initial:?}): {:?}",
                        probe.id, result.crash
                    ));
                }
            }
            let (Some(left), Some(right)) = (&original.logs, &structured.logs) else {
                failures.push(format!("{} (from {initial:?}): no logs", probe.id));
                continue;
            };
            let left = observed(left, probe.tag);
            let right = observed(right, probe.tag);
            for (mode, (left, right)) in ["dom", "hydration", "ssr"]
                .iter()
                .zip(left.iter().zip(right.iter()))
            {
                let (Some(left), Some(right)) = (left, right) else {
                    failures.push(format!(
                        "{} {mode} (from {initial:?}): no tree ({left:?} / {right:?})",
                        probe.id
                    ));
                    continue;
                };
                // Both forms logged every state, on an element of the expected origin.
                let origin = match *mode {
                    "dom" => "client",
                    _ => "server",
                };
                for (form, side) in [("original", left), ("structured", right)] {
                    if *mode == "ssr" {
                        continue;
                    }
                    if side.states.len() != STEPS_LEN + 2 {
                        failures.push(format!(
                            "{} {mode} {form} (from {initial:?}): {} states logged",
                            probe.id,
                            side.states.len()
                        ));
                    }
                    if side.from.iter().any(|from| from != origin) {
                        failures.push(format!(
                            "{} {mode} {form} (from {initial:?}): the element is not the {origin}'s: {:?}",
                            probe.id, side.from
                        ));
                    }
                }
                compared += left.states.len();
                if left.states != right.states {
                    differs = true;
                    hydration_differs |= *mode == "hydration";
                    let held = match probe.expect {
                        Expect::Reported => true,
                        Expect::Fresh => *mode != "hydration",
                        Expect::Differs | Expect::Silent => false,
                    };
                    if held {
                        failures.push(format!(
                            "{} {mode} (from {initial:?}): `{}` left {:?}, `{}` left {:?}",
                            probe.id, probe.original, left.states, probe.structured, right.states
                        ));
                    }
                }
            }
        }
        match probe.expect {
            Expect::Reported => reported_probes += 1,
            Expect::Fresh if !hydration_differs => failures.push(format!(
                "{}: silent where it may hydrate, but no hydration differed",
                probe.id
            )),
            Expect::Fresh => fresh_probes += 1,
            Expect::Differs if !differs => failures.push(format!(
                "{}: silent as a decline, but `{}` and `{}` rendered the same everywhere",
                probe.id, probe.original, probe.structured
            )),
            Expect::Differs => witnesses += 1,
            Expect::Silent => {}
        }
    }
    eprintln!(
        "structured class: {reported_probes} reported shapes and {fresh_probes} fresh-only ones held the same class sequences, {witnesses} declines witnessed, {compared} states compared"
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(reported_probes >= 25, "{reported_probes} reported probes");
    assert!(fresh_probes >= 3, "{fresh_probes} fresh-only probes");
    assert!(witnesses >= 50, "{witnesses} witnesses");
}

/// sol-pr33 #4: with `effectWrapper` off the compiler binds nothing in an effect, so the class
/// is written once and stays whatever the signals do; with it on, the same sources change.
#[test]
#[ignore = "needs Node and `pnpm install`"]
fn without_the_effect_wrapper_the_class_is_written_once() {
    let on = Backend::parse("ours").unwrap();
    let off = Backend::parse("ours+effectWrapper=").unwrap();
    let probes: Vec<&Probe> = PROBES
        .iter()
        .filter(|probe| probe.expect == Expect::Reported)
        .collect();
    let sources: Vec<String> = probes
        .iter()
        .map(|probe| source(probe, probe.original, (0, 0)))
        .collect();
    let cases = cases(&sources);
    let mut changed = [0usize; 2];
    for (side, backend) in [&on, &off].into_iter().enumerate() {
        let config = Config {
            a: backend,
            b: backend,
            threads: 8,
            save_a: None,
            normalize_keys: false,
            fix_check: None,
            dump: true,
            progress: false,
        };
        for (probe, result) in probes.iter().zip(run(&cases, &config)) {
            assert!(!result.crashed(), "{}: {:?}", probe.id, result.crash);
            let logs = result.logs.as_ref().expect("the logs");
            let [dom, hydration, _] = observed(logs, probe.tag);
            for (mode, observed) in [("dom", dom), ("hydration", hydration)] {
                let observed = observed.unwrap_or_else(|| panic!("{} {mode}: no tree", probe.id));
                assert_eq!(observed.states.len(), STEPS_LEN + 2, "{} {mode}", probe.id);
                let moved = observed
                    .states
                    .iter()
                    .any(|state| *state != observed.states[0]);
                changed[side] += usize::from(moved);
                assert_eq!(
                    moved,
                    side == 0,
                    "{} {mode}, effect wrapper {}: {:?}",
                    probe.id,
                    if side == 0 { "on" } else { "off" },
                    observed.states
                );
            }
        }
    }
    assert!(changed[0] >= 50 && changed[1] == 0, "{changed:?}");
}

/// A placement of the probe's element: its name, and the probe's module rewritten.
type Placement = (&'static str, fn(String) -> String);

/// Where else the reported shapes are written: JSX outside any component, an effect shared
/// with other attributes, under `Show`, in a `For` row.
const PLACEMENTS: &[Placement] = &[
    ("top-level", |module| {
        module
            .replace(
                "export const App = () => <section",
                "const __jsx = <section",
            )
            .replace(
                "</section>;",
                "</section>;\nexport const App = () => __jsx;",
            )
    }),
    ("merged-effect", |module| {
        module.replace(
            " class={",
            " title={String(read())} lang={active() ? \"a\" : \"b\"} class={",
        )
    }),
    ("in-show", |module| {
        module
            .replace(
                "import { isServer }",
                "import { Show } from \"solid-js\";\nimport { isServer }",
            )
            .replace("<section data-from", "<Show when={true}><section data-from")
            .replace("</section>;", "</section></Show>;")
    }),
    ("in-for", |module| {
        module
            .replace(
                "import { isServer }",
                "import { For } from \"solid-js\";\nimport { isServer }",
            )
            .replace(
                "<section data-from",
                "<For each={[1]}>{() => <section data-from",
            )
            .replace("</section>;", "</section>}</For>;")
    }),
];

/// The reported shapes hold in the other placements of the element and in dev output too: the
/// rule reports each, the string re-runs, and both forms leave the same sequences (agreeing
/// and mismatched hydrations included).
#[test]
#[ignore = "needs Node and `pnpm install`"]
fn reported_shapes_hold_in_other_placements_and_in_dev_output() {
    let probes: Vec<&Probe> = PROBES
        .iter()
        .filter(|probe| probe.expect == Expect::Reported)
        .collect();
    let initials = [(0, 0), (0, 1), (5, 1)];
    let mut failures = Vec::new();
    let mut moved = 0usize;
    for backend in ["ours", "ours+dev=true"] {
        let ours = Backend::parse(backend).unwrap();
        for (name, place) in PLACEMENTS {
            // The dev output of the plain placement is the first test's sources under `dev`.
            let mut sources = Vec::new();
            for probe in &probes {
                for initial in initials {
                    for value in [probe.original, probe.structured] {
                        let module = source(probe, value, initial);
                        let placed = place(module.clone());
                        assert_ne!(placed, module, "{name}: the placement applies");
                        sources.push(placed);
                    }
                }
            }
            let cases = cases(&sources);
            let config = Config {
                a: &ours,
                b: &ours,
                threads: 8,
                save_a: None,
                normalize_keys: false,
                fix_check: None,
                dump: true,
                progress: false,
            };
            let results = run(&cases, &config);
            for (index, probe) in probes.iter().enumerate() {
                let id = format!("{backend} {name} {}", probe.id);
                if !reported(&sources[index * initials.len() * 2], &host(None, true)) {
                    failures.push(format!("{id}: not reported"));
                }
                for (step, initial) in initials.iter().enumerate() {
                    let at = (index * initials.len() + step) * 2;
                    let (original, structured) = (&results[at], &results[at + 1]);
                    if original.crashed() || structured.crashed() {
                        failures.push(format!(
                            "{id} (from {initial:?}): {:?} / {:?}",
                            original.crash, structured.crash
                        ));
                        continue;
                    }
                    let left = observed(original.logs.as_ref().expect("logs"), probe.tag);
                    let right = observed(structured.logs.as_ref().expect("logs"), probe.tag);
                    for (mode, (left, right)) in ["dom", "hydration", "ssr"]
                        .iter()
                        .zip(left.iter().zip(right.iter()))
                    {
                        let (Some(left), Some(right)) = (left, right) else {
                            failures.push(format!("{id} {mode} (from {initial:?}): no tree"));
                            continue;
                        };
                        if left.states != right.states {
                            failures.push(format!(
                                "{id} {mode} (from {initial:?}): {:?} / {:?}",
                                left.states, right.states
                            ));
                        }
                        if *mode != "ssr" {
                            if left.states.len() != STEPS_LEN + 2
                                || right.states.len() != STEPS_LEN + 2
                            {
                                failures.push(format!("{id} {mode}: states missing"));
                            }
                            if left.states.iter().all(|state| *state == left.states[0]) {
                                failures.push(format!("{id} {mode}: the string never re-ran"));
                            }
                            moved += 1;
                        }
                    }
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(moved >= 1_000, "{moved} client runs");
}
