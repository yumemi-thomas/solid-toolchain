//! `solid/components-return-once`: an early return, or a conditional return, in a component
//! (eslint-plugin-solid's `components-return-once`).
//!
//! A component runs once: which branch it returned is never decided again. A condition inside
//! the JSX is (the compiler memoizes it: a `<Show>`, or a conditional in a fragment). So a
//! return is reported when a condition deciding it changes once the component ran
//! ([`Evidence`]): an early `return` under an `if` whose test is such a condition (or a
//! `switch` whose discriminant is one, against a `case`; a loop whose test or iterated value is
//! one, but a `do … while`'s first pass and a loop over an array literal run whatever they
//! hold); a final `return cond ? a : b`, `return cond && a` or `return a || b` whose first test
//! (the logical's left) is one. A condition changes when it reads, whenever it is evaluated, a
//! source that changes (the evaluation fact's certain slot, `Slots::certain`: an accessor's call, a store's
//! member, whose writer the module shows, a memo's whose value `Timing::changes` shows changes,
//! not one that re-runs to the same value, #149; through a proven `untrack(fn)` too, read once
//! there), or, under the props premise (Solid's contract: a parent may pass any prop as a
//! getter), a member of the component's props at a key not constant at every render site
//! (`CheckCx::props_member_constant`), a snapshot of such a read (a `const` holding it,
//! `Captures::snapshot`, or a `const` the component initializes from such a condition read
//! once, `const ok = u !== undefined` over `const u = props.user`: [`Evidence::aliases`],
//! #149), or a local an object pattern of a prop binds; through operators,
//! members, calls and literals evaluated whenever the condition is. Not reported (audit 3, item
//! 8, "Unknown stays silent"): a condition nothing shows can change (`matchMedia(…).matches`,
//! `localStorage`, a module `let`, an imported context or flag, a global: it may hold the same
//! value forever, and the branch taken is then the only one); a truthiness settled whatever
//! the unknown parts hold ([`settled_at`]: `x && false`, `x || FORCE`, `[s()]`, `typeof x`;
//! through a `const` of the component's too, `const ok = props.v || FORCE`, #149), or whatever
//! values its signals take (`Calls::range`: `a() && b()`, `a` only ever written `1` or `2`, is
//! always truthy, #207: [`Evidence::flips_never`]); a
//! branch the constants never take; a return a finalizer that always completes abruptly
//! overrides; a function only ever called directly with primitives, or (per-prop constancy,
//! #159) used only as the rows of a `const` list of constants (`ROWS.map(Row)`, `<For
//! each={ROWS}>{Row}</For>`: its parameter holds those items, no getters); and code after the first statement at the top of the body that
//! always completes abruptly (a `return`, a `throw`, an `if`/`else` that always does: the
//! final return when it is one).
//!
//! A plain signal proven never to change (`Calls::held`) decides the branches it selects: when
//! nothing else is found, a prop in the test's deciding position on a branch only it opens is
//! evidence (`a() || props.f()`, `a` holding `false`, #198: [`Evidence::opened_change`]) in a
//! component the module does not render alone (`CheckCx::renders_alone`); a signal's read
//! there is not.
//!
//! A test that decides the same way on every run (narrowed: a plain signal proven never to
//! change, `Calls::never`; or one whose truthiness never flips) runs the branch it takes as plain
//! code, so its returns are reported only for a choice that may change returned there: directly
//! (`return b() ? x : y`, `main`'s answer, review of #166 round 4), or (research C6, #189) in
//! the branch the test is proven always to take ([`Evidence::taken`]), as the branch's own
//! return (nothing before it but declarations and expression statements): a binding holding a
//! snapshot of a choice, JSX branches included (`const r = b() ? <i /> : <b />; if (!a()) return
//! r;`: `Captures::snapshot`, `Snapshot::rendered`), a call of a derived function whose body is
//! one (`return pick()`: `Captures::derived`), or a sequence ending in one; the choice's test
//! decides ([`Evidence::decides`]) and a conditional's branches are not the same expression
//! ([`Evidence::stale_choice`]). Only that return is reported (the other branch never runs),
//! with no fix: moved into JSX, the narrowed test leaves the choice the one made once.
//!
//! The lifetime premise: every report assumes the component may still be mounted when the
//! source changes (Solid's contract: a component lives while its sources change). One its
//! parent unmounts first (a `<Show>` closed before the write) is reported too: whether a caller
//! the module does not see renders it conditionally is not decidable from the module
//! (`docs/rules/listing/components-return-once.md`, `signal_writes` `*-disposed-child`).
//!
//! The fixes move the condition into JSX: always a fragment around it (`<>{cond ? a : b}</>`,
//! same rendering, now reactive), and `<Show>` or `<Switch>`/`<Match>` when those names can
//! render the runtime's built-ins there (`CheckCx::built_ins_for_fix`: the fix imports one the
//! file does not, so TypeScript resolves it too) and every branch they make a child is never a
//! function ([`never_function`]: a function child is a render callback, called with the
//! condition's accessor, where the returned function is called with no argument) and no
//! branch reads what the condition narrows ([`narrowed_in`]: TypeScript types a child outside
//! the condition, so `<Show when={x}>{x.y}</Show>` would lose the narrowing the conditional
//! has; the fragment keeps it; a later `<Match when>` is typed alone too; a `const` alias of
//! the condition narrows as the condition does, TS 4.4; so does a `this is` method guard on its
//! object). An early return is
//! fixed the same way when it is a guard: the only one, `if (cond) return a;` (no `else`,
//! nothing else in it) written directly before a final `return b;` that is not conditional
//! itself, so nothing runs between them: the pair becomes `return <Show when={cond}
//! fallback={b}>a</Show>;` or `return <>{cond ? a : b}</>;`. Any other early return has no fix
//! (what runs between it and the final return would run conditionally in the original).
//!
//! No fix where the condition reads a binding holding a snapshot as a whole
//! ([`Evidence::stale`]: `const ok = !props.user`, `({ on }) => …`): in JSX it reads the same
//! snapshot, so the fix would change nothing at run time and only silence the report (#149).
//! The report stands: the source it was read from is what to move into JSX.

use std::cell::OnceCell;
use std::rc::Rc;

use oxc_ast::ast::*;
use oxc_ast::match_member_expression;
use oxc_ast_visit::{Visit, walk};
use oxc_span::{ContentEq, GetSpan};
use oxc_syntax::scope::ScopeId;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashMap;
use solid_kernel::{Edit, Span, Suggestion};
use solid_semantic::calls::{Changes, SolidPrimitive, Tracked};
use solid_semantic::snapshots::{Captures, Snapshot};

use super::narrowing::{Props, narrowed_in, union_free_props};
use crate::built_ins::BuiltIns;
use crate::{Check, CheckCx, ComponentFn, Needs, Visits};

pub struct ComponentsReturnOnce;

const EARLY: &str = "Solid components run once, so an early return breaks reactivity: the branch is never decided again. Move the condition inside JSX, such as a fragment or <Show />";
const CONDITIONAL: &str = "Solid components run once, so a conditional return breaks reactivity: the branch is never decided again. Move the condition inside JSX, such as a fragment or <Show />";

/// The rule's registration (`build.rs` collects it): its presets' levels and options.
pub(crate) const RULE: crate::RuleMeta =
    crate::RuleMeta::new(&ComponentsReturnOnce, crate::Presets::all(1));

impl Check for ComponentsReturnOnce {
    fn rule(&self) -> &'static str {
        "solid/components-return-once"
    }

    fn description(&self) -> &'static str {
        "an early or conditional return in a component, which runs once"
    }

    /// The coverage: whether TypeScript checks the file decides whether a props type may be a
    /// union a `<Show>` fix would lose the narrowing of (`narrowing::union_free_props`), asked only for a fix.
    fn needs(&self) -> Needs {
        Needs::COVERAGE
    }

    fn visits(&self) -> Visits {
        Visits {
            components: true,
            ..Visits::default()
        }
    }

    fn component(&self, cx: &mut CheckCx<'_, '_>, component: ComponentFn<'_, '_>) {
        if !component.has_block() {
            return;
        }
        let mut found = Vec::new();
        Scan {
            cx: &*cx,
            found: &mut found,
            body: component.statements(),
            props: Props::default(),
            props_read: false,
        }
        .component(component, component.statements(), component.scope());
        for (span, message, suggestions) in found {
            cx.report(span, message, suggestions);
        }
    }
}

struct Scan<'s, 'c, 'a> {
    cx: &'s CheckCx<'c, 'a>,
    found: &'s mut Vec<(Span, &'static str, Vec<Suggestion>)>,
    /// The component's body: where [`narrowed_in`] looks for the `const`s a test reads.
    body: &'s [Statement<'a>],
    /// The component's props objects (the parameter, an alias, `merge`/`omit` of it), sorted:
    /// [`narrowed_in`]'s exception, when their type is proven not a union. Read once there is a
    /// return to fix ([`Scan::props`]).
    props: Props,
    props_read: bool,
}

