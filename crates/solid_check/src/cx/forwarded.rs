//! A component's props forwarded to native attributes (research C1, #80 item 1):
//! [`CheckCx::props_forwarded`] and [`CheckCx::prop_written_by`].
//!
//! Question: where does the component `id` write what a render site passes at `key`, unchanged,
//! into a native element's attribute (`function Link(props) { return <a href={props.to} />; }`)?
//! Answer: the attributes whose whole value (parentheses aside) is the static, non-optional
//! member `key` of the component's props parameter ([`Tracked::Props`]: a plain identifier,
//! never written, of a function rendered as a component), on an element whose tag is a plain
//! lowercase name, when that parameter **only forwards**:
//!
//! - every render site is a tag of this module ([`CheckCx::renders_alone`]: not exported,
//!   passed on, stored, `<Dynamic>`- or `createComponent`-rendered);
//! - every use of the parameter is a member read ([`UseKind::Member`] not written, or
//!   [`UseKind::MemberEscape`], whose member's value, not the object, is passed on): no write
//!   at any depth, no method called on it (`props.init()` runs with the props object as
//!   `this`: [`UseKind::MethodCall`]), no alias, argument, spread, rest, return or other
//!   hand-off (each another kind: the call graph lists every value reference, and one it does
//!   not classify is [`UseKind::Other`]);
//! - each of those reads is the whole value of a JSX expression container (`{props.key}`, an
//!   attribute's or a child's; the walk counts them against the call graph's uses), so no
//!   code of the component computes with a prop: no condition, check, call or loop on one
//!   decides what it renders (a component element given `{props.key}` may: the rule asks the
//!   element to run unconditionally);
//! - a `function` whose code never reads its `arguments` (`arguments[0]` is the props object).
//!
//! Then nothing but the render site writes the props object, so `props.key` reads at every
//! read what that site passes at the key ([`CheckCx::prop_written_by`] tells which attribute
//! that is). Empty otherwise: a value read through anything else (`props.to + ""`,
//! `` `${props.to}` ``, `sanitize(props.to)`, `merge`, an alias) is not forwarded unchanged.
//!
//! # Cost
//!
//! One walk of the module on first use, asked by a rule only for a render site whose value it
//! already judges (never before its cheaper checks); then hash lookups. The only-forwards test
//! is linear in the parameter's uses, once per component; a site's writers are listed once per
//! component and key.

use std::cell::{OnceCell, RefCell};

use oxc_ast::ast::{
    Expression, JSXAttributeItem, JSXAttributeName, JSXAttributeValue, JSXElement, JSXElementName,
    JSXExpressionContainer,
};
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_str::CompactStr;
use oxc_syntax::node::NodeId;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use solid_semantic::calls::{Calls, FnId, Tracked, UseKind};
use solid_semantic::prop_constancy::SiteValue;

use crate::CheckCx;

#[derive(Default)]
pub(crate) struct Cells {
    reads: OnceCell<Reads>,
    /// [`CheckCx::mentions_script`], found once.
    script: OnceCell<bool>,
    /// Each rendered component's props parameter ([`Tracked::Props`]), found once.
    parameters: OnceCell<FxHashMap<FnId, SymbolId>>,
    /// [`CheckCx::props_may_forward`]'s keys, by component (`None`: its parameter does not
    /// only forward): each found once.
    forwards: RefCell<FxHashMap<FnId, Option<FxHashSet<CompactStr>>>>,
    /// [`CheckCx::prop_written_by`]'s writers, by component and key: each listed once.
    writers: RefCell<FxHashMap<(FnId, CompactStr), FxHashSet<Span>>>,
}

/// A native element's attribute whose whole value is a member of a component's props
/// parameter ([`CheckCx::props_forwarded`]).
#[derive(Clone, Debug)]
pub struct Forward {
    /// The element's node, for the render facts.
    pub element: NodeId,
    /// The element's span, for the modes.
    pub element_span: Span,
    /// The element's tag.
    pub tag: CompactStr,
    /// The attribute's name as written (`href`, `prop:href`).
    pub name: CompactStr,
    /// The attribute.
    pub attribute: Span,
}

/// Every forwarding read of the module, by component and key.
#[derive(Default)]
struct Reads {
    forwards: FxHashMap<(FnId, CompactStr), Vec<Forward>>,
    /// By component, its props parameter's uses that are a JSX expression container's whole
    /// value (`{props.key}`, an attribute's or a child's).
    plain: FxHashMap<FnId, usize>,
}