impl<'a> Scan<'_, '_, 'a> {
    fn component(
        &mut self,
        component: ComponentFn<'_, 'a>,
        statements: &[Statement<'a>],
        scope: Option<ScopeId>,
    ) {
        // The final return: the first statement at the top of the body that always completes
        // abruptly (a `return`, a `throw`, an `if`/`else` both of whose branches do), when it is
        // a return. What follows it never runs (function declarations hoist, and their returns
        // are their own).
        let at = statements.iter().position(always_abrupt);
        let last = at.and_then(|at| match &statements[at] {
            Statement::ReturnStatement(statement) => Some(&**statement),
            _ => None,
        });
        let live = at.map_or(statements, |at| &statements[..=at]);
        let cx = self.cx;
        let evidence = Evidence::new(cx, component);
        let mut returns = Returns {
            found: Vec::new(),
            conditions: Vec::new(),
            chosen: 0,
            unfixable: Vec::new(),
            evidence: &evidence,
        };
        for statement in live {
            returns.visit_statement(statement);
        }
        let early = returns
            .found
            .iter()
            .filter(|(span, _)| last.is_none_or(|last| last.span != *span))
            .count();
        for (span, changes) in returns.found {
            // Reported only where a condition deciding it is proven to change.
            if !changes {
                continue;
            }
            if last.is_none_or(|last| last.span != span) {
                let suggestions = if early == 1 && !returns.unfixable.contains(&span) {
                    self.props(component);
                    self.guard(statements, last, span, scope, &evidence)
                } else {
                    Vec::new()
                };
                self.found.push((span, EARLY, suggestions));
            }
        }
        let Some(argument) = last.and_then(|last| last.argument.as_ref()) else {
            return;
        };
        let suggestions = match argument {
            // The first test is evaluated whenever the return is; a later one only when the
            // tests before it are falsy, which nothing proves of a test that does not change.
            Expression::ConditionalExpression(conditional) => {
                if !evidence.decides(&conditional.test) {
                    return;
                }
                let mut tests = vec![&conditional.test];
                let mut next = &conditional.alternate;
                while let Expression::ConditionalExpression(inner) = next {
                    tests.push(&inner.test);
                    next = &inner.alternate;
                }
                if evidence.stale(&tests) {
                    Vec::new()
                } else {
                    self.props(component);
                    self.conditional(conditional, scope)
                }
            }
            Expression::LogicalExpression(logical) => {
                if !evidence.decides(&logical.left) {
                    return;
                }
                if evidence.stale(&[&logical.left]) {
                    Vec::new()
                } else {
                    self.props(component);
                    self.logical(logical, scope)
                }
            }
            _ => return,
        };
        self.found.push((argument.span(), CONDITIONAL, suggestions));
    }

    /// Reads the component's props objects into [`Scan::props`], once a fix is to be built:
    /// only when the props' type is proven not a union (`narrowing::union_free_props`; in a file
    /// TypeScript does not check, always).
    fn props(&mut self, component: ComponentFn<'_, 'a>) {
        if self.props_read {
            return;
        }
        self.props_read = true;
        let unchecked = self.cx.type_scope() == crate::types::TypeScope::Unchecked;
        self.props = union_free_props(self.cx, component, unchecked);
    }

    /// The fixes of a guard, the one early return: `if (test) return a;` (no `else`, the
    /// return alone in it) written directly before the final `return b;`, which is not
    /// conditional itself. The pair becomes one return whose condition is in JSX:
    /// `<Show when={test} fallback={b}>a</Show>` (when `Show` is the built-in there) or
    /// `<>{test ? a : b}</>`; nothing runs between them, so nothing else changes.
    fn guard(
        &self,
        statements: &[Statement<'a>],
        last: Option<&ReturnStatement<'a>>,
        early: Span,
        scope: Option<ScopeId>,
        evidence: &Evidence<'_, '_, 'a, '_>,
    ) -> Vec<Suggestion> {
        let Some(last) = last else {
            return Vec::new();
        };
        let Some(position) = statements
            .iter()
            .position(|statement| statement.span() == last.span)
        else {
            return Vec::new();
        };
        // The statement before it, past empty ones (`if (a) { return x; };`).
        let Some(Statement::IfStatement(guard)) = statements[..position]
            .iter()
            .rev()
            .find(|statement| !matches!(statement, Statement::EmptyStatement(_)))
        else {
            return Vec::new();
        };
        if guard.alternate.is_some() || evidence.stale(&[&guard.test]) {
            return Vec::new();
        }
        let early_return = match &guard.consequent {
            Statement::ReturnStatement(statement) => &**statement,
            Statement::BlockStatement(block) => match block.body.as_slice() {
                [Statement::ReturnStatement(statement)] => &**statement,
                _ => return Vec::new(),
            },
            _ => return Vec::new(),
        };
        if early_return.span != early {
            return Vec::new();
        }
        let otherwise = last.argument.as_ref();
        if matches!(
            otherwise,
            Some(Expression::ConditionalExpression(_) | Expression::LogicalExpression(_))
        ) {
            return Vec::new();
        }
        let then = early_return.argument.as_ref();
        let text = |node: &Expression<'a>| self.cx.text(node);
        let operand = |node: Option<&Expression<'a>>| match node {
            None => "undefined".to_owned(),
            Some(node @ Expression::SequenceExpression(_)) => format!("({})", text(node)),
            Some(node) => text(node).to_owned(),
        };
        let test = match &guard.test {
            test @ (Expression::AssignmentExpression(_)
            | Expression::SequenceExpression(_)
            | Expression::ConditionalExpression(_)
            | Expression::ArrowFunctionExpression(_)
            | Expression::YieldExpression(_)) => format!("({})", text(test)),
            test => text(test).to_owned(),
        };
        let span = Span::new(guard.span.start, last.span.end);
        let nothing = |node: Option<&Expression<'a>>| node.is_none_or(is_nothing);
        let mut suggestions = Vec::new();
        let branches: Vec<&Expression<'a>> = then.into_iter().chain(otherwise).collect();
        if !narrowed_in(self.cx, &self.props, self.body, &[&guard.test], &branches)
            && let Some(built_ins) = self.built_ins(scope, &["Show"])
        {
            let tag = &built_ins.tags[0];
            let show = match (nothing(then), nothing(otherwise)) {
                (true, true) => None,
                (true, false) if !otherwise.is_some_and(never_function) => None,
                (false, _) if !then.is_some_and(never_function) => None,
                (true, false) => Some(format!(
                    "<{tag} when={{!({})}}>{}</{tag}>",
                    text(&guard.test),
                    self.child(otherwise.expect("not nothing"))
                )),
                (false, true) => Some(format!(
                    "<{tag} when={{{test}}}>{}</{tag}>",
                    self.child(then.expect("not nothing"))
                )),
                (false, false) => Some(format!(
                    "<{tag} when={{{test}}} fallback={{{}}}>{}</{tag}>",
                    operand(otherwise),
                    self.child(then.expect("not nothing"))
                )),
            };
            if let Some(show) = show {
                suggestions.push(Suggestion::new(
                    "Render the branches with <Show>",
                    built_ins.edits(Edit::new(span, format!("return {show};"))),
                ));
            }
        }
        suggestions.push(Suggestion::new(
            "Return one fragment with the condition inside",
            vec![Edit::new(
                span,
                format!(
                    "return <>{{{test} ? {} : {}}}</>;",
                    operand(then),
                    operand(otherwise)
                ),
            )],
        ));
        suggestions
    }

    /// How the fix writes Solid's `names` (`CheckCx::built_ins_for_fix`), when it can.
    fn built_ins(&self, scope: Option<ScopeId>, names: &[&str]) -> Option<BuiltIns> {
        self.cx
            .built_ins_for_fix(scope.unwrap_or(ScopeId::new(0)), names)
    }

    /// `node` as a JSX child: as written when it is an element or fragment.
    fn child(&self, node: &Expression<'a>) -> String {
        let text = self.cx.text(node);
        match node {
            Expression::JSXElement(_) | Expression::JSXFragment(_) => text.to_owned(),
            _ => format!("{{{text}}}"),
        }
    }

    fn conditional(
        &self,
        conditional: &ConditionalExpression<'a>,
        scope: Option<ScopeId>,
    ) -> Vec<Suggestion> {
        let mut conditions = vec![(&conditional.test, &conditional.consequent)];
        let mut fallback = &conditional.alternate;
        while let Expression::ConditionalExpression(next) = fallback {
            conditions.push((&next.test, &next.consequent));
            fallback = &next.alternate;
        }
        let span = conditional.span;
        let text = |node: &Expression<'a>| self.cx.text(node);
        let fallback_attribute = |fallback: &Expression<'a>| {
            if is_nothing(fallback) {
                String::new()
            } else {
                format!(" fallback={{{}}}", text(fallback))
            }
        };
        let mut suggestions = Vec::new();
        // A child that may be a function would be a render callback (called with the
        // condition's accessor), where the original returns it for the runtime to call bare.
        let child = if is_nothing(&conditional.consequent) {
            &conditional.alternate
        } else {
            &conditional.consequent
        };
        if conditions.len() >= 2 {
            let tests: Vec<&Expression<'a>> = conditions.iter().map(|(test, _)| *test).collect();
            let branches: Vec<&Expression<'a>> = conditions
                .iter()
                .map(|(_, consequent)| *consequent)
                .chain([fallback])
                .collect();
            if conditions
                .iter()
                .all(|(_, consequent)| never_function(consequent))
                && !narrowed_in(self.cx, &self.props, self.body, &tests, &branches)
                && let Some(built_ins) = self.built_ins(scope, &["Switch", "Match"])
            {
                let [switch, case] = [&built_ins.tags[0], &built_ins.tags[1]];
                let matches: Vec<String> = conditions
                    .iter()
                    .map(|(test, consequent)| {
                        format!(
                            "<{case} when={{{}}}>{}</{case}>",
                            text(test),
                            self.child(consequent)
                        )
                    })
                    .collect();
                suggestions.push(Suggestion::new(
                    "Render the branches with <Switch> and <Match>",
                    built_ins.edits(Edit::new(
                        span,
                        format!(
                            "<{switch}{}>\n{}\n</{switch}>",
                            fallback_attribute(fallback),
                            matches.join("\n")
                        ),
                    )),
                ));
            }
        } else if conditions.len() == 1
            && never_function(child)
            && !narrowed_in(
                self.cx,
                &self.props,
                self.body,
                &[&conditional.test],
                &[&conditional.consequent, &conditional.alternate],
            )
            && let Some(built_ins) = self.built_ins(scope, &["Show"])
        {
            let tag = &built_ins.tags[0];
            let replacement = if is_nothing(&conditional.consequent) {
                format!(
                    "<{tag} when={{!({})}}>{}</{tag}>",
                    text(&conditional.test),
                    self.child(&conditional.alternate)
                )
            } else {
                format!(
                    "<{tag} when={{{}}}{}>{}</{tag}>",
                    text(&conditional.test),
                    fallback_attribute(&conditional.alternate),
                    self.child(&conditional.consequent)
                )
            };
            suggestions.push(Suggestion::new(
                "Render the branches with <Show>",
                built_ins.edits(Edit::new(span, replacement)),
            ));
        }
        suggestions.push(self.fragment_of(span));
        suggestions
    }