impl CheckCx<'_, '_> {
    /// Whether the module's text holds `script:` in any ASCII case anywhere: a constant the
    /// constants fold to a `javascript:` URL, or to a start that decides one, spells those
    /// letters and the colon in its source (a recall gate before building the constants for a
    /// render site's name; a URL spelled through escapes, or split inside `script:`, is
    /// missed). One scan of the text per document.
    pub fn mentions_script(&self) -> bool {
        *self.shared.forwarded.script.get_or_init(|| {
            // At each colon (a constant number per line of code, whatever the names' lengths),
            // the six bytes before it.
            let source = self.source();
            source.match_indices(':').any(|(at, _)| {
                solid_kernel::work::tick();
                at >= 6 && source.as_bytes()[at - 6..at].eq_ignore_ascii_case(b"script")
            })
        })
    }

    /// The native attributes the component `id` writes `props.key` into, unchanged, when its
    /// props parameter only forwards (see the module documentation); empty otherwise.
    pub fn props_forwarded(&self, id: FnId, key: &str) -> &[Forward] {
        if !self.props_may_forward(id, key) {
            return &[];
        }
        let Some(parameter) = self.props_parameter(id) else {
            return &[];
        };
        let reads =
            self.shared.forwarded.reads.get_or_init(|| {
                Reads::find(&self.module.program, &self.facts.scoping, self.calls())
            });
        // Only plain reads: no use of the parameter decides anything in the component's code.
        if reads.plain.get(&id).copied().unwrap_or(0) != self.calls().uses(parameter).len() {
            return &[];
        }
        reads
            .forwards
            .get(&(id, CompactStr::from(key)))
            .map_or(&[], Vec::as_slice)
    }

    /// The call graph's half of [`CheckCx::props_forwarded`], with no walk: the props parameter
    /// of the component `id` only forwards, and some use of it passes on a member it reads at
    /// `key` (a [`UseKind::MemberEscape`] whose identifier is followed by `.key`, an ASCII name:
    /// a JSX value among them). The gate a rule asks before judging a site's value. The keys
    /// found once per component, linear in the parameter's uses; then a hash lookup.
    pub fn props_may_forward(&self, id: FnId, key: &str) -> bool {
        if let Some(keys) = self.shared.forwarded.forwards.borrow().get(&id) {
            return keys.as_ref().is_some_and(|keys| keys.contains(key));
        }
        let keys = self
            .props_parameter(id)
            .filter(|&parameter| self.forwards_only(id, parameter))
            .map(|parameter| {
                let source = self.source().as_bytes();
                let name = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'$';
                self.calls()
                    .uses(parameter)
                    .iter()
                    .filter_map(|(_, used)| {
                        solid_kernel::work::tick();
                        if used.kind != UseKind::MemberEscape {
                            return None;
                        }
                        let rest = source.get(used.span.end as usize..)?.strip_prefix(b".")?;
                        let length = rest.iter().take_while(|&&byte| name(byte)).count();
                        // A name that goes on past ASCII is not read here.
                        if length == 0 || rest.get(length).is_some_and(|&byte| byte >= 0x80) {
                            return None;
                        }
                        std::str::from_utf8(&rest[..length])
                            .ok()
                            .map(CompactStr::from)
                    })
                    .collect::<FxHashSet<CompactStr>>()
            });
        let found = keys.as_ref().is_some_and(|keys| keys.contains(key));
        self.shared.forwarded.forwards.borrow_mut().insert(id, keys);
        found
    }

    /// The props parameter of the component `id` ([`Tracked::Props`]): its first parameter, a
    /// plain identifier, never written, of a function rendered as a component. The module's
    /// symbols scanned once.
    fn props_parameter(&self, id: FnId) -> Option<SymbolId> {
        self.shared
            .forwarded
            .parameters
            .get_or_init(|| {
                let calls = self.calls();
                let scoping = &self.facts.scoping;
                let mut parameters = FxHashMap::default();
                for symbol in scoping.symbol_ids() {
                    solid_kernel::work::tick();
                    if calls.tracked(symbol) != Some(Tracked::Props) {
                        continue;
                    }
                    let scope = scoping.symbol_scope_id(symbol);
                    if !scoping.scope_flags(scope).is_function() {
                        continue;
                    }
                    if let Some(function) = calls.function(scoping.get_node_id(scope)) {
                        parameters.insert(function, symbol);
                    }
                }
                parameters
            })
            .get(&id)
            .copied()
    }

    /// Whether the props object of the component `id` reads, at `key`, the attribute at `span`
    /// of one of its render sites (research C1, [`PropConstancy::writers`]): that attribute is
    /// the key's last writer at a site whose keys are known (no spread of a binding, no
    /// namespaced or `__proto__` attribute), and every render site is seen.
    ///
    /// [`PropConstancy::writers`]: solid_semantic::prop_constancy::PropConstancy::writers
    pub fn prop_written_by(&self, id: FnId, key: &str, span: Span) -> bool {
        if !self.renders_alone(id) {
            return false;
        }
        let slot = (id, CompactStr::from(key));
        if let Some(writers) = self.shared.forwarded.writers.borrow().get(&slot) {
            return writers.contains(&span);
        }
        let writers: FxHashSet<Span> = match self.prop_constancy().writers(id, key) {
            Ok(values) => values
                .filter_map(|(value, writer)| match value {
                    SiteValue::Unknown(_) => None,
                    _ => writer,
                })
                .collect(),
            Err(_) => FxHashSet::default(),
        };
        let written = writers.contains(&span);
        self.shared
            .forwarded
            .writers
            .borrow_mut()
            .insert(slot, writers);
        written
    }

    /// Whether the props parameter `parameter` of the component `id` only forwards (see the
    /// module documentation). Linear in the parameter's uses ([`CheckCx::props_may_forward`]
    /// keeps the answer by component).
    fn forwards_only(&self, id: FnId, parameter: SymbolId) -> bool {
        self.renders_alone(id) && {
            let calls = self.calls();
            let scoping = &self.facts.scoping;
            let scope = scoping.symbol_scope_id(parameter);
            let flags = scoping.scope_flags(scope);
            let read = calls.uses(parameter).iter().all(|(_, used)| {
                solid_kernel::work::tick();
                matches!(
                    used.kind,
                    UseKind::Member { write: false } | UseKind::MemberEscape
                )
            });
            flags.is_function()
                && read
                && (flags.is_arrow() || !self.reads_arguments().contains(&scope))
        }
    }
}

impl Reads {
    fn find(program: &oxc_ast::ast::Program<'_>, scoping: &Scoping, calls: &Calls) -> Reads {
        let mut walk = Walk {
            scoping,
            calls,
            reads: Reads::default(),
        };
        walk.visit_program(program);
        walk.reads
    }
}

struct Walk<'s> {
    scoping: &'s Scoping,
    calls: &'s Calls,
    reads: Reads,
}

impl Walk<'_> {
    /// The component whose props parameter `expression` (parentheses aside) reads a static
    /// member of, with the parameter and the key.
    fn props_member(&self, expression: &Expression<'_>) -> Option<(FnId, CompactStr)> {
        let Expression::StaticMemberExpression(member) = expression.without_parentheses() else {
            return None;
        };
        if member.optional {
            return None;
        }
        let Expression::Identifier(object) = &member.object else {
            return None;
        };
        let symbol = self
            .scoping
            .get_reference(object.reference_id.get()?)
            .symbol_id()?;
        if self.calls.tracked(symbol) != Some(Tracked::Props) {
            return None;
        }
        let scope = self.scoping.symbol_scope_id(symbol);
        if !self.scoping.scope_flags(scope).is_function() {
            return None;
        }
        let id = self.calls.function(self.scoping.get_node_id(scope))?;
        Some((id, member.property.name.as_str().into()))
    }
}

impl<'a> Visit<'a> for Walk<'_> {
    /// The scaling gate's work counter (`solid_kernel::work`): one unit per node entered.
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_jsx_expression_container(&mut self, container: &JSXExpressionContainer<'a>) {
        if let Some((id, _)) = container
            .expression
            .as_expression()
            .and_then(|expression| self.props_member(expression))
        {
            *self.reads.plain.entry(id).or_default() += 1;
        }
        walk::walk_jsx_expression_container(self, container);
    }

    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        if let JSXElementName::Identifier(tag) = &element.opening_element.name {
            for item in &element.opening_element.attributes {
                solid_kernel::work::tick();
                let JSXAttributeItem::Attribute(attribute) = item else {
                    continue;
                };
                let Some(JSXAttributeValue::ExpressionContainer(container)) = &attribute.value
                else {
                    continue;
                };
                let Some(expression) = container.expression.as_expression() else {
                    continue;
                };
                let Some((id, key)) = self.props_member(expression) else {
                    continue;
                };
                let name: CompactStr = match &attribute.name {
                    JSXAttributeName::Identifier(name) => name.name.as_str().into(),
                    JSXAttributeName::NamespacedName(name) => {
                        format!("{}:{}", name.namespace.name, name.name.name).into()
                    }
                };
                self.reads
                    .forwards
                    .entry((id, key))
                    .or_default()
                    .push(Forward {
                        element: element.node_id(),
                        element_span: element.span,
                        tag: tag.name.as_str().into(),
                        name,
                        attribute: attribute.span,
                    });
            }
        }
        walk::walk_jsx_element(self, element);
    }
}