    fn logical(&self, logical: &LogicalExpression<'a>, scope: Option<ScopeId>) -> Vec<Suggestion> {
        let mut suggestions = Vec::new();
        if logical.operator == LogicalOperator::And
            && never_function(&logical.right)
            && !narrowed_in(
                self.cx,
                &self.props,
                self.body,
                &[&logical.left],
                &[&logical.right],
            )
            && let Some(built_ins) = self.built_ins(scope, &["Show"])
        {
            let tag = &built_ins.tags[0];
            suggestions.push(Suggestion::new(
                "Render it with <Show>",
                built_ins.edits(Edit::new(
                    logical.span,
                    format!(
                        "<{tag} when={{{}}}>{}</{tag}>",
                        self.cx.text(&logical.left),
                        self.child(&logical.right)
                    ),
                )),
            ));
        }
        suggestions.push(self.fragment_of(logical.span));
        suggestions
    }

    fn fragment_of(&self, span: Span) -> Suggestion {
        let text = &self.cx.source()[span.start as usize..span.end as usize];
        Suggestion::new(
            "Wrap the condition in a fragment",
            vec![Edit::new(span, format!("<>{{{text}}}</>"))],
        )
    }
}

/// Whether a condition of `component` is proven able to change once the component ran
/// ([`Evidence::decides`]): the rule reports only those (an unknown condition, `matchMedia(…)`,
/// `localStorage`, a module `let`, an imported context, may never change: silent).
struct Evidence<'s, 'c, 'a, 'f> {
    cx: &'s CheckCx<'c, 'a>,
    component: ComponentFn<'f, 'a>,
    /// The component's props objects and snapshots (`CheckCx::captures`), on first use.
    captures: OnceCell<Rc<Captures>>,
    /// The props premise holds: not every use of the function is a direct call with
    /// primitives (`FunctionUse::primitive_calls_only`): its parameter then holds values
    /// nothing changes (rows of a `const` list of constants, `ROWS.map(Row)` and `<For
    /// each={ROWS}>{Row}</For>`, are per-prop constancy's: `CheckCx::props_member_constant`).
    /// On first use.
    premise: OnceCell<bool>,
    /// The locals an object pattern of a prop binds, each with its key and the props object
    /// read (`None`: the parameter's own pattern, `({ on }) => …`): a prop's value read once.
    /// Sorted, on first use.
    destructured: OnceCell<Vec<(SymbolId, &'f str, Option<SymbolId>)>>,
    /// The `const`s the component's own run initializes that the captures hold no snapshot
    /// of (a plain binding with an initializer, in its body, not in a function inside it:
    /// `const ok = u !== undefined` over `const u = props.user`), each with whether its
    /// initializer, read once there, is proven able to change ([`Evidence::changes`], the
    /// `const`s declared before followed the same way; #149). On first use, in source order,
    /// each initializer walked once.
    aliases: OnceCell<FxHashMap<SymbolId, bool>>,
    /// [`Evidence::consts`], on first use.
    consts: OnceCell<Vec<(SymbolId, &'f Expression<'a>)>>,
    /// [`Evidence::truthiness`], on first use.
    truthiness: OnceCell<FxHashMap<SymbolId, bool>>,
}

impl<'s, 'c, 'a, 'f> Evidence<'s, 'c, 'a, 'f> {
    fn new(cx: &'s CheckCx<'c, 'a>, component: ComponentFn<'f, 'a>) -> Self {
        Evidence {
            cx,
            component,
            captures: OnceCell::new(),
            premise: OnceCell::new(),
            destructured: OnceCell::new(),
            aliases: OnceCell::new(),
            consts: OnceCell::new(),
            truthiness: OnceCell::new(),
        }
    }

    fn captures(&self) -> &Captures {
        self.captures
            .get_or_init(|| self.cx.captures(self.component))
    }

    fn premise(&self) -> bool {
        *self.premise.get_or_init(|| {
            let calls = self.cx.calls();
            let node = self.component.node_id();
            !calls.function_use(node).primitive_calls_only()
        })
    }

    /// Whether `test`, an `if`'s or a final conditional's test, decides differently once
    /// the component ran: its truthiness is not settled ([`settled_at`]: `x && false`,
    /// `x || FORCE`, `[s()]`, a folded `const`), [`Evidence::changes`], and some read in it
    /// can flip its truthiness ([`Evidence::flips_never`] does not hold).
    fn decides(&self, test: &Expression<'_>) -> bool {
        self.settled(test).is_none() && self.changes(test) && !self.flips_never(test)
    }

    /// Whether `expression`'s value is proven able to change: it reads, whenever it is
    /// evaluated, a source that changes. The evaluation fact's certain slot (an accessor's,
    /// a memo's or a store's read that changes, `CheckCx::slots`); or, through the operators,
    /// members, calls and literals evaluated whenever the expression is (not a logical's right
    /// or a conditional's branch the constants do not select, nothing after a `?.`, nothing
    /// inside a function), a member of one of the component's props objects not proven
    /// constant at every render site (the props premise, `CheckCx::props_member_constant`), a
    /// snapshot (`Captures::snapshot`: a `const` holding such a read once; not one a type
    /// decides, of a computed source that does not change, or of props constant at every site,
    /// `CheckCx::snapshot_constant`), or a local the props parameter's pattern binds at a key
    /// not constant at every render site. The props premise does not hold of a function only
    /// ever called directly with primitives. One walk of the expression; when it finds
    /// nothing, a branch only a signal that never changes opens may still read a prop under the
    /// props premise ([`Evidence::opened_change`], #198).
    fn changes(&self, expression: &Expression<'_>) -> bool {
        self.changes_in(expression, None)
    }

    /// [`Evidence::changes`]; `building`: [`Evidence::aliases`] while it is built (the
    /// `const`s declared before, in source order).
    fn changes_in(
        &self,
        expression: &Expression<'_>,
        building: Option<&FxHashMap<SymbolId, bool>>,
    ) -> bool {
        let cx = self.cx;
        if self.changing_read(expression) {
            return true;
        }
        let truthy = |node: &Expression<'_>| self.settled(node);
        let mut work = vec![expression];
        while let Some(node) = work.pop() {
            solid_kernel::work::tick();
            let node = super::unwrap_ts(node.without_parentheses());
            // A tracked read of a changing source that runs whenever this part does.
            if matches!(
                node,
                Expression::CallExpression(_)
                    | Expression::StaticMemberExpression(_)
                    | Expression::ComputedMemberExpression(_)
            ) && self.changing_read(node)
            {
                return true;
            }
            match node {
                Expression::ParenthesizedExpression(inner) => work.push(&inner.expression),
                Expression::UnaryExpression(unary) => work.push(&unary.argument),
                Expression::BinaryExpression(binary) => {
                    work.push(&binary.left);
                    work.push(&binary.right);
                }
                Expression::LogicalExpression(logical) => {
                    work.push(&logical.left);
                    let runs = match logical.operator {
                        LogicalOperator::And => truthy(&logical.left) == Some(true),
                        LogicalOperator::Or => truthy(&logical.left) == Some(false),
                        LogicalOperator::Coalesce => cx
                            .values()
                            .of(&cx.facts.scoping, &logical.left)
                            .candidates()
                            .is_some_and(|values| values.iter().all(|value| value.nullish())),
                    };
                    if runs {
                        work.push(&logical.right);
                    }
                }
                Expression::ConditionalExpression(conditional) => {
                    work.push(&conditional.test);
                    match truthy(&conditional.test) {
                        Some(true) => work.push(&conditional.consequent),
                        Some(false) => work.push(&conditional.alternate),
                        None => {}
                    }
                }
                Expression::AssignmentExpression(assignment)
                    if assignment.operator == AssignmentOperator::Assign =>
                {
                    work.push(&assignment.right);
                }
                Expression::SequenceExpression(sequence) => {
                    work.extend(sequence.expressions.iter())
                }
                Expression::TemplateLiteral(template) => work.extend(template.expressions.iter()),
                Expression::ArrayExpression(array) => {
                    for element in &array.elements {
                        match element {
                            ArrayExpressionElement::SpreadElement(spread) => {
                                work.push(&spread.argument);
                            }
                            ArrayExpressionElement::Elision(_) => {}
                            element => work.extend(element.as_expression()),
                        }
                    }
                }
                Expression::CallExpression(call) if self.untrack(call) => {
                    // `untrack(fn)` runs `fn` whenever the test runs: its value is what `fn`
                    // returns, read once there (an arrow's expression, or an accessor's call).
                    match call.arguments.first().and_then(Argument::as_expression) {
                        Some(Expression::ArrowFunctionExpression(arrow)) => {
                            work.extend(arrow.get_expression());
                        }
                        Some(Expression::Identifier(accessor))
                            if accessor
                                .reference_id
                                .get()
                                .and_then(|reference| {
                                    cx.facts.scoping.get_reference(reference).symbol_id()
                                })
                                .is_some_and(|symbol| match cx.calls().tracked(symbol) {
                                    // A direct read of the accessor: a write not shown only
                                    // silences it (the test is not shown to change).
                                    Some(Tracked::Accessor) => {
                                        matches!(cx.calls().changes(symbol), Changes::Shown(_))
                                    }
                                    Some(Tracked::Memo) => self.memo_changes(symbol),
                                    _ => false,
                                }) =>
                        {
                            return true;
                        }
                        _ => {}
                    }
                }
                Expression::CallExpression(call) => {
                    work.push(&call.callee);
                    work.extend(call.arguments.iter().map(|argument| match argument {
                        Argument::SpreadElement(spread) => &spread.argument,
                        argument => argument.to_expression(),
                    }));
                }
                Expression::ChainExpression(chain) => {
                    // What runs whatever the `?.`s find: the object of the first one in
                    // evaluation order (the deepest), and everything inside it.
                    let mut link = chain_link(&chain.expression);
                    let mut always = None;
                    while let Some((optional, object)) = link {
                        if optional {
                            always = Some(object);
                        }
                        link = expression_link(object);
                    }
                    work.extend(always);
                }
                node @ match_member_expression!(Expression) => {
                    let member = node.to_member_expression();
                    if self.props_member(member) {
                        return true;
                    }
                    work.push(member.object());
                    if let MemberExpression::ComputedMemberExpression(computed) = member {
                        work.push(&computed.expression);
                    }
                }
                Expression::Identifier(identifier) => {
                    if let Some(symbol) = identifier
                        .reference_id
                        .get()
                        .and_then(|reference| cx.facts.scoping.get_reference(reference).symbol_id())
                        && (self.snapshot(symbol)
                            || self.destructured(symbol)
                            || self.alias(symbol, building))
                    {
                        return true;
                    }
                }
                _ => {}
            }
        }
        // `main`'s answer found nothing: a read in the test's deciding position on a branch
        // only a held signal selects (the test itself, not an alias).
        building.is_none() && self.opened_change(expression)
    }

    /// Whether the test `expression`'s truthiness is, through branches only a plain signal
    /// proven never to change selects (`Calls::held`, the grant of `Never`: `createSignal(false)`'s
    /// `a() || b()` is `b()` whenever it runs, #198), that of a read proven able to move it. The
    /// grant tier of research 2.2 and 2.9: asked only when [`Evidence::changes_in`] found
    /// nothing (`main`'s answer), of the test itself (not of an alias), and only in a deciding
    /// position: the test, through `!`, a logical whose left operand a held signal decides to
    /// evaluate the right (whose value the logical then is), and a conditional whose test a
    /// held signal decides (its selected branch). Anything else (an operator, a comparison, a
    /// logical the constants or nothing decide) is no evidence: `(a() || b()) === 5` never
    /// moves with `b`. The read in that position is evidence of one kind alone: a member (or a
    /// member's call) of one of the component's props objects under the props premise
    /// ([`Evidence::props_member`]), in a component the module does not render alone. A signal's read is not (nothing local proves it changes
    /// after the component read it: a write may come before the read, be cleared, reset, or
    /// write the same value). The decider's own read stays a read of a source that does not
    /// change.
    fn opened_change(&self, expression: &Expression<'_>) -> bool {
        let cx = self.cx;
        // Only where the props premise decides: a component the module does not render alone
        // (`CheckCx::renders_alone`), so a caller it does not see may pass a getter. Rendered
        // alone, the per-prop constancy decides, and what it cannot prove constant (a function
        // literal, a frozen object's member) is no grant.
        if cx
            .calls()
            .function(self.component.node_id())
            .is_none_or(|id| cx.renders_alone(id))
        {
            return false;
        }
        let held = |node: &Expression<'_>| {
            solid_semantic::evaluation::held(&cx.facts.scoping, || cx.calls(), node)
        };
        let mut node = expression;
        // Whether a held signal selected the branch `node` is.
        let mut opened = false;
        loop {
            solid_kernel::work::tick();
            node = super::unwrap_ts(node.without_parentheses());
            match node {
                Expression::UnaryExpression(unary)
                    if unary.operator == UnaryOperator::LogicalNot =>
                {
                    node = &unary.argument;
                }
                Expression::LogicalExpression(logical) => {
                    let Some(held) = held(&logical.left) else {
                        return false;
                    };
                    let right = match logical.operator {
                        LogicalOperator::And => held.truthy,
                        LogicalOperator::Or => !held.truthy,
                        LogicalOperator::Coalesce => held.nullish,
                    };
                    if !right {
                        // The logical is the held read itself.
                        return false;
                    }
                    opened = true;
                    node = &logical.right;
                }
                Expression::ConditionalExpression(conditional) => {
                    let Some(held) = held(&conditional.test) else {
                        return false;
                    };
                    opened = true;
                    node = if held.truthy {
                        &conditional.consequent
                    } else {
                        &conditional.alternate
                    };
                }
                Expression::CallExpression(call) if opened => {
                    return matches!(
                        super::unwrap_ts(call.callee.without_parentheses()),
                        callee @ match_member_expression!(Expression)
                            if self.props_member(callee.to_member_expression())
                    );
                }
                node @ match_member_expression!(Expression) if opened => {
                    return self.props_member(node.to_member_expression());
                }
                _ => return false,
            }
        }
    }

    /// Whether a fix that moves `tests` into JSX would still read a value the component's run
    /// fixed: a binding read as a whole (not the object of a member read, nor `k in o`'s
    /// object, not a callee, not a global, which may be an accessor) that is a snapshot of a
    /// changing read or a prop's local ([`Evidence::snapshot`], [`Evidence::destructured`]:
    /// `const ok = !props.user`, `({ on }) => …`), or a member read of such a snapshot holding
    /// a primitive (`kind.length`). In JSX it reads the same value, so the fix would change
    /// nothing at run time and only silence the report (#149 B3): no fix. The report stands:
    /// the source it was read from is what to move into JSX.
    fn stale(&self, tests: &[&Expression<'_>]) -> bool {
        let cx = self.cx;
        let snapshot = |identifier: &IdentifierReference<'_>| {
            identifier
                .reference_id
                .get()
                .and_then(|reference| cx.facts.scoping.get_reference(reference).symbol_id())
                .is_some_and(|symbol| {
                    self.snapshot(symbol) || self.destructured(symbol) || self.alias(symbol, None)
                })
        };
        let mut work: Vec<&Expression<'_>> = tests.to_vec();
        while let Some(expression) = work.pop() {
            solid_kernel::work::tick();
            match super::unwrap_ts(expression) {
                Expression::Identifier(identifier) => {
                    if snapshot(identifier) {
                        return true;
                    }
                }
                Expression::UnaryExpression(unary) => work.push(&unary.argument),
                Expression::LogicalExpression(logical) => {
                    work.push(&logical.left);
                    work.push(&logical.right);
                }
                // `k in o` reads `o`'s keys again, as a member read does.
                Expression::BinaryExpression(binary) if binary.operator == BinaryOperator::In => {
                    work.push(&binary.left);
                }
                Expression::BinaryExpression(binary) => {
                    work.push(&binary.left);
                    work.push(&binary.right);
                }
                Expression::ConditionalExpression(conditional) => {
                    work.push(&conditional.test);
                    work.push(&conditional.consequent);
                    work.push(&conditional.alternate);
                }
                Expression::SequenceExpression(sequence) => {
                    work.extend(sequence.expressions.iter());
                }
                Expression::TemplateLiteral(template) => {
                    work.extend(template.expressions.iter());
                }
                Expression::AssignmentExpression(assignment) => work.push(&assignment.right),
                // The call runs again; its arguments are read again.
                Expression::CallExpression(call) => work.extend(
                    call.arguments
                        .iter()
                        .filter_map(|argument| argument.as_expression()),
                ),
                // A member read reads its object's member again (a store's, a props getter),
                // unless the object is a snapshot the constants know as a primitive.
                expression @ match_member_expression!(Expression) => {
                    let mut object = expression;
                    while let Some(member) = object.as_member_expression() {
                        solid_kernel::work::tick();
                        if let MemberExpression::ComputedMemberExpression(computed) = member {
                            work.push(&computed.expression);
                        }
                        object = super::unwrap_ts(member.object());
                    }
                    if let Expression::Identifier(identifier) = object
                        && identifier
                            .reference_id
                            .get()
                            .and_then(|reference| {
                                cx.facts.scoping.get_reference(reference).symbol_id()
                            })
                            .is_some_and(|symbol| {
                                matches!(
                                    cx.values().binding(symbol),
                                    Some(solid_semantic::Value::OneOf(_))
                                )
                            })
                        && snapshot(identifier)
                    {
                        return true;
                    }
                }
                // Literals, functions, JSX: nothing read.
                _ => {}
            }
        }
        false
    }

    /// Whether `expression` is a proven tracked read of a source whose value changes: the
    /// evaluation fact's certain slot (`Slots::certain`: a changing read evaluated whenever the
    /// expression is; a conditional read or an unknown leaf beside it never takes its place),
    /// but a memo's call only when its value is shown to change ([`Evidence::memo_changes`]: a
    /// memo that re-runs to the same value, `createMemo(() => { s(); return "x"; })`, changes
    /// nothing, as `Captures` holds of a snapshot of it; #149). The slot holds the first such
    /// read: when it is a memo whose value does not change, [`Evidence::changes_in`] asks each
    /// part on its own.
    fn changing_read(&self, expression: &Expression<'_>) -> bool {
        match self.cx.slots(expression).certain {
            Some(evidence) if evidence.kind == Tracked::Memo => self.memo_changes(evidence.symbol),
            Some(_) => true,
            None => false,
        }
    }

    /// Whether `test`, an `if`'s test, never changes as a whole: every leaf it evaluates, on
    /// any branch, is invariant or a direct read of a plain signal proven never to change
    /// (`Slots::never`: [`solid_semantic::calls::Calls::never`], no use of its setter that can
    /// run may write another value, #162, or it has none; holding a primitive literal where it
    /// is converted): `a()`, `!a()`, `a() === literal`, `a() && b()` with `b` setterless. The
    /// test decides the same way on every run. An aggregate of every leaf: one leaf's proof
    /// counts only when every other leaf has one too, so a read that may change beside or
    /// behind a narrowed one keeps the evaluation fact's answer (#166; research 2.9).
    fn narrowed_read(&self, test: &Expression<'_>) -> bool {
        let cx = self.cx;
        cx.slots(test)
            .never
            .is_some_and(|never| never.holds(cx.calls()))
    }

    /// Whether the value of the memo `symbol` changes (`Timing::changes`: its function re-runs
    /// on a read its result is computed from).
    fn memo_changes(&self, symbol: SymbolId) -> bool {
        let cx = self.cx;
        cx.timing()
            .is_some_and(|timing| timing.changes(cx.settled(), symbol))
    }

    /// `symbol` is a `const` the component initializes whose initializer is proven able to
    /// change ([`Evidence::aliases`]).
    fn alias(&self, symbol: SymbolId, building: Option<&FxHashMap<SymbolId, bool>>) -> bool {
        let aliases = match building {
            Some(building) => building,
            None => self.aliases(),
        };
        aliases.get(&symbol).copied().unwrap_or(false)
    }

    /// The `const`s the component's own run initializes: a plain binding with an initializer,
    /// in its body or a block of it, never in a function inside it; in source order. On first
    /// use (one visit of each statement).
    fn consts(&self) -> &[(SymbolId, &'f Expression<'a>)] {
        self.consts.get_or_init(|| {
            // The body's statements and the blocks in them, never a function's: one visit of
            // each statement, in source order.
            let mut found: Vec<(SymbolId, &'f Expression<'a>)> = Vec::new();
            let mut work: Vec<&'f Statement<'a>> =
                self.component.statements().iter().rev().collect();
            while let Some(statement) = work.pop() {
                solid_kernel::work::tick();
                match statement {
                    Statement::VariableDeclaration(declaration)
                        if declaration.kind == VariableDeclarationKind::Const =>
                    {
                        for declarator in &declaration.declarations {
                            if let BindingPattern::BindingIdentifier(id) = &declarator.id
                                && let Some(symbol) = id.symbol_id.get()
                                && let Some(init) = &declarator.init
                            {
                                found.push((symbol, init));
                            }
                        }
                    }
                    Statement::BlockStatement(block) => work.extend(block.body.iter().rev()),
                    Statement::IfStatement(statement) => {
                        work.extend(&statement.alternate);
                        work.push(&statement.consequent);
                    }
                    Statement::LabeledStatement(statement) => work.push(&statement.body),
                    Statement::TryStatement(statement) => {
                        if let Some(finalizer) = &statement.finalizer {
                            work.extend(finalizer.body.iter().rev());
                        }
                        if let Some(handler) = &statement.handler {
                            work.extend(handler.body.body.iter().rev());
                        }
                        work.extend(statement.block.body.iter().rev());
                    }
                    Statement::SwitchStatement(statement) => {
                        for case in statement.cases.iter().rev() {
                            work.extend(case.consequent.iter().rev());
                        }
                    }
                    Statement::ForStatement(statement) => work.push(&statement.body),
                    Statement::ForInStatement(statement) => work.push(&statement.body),
                    Statement::ForOfStatement(statement) => work.push(&statement.body),
                    Statement::WhileStatement(statement) => work.push(&statement.body),
                    Statement::DoWhileStatement(statement) => work.push(&statement.body),
                    _ => {}
                }
            }
            found
        })
    }

    /// The truthiness each of the component's `const`s ([`Evidence::consts`]) has whatever its
    /// unknown parts hold ([`settled_at`] of its initializer, the `const`s declared before read
    /// the same way): `const ok = props.v || FORCE` is always truthy, as the test written in
    /// place is (#149). On first use, in source order, each initializer once.
    fn truthiness(&self) -> &FxHashMap<SymbolId, bool> {
        self.truthiness.get_or_init(|| {
            let mut settled = FxHashMap::default();
            for &(symbol, init) in self.consts() {
                if let Some(truthy) =
                    settled_at(self.cx, init, SETTLED_DEPTH, Some(&settled), false)
                {
                    settled.insert(symbol, truthy);
                }
            }
            settled
        })
    }

    /// [`settled_at`], through the component's `const`s ([`Evidence::truthiness`]).
    fn settled(&self, test: &Expression<'_>) -> Option<bool> {
        settled_at(self.cx, test, SETTLED_DEPTH, Some(self.truthiness()), false)
    }

    /// Whether `test`'s truthiness is settled by what every value of the sources it reads
    /// shares (`Calls::range`: `a() && b()`, `a` written `1` then `2`, `b` holding `2`, is
    /// always truthy), as [`settled_at`] settles it. A read that changes among values of one
    /// truthiness never decides differently. Silence only: asked of a test already proven to
    /// change ([`Evidence::changes`]), never to choose which branch is walked or which read is
    /// evidence (a branch it opens may hold a read that is no evidence otherwise).
    fn flips_never(&self, test: &Expression<'_>) -> bool {
        settled_at(self.cx, test, SETTLED_DEPTH, Some(self.truthiness()), true).is_some()
    }

    fn aliases(&self) -> &FxHashMap<SymbolId, bool> {
        self.aliases.get_or_init(|| {
            let found = self.consts();
            let captures = self.captures();
            let mut decided = FxHashMap::default();
            for &(symbol, init) in found {
                // A rendered choice is followed here, as before it was a snapshot
                // ([`Evidence::snapshot`]).
                if captures
                    .snapshot(symbol)
                    .is_some_and(|snapshot| !snapshot.rendered)
                {
                    continue;
                }
                let changes = self.changes_in(init, Some(&decided));
                decided.insert(symbol, changes);
            }
            decided
        })
    }

    /// `call` is Solid's `untrack`, proven (`Calls::primitive`).
    fn untrack(&self, call: &CallExpression<'_>) -> bool {
        self.cx
            .calls()
            .primitive(call.node_id())
            .is_some_and(|primitive| {
                primitive.proven && primitive.primitive == SolidPrimitive::Untrack
            })
    }

    /// `member` reads a props object of the component at a key it does not hide, not
    /// constant at every render site.
    fn props_member(&self, member: &MemberExpression<'_>) -> bool {
        let Expression::Identifier(object) = member.object() else {
            return false;
        };
        let Some(key) = member.static_property_name() else {
            return false;
        };
        let Some(key) = key.as_str() else {
            return false;
        };
        let cx = self.cx;
        let Some(symbol) = object
            .reference_id
            .get()
            .and_then(|reference| cx.facts.scoping.get_reference(reference).symbol_id())
        else {
            return false;
        };
        let captures = self.captures();
        let Ok(at) = captures
            .props()
            .binary_search_by_key(&symbol, |object| object.symbol)
        else {
            return false;
        };
        let hidden = &captures.props()[at].hidden;
        hidden
            .binary_search_by(|hidden| hidden.as_str().cmp(key))
            .is_err()
            && self.premise()
            && !cx.props_member_constant(self.component, captures, symbol, key)
    }

    /// `symbol` is a snapshot of the component whose source is proven to change.
    fn snapshot(&self, symbol: SymbolId) -> bool {
        let Some(snapshot) = self.captures().snapshot(symbol) else {
            return false;
        };
        // A rendered choice (`Snapshot::rendered`) is an alias here ([`Evidence::aliases`]),
        // as before research C6 made it a snapshot.
        !snapshot.rendered && self.proven(snapshot)
    }

    /// `snapshot`, one of the component's, holds a value whose source is proven to change.
    fn proven(&self, snapshot: &Snapshot) -> bool {
        let cx = self.cx;
        let captures = self.captures();
        // A snapshot only a signal that never changes made one (`Snapshot::folded`) is no
        // evidence here: a test asks its truthiness, which nothing proves moves.
        if !snapshot.candidates.is_empty() || snapshot.folded {
            return false;
        }
        // Policy: the first computed source the snapshot waits on decides (`main`'s). A test
        // asks its truthiness: that another memo beside it changes value proves no branch
        // moves, so this reader takes no grant from the others (research 2.9: silent, never a
        // report the slots alone would add).
        if let Some(&computed) = snapshot.pending.first()
            && !cx
                .timing()
                .is_some_and(|timing| timing.changes(cx.settled(), computed))
        {
            return false;
        }
        // Made of props reads only: the props premise (and not constant at every site).
        snapshot.props.is_none()
            || (self.premise() && !cx.snapshot_constant(self.component, captures, snapshot))
    }

    /// The truthiness `test`, an `if`'s that decides the same way on every run, always has:
    /// the literal a plain signal proven never to change holds, read directly or through `!`
    /// (`evaluation::held`, the grant of `Calls::never`: a write it proves never runs is no
    /// value the signal takes); or else settled by what every value of the sources it reads
    /// shares ([`settled_at`] with `Calls::range`, as [`Evidence::flips_never`] asks). `None`
    /// when neither is proven: which branch runs is then not known.
    fn taken(&self, test: &Expression<'_>) -> Option<bool> {
        let cx = self.cx;
        solid_semantic::evaluation::held(&cx.facts.scoping, || cx.calls(), test)
            .map(|held| held.truthy)
            .or_else(|| settled_at(cx, test, SETTLED_DEPTH, Some(self.truthiness()), true))
    }

    /// Research C6 (#189): whether `argument`, a return's value evaluated at `at` (the
    /// return's start), through parentheses and TypeScript's wrappers, is a choice made once
    /// that may change:
    ///
    /// - a binding holding a snapshot of a choice (`const r = b() ? <i /> : <b />`, JSX
    ///   branches included: `Snapshot::rendered`), declared in the component's run before `at`;
    /// - a call with no argument of a derived function declared before `at` whose body is a
    ///   choice (`Captures::derived`: `const pick = () => b() ? x : y`, `pick()`);
    /// - a sequence whose last expression is a choice (`(foo(), b() ? x : y)`).
    ///
    /// The snapshot's source proven to change ([`Evidence::proven`]), and the choice's test
    /// deciding differently once the component ran ([`Evidence::decides`]: a conditional's
    /// test or the left operand of `&&` or `||`; not `??`, which chooses by nullishness), with
    /// a conditional's branches not the same expression ([`ContentEq`]: either renders the
    /// same).
    fn stale_choice(&self, argument: &Expression<'_>, at: u32) -> bool {
        let cx = self.cx;
        let symbol = |identifier: &IdentifierReference<'_>| {
            identifier
                .reference_id
                .get()
                .and_then(|reference| cx.facts.scoping.get_reference(reference).symbol_id())
        };
        // The initializer of one of the component's `const`s, declared before `at`.
        let init = |symbol: SymbolId| {
            self.consts()
                .iter()
                .find(|&&(declared, _)| declared == symbol)
                .map(|&(_, init)| super::unwrap_ts(init.without_parentheses()))
                .filter(|init| init.span().end <= at)
        };
        let choice = match super::unwrap_ts(argument.without_parentheses()) {
            Expression::SequenceExpression(sequence) => match sequence.expressions.last() {
                Some(last) => super::unwrap_ts(last.without_parentheses()),
                None => return false,
            },
            Expression::Identifier(identifier) => {
                let Some(symbol) = symbol(identifier) else {
                    return false;
                };
                let Some(snapshot) = self.captures().snapshot(symbol) else {
                    return false;
                };
                if snapshot.member.is_some() || !self.proven(snapshot) {
                    return false;
                }
                let Some(init) = init(symbol) else {
                    return false;
                };
                init
            }
            Expression::CallExpression(call) if call.arguments.is_empty() && !call.optional => {
                let Expression::Identifier(callee) =
                    super::unwrap_ts(call.callee.without_parentheses())
                else {
                    return false;
                };
                let Some(symbol) = symbol(callee) else {
                    return false;
                };
                let Some(snapshot) = self.captures().derived(symbol) else {
                    return false;
                };
                if !self.proven(snapshot) {
                    return false;
                }
                let Some(Expression::ArrowFunctionExpression(arrow)) = init(symbol) else {
                    return false;
                };
                let Some(body) = arrow.get_expression() else {
                    return false;
                };
                super::unwrap_ts(body.without_parentheses())
            }
            _ => return false,
        };
        match choice {
            Expression::ConditionalExpression(conditional) => {
                self.decides(&conditional.test)
                    && !super::unwrap_ts(conditional.consequent.without_parentheses()).content_eq(
                        super::unwrap_ts(conditional.alternate.without_parentheses()),
                    )
            }
            // `??` chooses by nullishness, which a truthiness that flips does not move
            // (`b() ?? <i />`, `b` a boolean: always `b()`): not followed.
            Expression::LogicalExpression(logical) => {
                logical.operator != LogicalOperator::Coalesce && self.decides(&logical.left)
            }
            _ => false,
        }
    }

    /// `symbol` is bound by an object pattern of a prop, at a key not constant at every render
    /// site: the props parameter's (`({ on }) => …`), or a top-level declarator's whose
    /// initializer is one of the props objects (`const { on } = props`; a `let` none of whose
    /// locals is written). A prop's value read once.
    fn destructured(&self, symbol: SymbolId) -> bool {
        let locals = self.destructured.get_or_init(|| {
            let mut locals = Vec::new();
            if let Some(parameter) = self.component.params().items.first() {
                let pattern = match &parameter.pattern {
                    BindingPattern::AssignmentPattern(assignment) => &assignment.left,
                    pattern => pattern,
                };
                if let BindingPattern::ObjectPattern(pattern) = pattern {
                    pattern_locals(pattern, None, &mut locals);
                }
            }
            let scoping = &self.cx.facts.scoping;
            for statement in self.component.statements() {
                solid_kernel::work::tick();
                let Statement::VariableDeclaration(declaration) = statement else {
                    continue;
                };
                for declarator in &declaration.declarations {
                    let BindingPattern::ObjectPattern(pattern) = &declarator.id else {
                        continue;
                    };
                    let Some(Expression::Identifier(object)) =
                        declarator.init.as_ref().map(|init| super::unwrap_ts(init))
                    else {
                        continue;
                    };
                    let Some(object) = object
                        .reference_id
                        .get()
                        .and_then(|reference| scoping.get_reference(reference).symbol_id())
                    else {
                        continue;
                    };
                    if self
                        .captures()
                        .props()
                        .binary_search_by_key(&object, |props| props.symbol)
                        .is_err()
                    {
                        continue;
                    }
                    let start = locals.len();
                    pattern_locals(pattern, Some(object), &mut locals);
                    // A local written later holds another value: not followed.
                    if declaration.kind != VariableDeclarationKind::Const {
                        let declared = locals.split_off(start);
                        if declared.iter().all(|(local, ..)| {
                            !scoping
                                .get_resolved_references(*local)
                                .any(|reference| reference.is_write())
                        }) {
                            locals.extend(declared);
                        }
                    }
                }
            }
            locals.sort_unstable();
            locals
        });
        let Ok(at) = locals.binary_search_by_key(&symbol, |(symbol, ..)| *symbol) else {
            return false;
        };
        let (_, key, object) = locals[at];
        let cx = self.cx;
        if !self.premise() {
            return false;
        }
        match object {
            None => !cx
                .calls()
                .function(self.component.node_id())
                .is_some_and(|id| cx.renders_alone(id) && cx.prop_constant(id, key).is_constant()),
            Some(object) => {
                let captures = self.captures();
                let Ok(at) = captures
                    .props()
                    .binary_search_by_key(&object, |props| props.symbol)
                else {
                    return false;
                };
                captures.props()[at]
                    .hidden
                    .binary_search_by(|hidden| hidden.as_str().cmp(key))
                    .is_err()
                    && !cx.props_member_constant(self.component, captures, object, key)
            }
        }
    }
}

/// The locals `pattern` binds directly at a static key (a default allowed: it applies only
/// where the prop is absent), each with its key and the props object it is read from (`None`:
/// the parameter itself).
fn pattern_locals<'f>(
    pattern: &'f ObjectPattern<'_>,
    object: Option<SymbolId>,
    locals: &mut Vec<(SymbolId, &'f str, Option<SymbolId>)>,
) {
    for property in &pattern.properties {
        solid_kernel::work::tick();
        let Some(key) = super::static_key(&property.key) else {
            continue;
        };
        let local = match &property.value {
            BindingPattern::BindingIdentifier(local) => local,
            BindingPattern::AssignmentPattern(assignment) => match &assignment.left {
                BindingPattern::BindingIdentifier(local) => local,
                _ => continue,
            },
            _ => continue,
        };
        locals.extend(local.symbol_id.get().map(|symbol| (symbol, key, object)));
    }
}

/// Whether `statement` always completes abruptly: a `return` or a `throw`, a block holding
/// one at its top level, an `if` with an `else` whose branches both do. Followed
/// [`SETTLED_DEPTH`] deep (past it: not known to).
fn always_abrupt(statement: &Statement<'_>) -> bool {
    always_abrupt_at(statement, SETTLED_DEPTH)
}

fn always_abrupt_at(statement: &Statement<'_>, depth: usize) -> bool {
    solid_kernel::work::tick();
    let Some(depth) = depth.checked_sub(1) else {
        return false;
    };
    match statement {
        Statement::ReturnStatement(_) | Statement::ThrowStatement(_) => true,
        Statement::BlockStatement(block) => block
            .body
            .iter()
            .any(|statement| always_abrupt_at(statement, depth)),
        Statement::IfStatement(guard) => {
            guard
                .alternate
                .as_ref()
                .is_some_and(|alternate| always_abrupt_at(alternate, depth))
                && always_abrupt_at(&guard.consequent, depth)
        }
        // A finalizer that does, or a block and a handler that both do.
        Statement::TryStatement(attempt) => {
            let all = |body: &[Statement<'_>]| {
                body.iter()
                    .any(|statement| always_abrupt_at(statement, depth))
            };
            attempt
                .finalizer
                .as_ref()
                .is_some_and(|finalizer| all(&finalizer.body))
                || (all(&attempt.block.body)
                    && attempt
                        .handler
                        .as_ref()
                        .is_none_or(|handler| all(&handler.body.body)))
        }
        _ => false,
    }
}

/// The deepest an expression is followed for [`settled_at`]: past it, not settled.
const SETTLED_DEPTH: usize = 32;

/// The truthiness `test` has whatever its unknown parts hold, when it has one: the constants'
/// ([`Values`]); `!` of a settled one; `x && y` falsy when either side is, `x || y` truthy when
/// either side is, the other side's when one is settled the other way; a conditional whose
/// selected branch, or both, settle; a sequence's last operand; an assignment's value; always
/// truthy: an array, object, function, class or regular expression literal, `new`, `typeof`,
/// a template with text; `void` always falsy. Followed [`SETTLED_DEPTH`] deep (a worklist is
/// not needed: each level is one node).
///
/// `bindings`: the truthiness of the component's `const`s ([`Evidence::truthiness`]), read
/// where `test` is one of them as a whole (#149: `const ok = props.v || FORCE; if (ok)` is as
/// settled as `if (props.v || FORCE)`).
///
/// `ranges`: a call of a signal's or a memo's accessor whose every value the module knows
/// (`Calls::range`) has the truthiness they all share. A fact about values, not about which
/// reads are evidence: only [`Evidence::flips_never`] asks it (a branch a range opens may read
/// what is no evidence otherwise).
fn settled_at(
    cx: &CheckCx<'_, '_>,
    test: &Expression<'_>,
    depth: usize,
    bindings: Option<&FxHashMap<SymbolId, bool>>,
    ranges: bool,
) -> Option<bool> {
    solid_kernel::work::tick();
    let test = super::unwrap_ts(test.without_parentheses());
    if let Some(truthy) = cx.values().of(&cx.facts.scoping, test).truthy() {
        return Some(truthy);
    }
    if ranges
        && let Expression::CallExpression(_) = test
        && let Some(truthy) =
            solid_semantic::evaluation::range(&cx.facts.scoping, || cx.calls(), test)
                .and_then(|range| range.truthy)
    {
        return Some(truthy);
    }
    if let Expression::Identifier(identifier) = test {
        return identifier
            .reference_id
            .get()
            .and_then(|reference| cx.facts.scoping.get_reference(reference).symbol_id())
            .and_then(|symbol| bindings?.get(&symbol).copied());
    }
    let depth = depth.checked_sub(1)?;
    let at = |node: &Expression<'_>| settled_at(cx, node, depth, bindings, ranges);
    match test {
        Expression::UnaryExpression(unary) => match unary.operator {
            UnaryOperator::LogicalNot => at(&unary.argument).map(|truthy| !truthy),
            UnaryOperator::Typeof => Some(true),
            UnaryOperator::Void => Some(false),
            _ => None,
        },
        Expression::LogicalExpression(logical) => {
            let left = at(&logical.left);
            match logical.operator {
                LogicalOperator::And => match left {
                    Some(false) => Some(false),
                    Some(true) => at(&logical.right),
                    None => (at(&logical.right) == Some(false)).then_some(false),
                },
                LogicalOperator::Or => match left {
                    Some(true) => Some(true),
                    Some(false) => at(&logical.right),
                    None => (at(&logical.right) == Some(true)).then_some(true),
                },
                LogicalOperator::Coalesce => None,
            }
        }
        Expression::ConditionalExpression(conditional) => match at(&conditional.test) {
            Some(true) => at(&conditional.consequent),
            Some(false) => at(&conditional.alternate),
            None => {
                let consequent = at(&conditional.consequent)?;
                (at(&conditional.alternate) == Some(consequent)).then_some(consequent)
            }
        },
        Expression::SequenceExpression(sequence) => at(sequence.expressions.last()?),
        Expression::AssignmentExpression(assignment)
            if assignment.operator == AssignmentOperator::Assign =>
        {
            at(&assignment.right)
        }
        Expression::ArrayExpression(_)
        | Expression::ObjectExpression(_)
        | Expression::FunctionExpression(_)
        | Expression::ArrowFunctionExpression(_)
        | Expression::ClassExpression(_)
        | Expression::RegExpLiteral(_)
        | Expression::NewExpression(_) => Some(true),
        Expression::TemplateLiteral(template) => template
            .quasis
            .iter()
            .any(|quasi| {
                quasi
                    .value
                    .cooked
                    .as_ref()
                    .is_some_and(|text| !text.is_empty())
            })
            .then_some(true),
        _ => None,
    }
}

/// A link of an optional chain, as written at its top: whether it is optional itself (`?.`),
/// and its object or callee.
fn chain_link<'b, 'a>(element: &'b ChainElement<'a>) -> Option<(bool, &'b Expression<'a>)> {
    match element {
        ChainElement::CallExpression(call) => Some((call.optional, &call.callee)),
        ChainElement::TSNonNullExpression(inner) => Some((false, &inner.expression)),
        element => element
            .as_member_expression()
            .map(|member| (member.optional(), member.object())),
    }
}

/// [`chain_link`] of a link below the top (a call or a member inside the chain).
fn expression_link<'b, 'a>(node: &'b Expression<'a>) -> Option<(bool, &'b Expression<'a>)> {
    match node.without_parentheses() {
        Expression::CallExpression(call) => Some((call.optional, &call.callee)),
        Expression::TSNonNullExpression(inner) => Some((false, &inner.expression)),
        node => node
            .as_member_expression()
            .map(|member| (member.optional(), member.object())),
    }
}

/// Whether `node`'s value is never a function: JSX, a literal, an array or object literal, an
/// operator's primitive result, or a conditional of these. A function as `<Show>`'s or
/// `<Match>`'s child is a render callback, called with the condition's accessor, where the
/// component's return value is a function the runtime calls with no argument; the branches'
/// other values render alike in both places.
fn never_function(node: &Expression<'_>) -> bool {
    match super::unwrap_ts(node) {
        Expression::JSXElement(_)
        | Expression::JSXFragment(_)
        | Expression::NullLiteral(_)
        | Expression::BooleanLiteral(_)
        | Expression::NumericLiteral(_)
        | Expression::BigIntLiteral(_)
        | Expression::StringLiteral(_)
        | Expression::TemplateLiteral(_)
        | Expression::ArrayExpression(_)
        | Expression::ObjectExpression(_)
        | Expression::UnaryExpression(_)
        | Expression::BinaryExpression(_)
        | Expression::UpdateExpression(_) => true,
        Expression::ConditionalExpression(conditional) => {
            never_function(&conditional.consequent) && never_function(&conditional.alternate)
        }
        _ => false,
    }
}

/// What renders nothing: `null`, `false`, `""`, or an empty fragment.
fn is_nothing(node: &Expression<'_>) -> bool {
    match node {
        Expression::NullLiteral(_) => true,
        Expression::BooleanLiteral(literal) => !literal.value,
        Expression::StringLiteral(literal) => literal.value.is_empty(),
        Expression::JSXFragment(fragment) => fragment.children.is_empty(),
        _ => false,
    }
}

/// The return statements of a function body, not of the functions inside it, each with
/// whether a condition deciding whether it runs is proven able to change ([`Evidence`]): an
/// enclosing `if`'s test, a `switch`'s discriminant, a loop's test or the iterated value. A
/// branch the constants show is never taken is not walked (its returns never run).
struct Returns<'n, 's, 'c, 'a, 'f> {
    found: Vec<(Span, bool)>,
    /// For each enclosing statement that decides whether the return runs: whether what decides
    /// it is proven able to change.
    conditions: Vec<bool>,
    /// How many enclosing branches are reported only for the stale choice they return
    /// ([`Returns::stale_choice`]): a return there has no fix.
    chosen: usize,
    /// The returns found under such a branch: the guard's fix would move only the narrowed
    /// test into JSX, where the choice returned stays the one made once (#149 B3).
    unfixable: Vec<Span>,
    evidence: &'n Evidence<'s, 'c, 'a, 'f>,
}

impl Returns<'_, '_, '_, '_, '_> {
    /// Whether a return of `statement` (not of a function inside it) returns a conditional or
    /// logical expression (`?:`, `&&`, `||`, `??`) that [`Evidence::changes`] holds.
    fn changing_choice(&self, statement: &Statement<'_>) -> bool {
        struct Choices<'n, 's, 'c, 'a, 'f> {
            evidence: &'n Evidence<'s, 'c, 'a, 'f>,
            found: bool,
        }
        impl<'a> Visit<'a> for Choices<'_, '_, '_, '_, '_> {
            fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
                solid_kernel::work::tick();
            }
            fn visit_return_statement(&mut self, statement: &ReturnStatement<'a>) {
                if let Some(argument) = &statement.argument
                    && matches!(
                        super::unwrap_ts(argument.without_parentheses()),
                        Expression::ConditionalExpression(_) | Expression::LogicalExpression(_)
                    )
                    && self.evidence.changes(argument)
                {
                    self.found = true;
                }
            }
            fn visit_function(&mut self, _: &Function<'a>, _: oxc_syntax::scope::ScopeFlags) {}
            fn visit_arrow_function_expression(&mut self, _: &ArrowFunctionExpression<'a>) {}
            fn visit_class(&mut self, _: &Class<'a>) {}
        }
        let mut choices = Choices {
            evidence: self.evidence,
            found: false,
        };
        choices.visit_statement(statement);
        choices.found
    }

    /// Research C6 (#189): which branch of `statement`, whose test decides the same way on
    /// every run (narrowed, or never flipping), returns a choice made once that may change.
    /// Asked only where [`Returns::changing_choice`] found none, of the branch the test always
    /// takes: its truthiness is settled by every value its sources can take
    /// ([`Evidence::taken`]); the other branch never runs, and nothing in it is reported. The
    /// return is the branch itself, or the first statement of its block that is not a
    /// declaration or an expression statement (nothing before it can skip it); its value is,
    /// through parentheses and TypeScript's wrappers, a binding holding a snapshot of a choice,
    /// a call of a derived function whose body is one, or a sequence ending in a choice
    /// ([`Evidence::stale_choice`]). `Some(true)`: the consequent; `Some(false)`: the
    /// alternate.
    fn stale_choice(&self, statement: &IfStatement<'_>) -> Option<bool> {
        let truthy = self.evidence.taken(&statement.test)?;
        let branch = if truthy {
            &statement.consequent
        } else {
            statement.alternate.as_ref()?
        };
        let returned = match branch {
            Statement::ReturnStatement(returned) => returned,
            Statement::BlockStatement(block) => {
                let mut first = None;
                for statement in &block.body {
                    solid_kernel::work::tick();
                    match statement {
                        Statement::VariableDeclaration(_)
                        | Statement::ExpressionStatement(_)
                        | Statement::FunctionDeclaration(_)
                        | Statement::EmptyStatement(_) => {}
                        Statement::ReturnStatement(returned) => {
                            first = Some(returned);
                            break;
                        }
                        _ => return None,
                    }
                }
                first?
            }
            _ => return None,
        };
        let argument = returned.argument.as_ref()?;
        self.evidence
            .stale_choice(argument, returned.span.start)
            .then_some(truthy)
    }

    fn condition(&mut self, changes: bool, walk: impl FnOnce(&mut Self)) {
        self.conditions.push(changes);
        walk(self);
        self.conditions.pop();
    }
}

impl<'a> Visit<'a> for Returns<'_, '_, '_, '_, '_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_return_statement(&mut self, statement: &ReturnStatement<'a>) {
        let changes = self.conditions.iter().any(|changes| *changes);
        self.found.push((statement.span, changes));
        if self.chosen > 0 {
            self.unfixable.push(statement.span);
        }
        walk::walk_return_statement(self, statement);
    }

    fn visit_if_statement(&mut self, statement: &IfStatement<'a>) {
        self.visit_expression(&statement.test);
        let truthy = self.evidence.settled(&statement.test);
        // A narrowed test, or one whose truthiness never flips whatever values its sources
        // take ([`Evidence::flips_never`]), decides the same way on every run, so its branch
        // runs as plain code, unless a return there is itself a conditional or logical choice
        // that may change: only the early return's report covers that stale choice (review of
        // #166, round 4).
        // A test that decides the same way on every run, with no changing choice returned
        // directly: the branch it always takes may still return a choice made once (research
        // C6, #189: [`Returns::stale_choice`]), whose return alone is reported.
        let mut chosen = None;
        let changes = truthy.is_none()
            && self.evidence.changes(&statement.test)
            && !((self.evidence.narrowed_read(&statement.test)
                || self.evidence.flips_never(&statement.test))
                && !self.changing_choice(&statement.consequent)
                && !statement
                    .alternate
                    .as_ref()
                    .is_some_and(|alternate| self.changing_choice(alternate))
                && {
                    chosen = self.stale_choice(statement);
                    chosen.is_none()
                });
        let branch = |this: &mut Self, statement: &Statement<'a>, taken: bool| {
            let granted = chosen == Some(taken);
            this.chosen += usize::from(granted);
            this.condition(changes && (chosen.is_none() || granted), |this| {
                this.visit_statement(statement);
            });
            this.chosen -= usize::from(granted);
        };
        if truthy != Some(false) {
            branch(self, &statement.consequent, true);
        }
        if let Some(alternate) = &statement.alternate
            && truthy != Some(true)
        {
            branch(self, alternate, false);
        }
    }

    fn visit_switch_statement(&mut self, statement: &SwitchStatement<'a>) {
        // The discriminant decides only against a `case` test: `default` alone always runs.
        let changes = statement.cases.iter().any(|case| case.test.is_some())
            && self.evidence.changes(&statement.discriminant);
        self.condition(changes, |this| walk::walk_switch_statement(this, statement));
    }

    fn visit_try_statement(&mut self, statement: &TryStatement<'a>) {
        // A finalizer that always completes abruptly replaces whatever the block or the
        // handler returned: their returns never decide what the component returns.
        if let Some(finalizer) = &statement.finalizer
            && finalizer.body.iter().any(always_abrupt)
        {
            self.visit_block_statement(finalizer);
            return;
        }
        walk::walk_try_statement(self, statement);
    }

    fn visit_for_statement(&mut self, statement: &ForStatement<'a>) {
        let changes = statement
            .test
            .as_ref()
            .is_some_and(|test| self.evidence.changes(test));
        self.condition(changes, |this| walk::walk_for_statement(this, statement));
    }

    fn visit_for_in_statement(&mut self, statement: &ForInStatement<'a>) {
        let changes = self.evidence.changes(&statement.right);
        self.condition(changes, |this| walk::walk_for_in_statement(this, statement));
    }

    fn visit_for_of_statement(&mut self, statement: &ForOfStatement<'a>) {
        // An array literal of plain elements runs the body as many times whatever they hold.
        let fixed = matches!(super::unwrap_ts(&statement.right), Expression::ArrayExpression(array)
        if array.elements.iter().all(|element| {
            !matches!(element, ArrayExpressionElement::SpreadElement(_))
        }));
        let changes = !fixed && self.evidence.changes(&statement.right);
        self.condition(changes, |this| walk::walk_for_of_statement(this, statement));
    }

    fn visit_while_statement(&mut self, statement: &WhileStatement<'a>) {
        let changes = self.evidence.changes(&statement.test);
        self.condition(changes, |this| walk::walk_while_statement(this, statement));
    }

    fn visit_do_while_statement(&mut self, statement: &DoWhileStatement<'a>) {
        // The body's first pass runs whatever the test: a return the test alone decides is
        // reached on the first pass, or after the test was read as it is then.
        self.condition(false, |this| walk::walk_do_while_statement(this, statement));
    }

    fn visit_function(&mut self, _: &Function<'a>, _: oxc_syntax::scope::ScopeFlags) {}

    fn visit_arrow_function_expression(&mut self, _: &ArrowFunctionExpression<'a>) {}

    fn visit_class(&mut self, _: &Class<'a>) {}
}
