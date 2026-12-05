//! `solid/prefer-structured-class`: a class list built as a string on a native element
//! (eslint-plugin-solid's rule of the same name).
//!
//! Solid 2's `class` takes arrays and objects (`class={["btn", { active: active() }]}`) and then
//! toggles only the classes that change; a string built from parts that re-run is written again
//! whole on every change. The plugin's trigger is kept as the one syntactic question: a `class`
//! whose value is a template literal or a `+` concatenation holding a conditional, a logical
//! expression or a call, or `.join(…)`. Everything else is read from the facts, and the rule
//! reports only what they prove:
//!
//! - **The element writes it alone** (the writers, FACTS2 W: `Render::writers`, DOM mode): the
//!   attribute is the class's one planned writer and nothing else on the element may write it
//!   (`Sole::Yes`: no spread, no `ref` in any form, no repeated or other spelling, no refused
//!   `classList`/`attr:class`, not a custom element, not a universal renderer's prop), no
//!   class token is written apart, and its one write sends this expression to `class`.
//! - **In an effect** (the render facts' write path): the write is bound in the root's effect,
//!   `WritePath::Dom { effect: true }` or, without the host's other output options,
//!   `WritePath::Unknown { effect: Some(true) }`: the host knows its effect wrapper is on (a
//!   compile's `effectWrapper`, a project's `render.effectWrapper`), and no static marker
//!   precedes the value. Under `effectWrapper: false` the value is written once: silent. So is
//!   a compile for the server (`generate: "ssr"`): nothing runs again there.
//! - **It re-runs** (the evaluation fact, FACTS2 E: `CheckCx::reruns`): `Reruns::Yes`, a proven
//!   accessor's, memo's or store's read that runs whenever the expression does, of a source
//!   the module shows can change (a signal or store whose setter is used; a memo that reads
//!   one). A read through `untrack`, closed data (`const o = { on: true } as const`,
//!   `Object.freeze`, a stylesheet import under a host that attests its bundler), a parameter,
//!   a prop, an unproven call, a memo over constants, a signal nothing writes: not `Yes`,
//!   silent. A call of a derived accessor whose body makes such a read, whenever the call runs,
//!   is one too (`Slots::derived`, fact C7: a `const` arrow with no parameter whose body is an
//!   expression, used only by calls, called where it is initialized; #70 item 3).
//! - **The same parts, written as a class array, leave the same class tokens in the same
//!   order** (the printed text, FACTS2 P). The value is split into pieces: a template's quasis
//!   and parts; a `+` chain's operands from the first one known to be a string (the operands
//!   before it are one piece, added as numbers or not: `Values` folds them); a `.join`'s items,
//!   separated by its separator, which must be known, non-empty and HTML white space. The
//!   structured form is the array of those pieces (for a join, its receiver, `.filter(Boolean)`
//!   kept). Each piece's outcomes are its result leaves (`Values::leaves`), every one known
//!   (`Known`/`OneOf`): a leaf not known is declined, except where both forms print nothing
//!   whatever it is (a join's nullish leaf, a filtered join's falsy leaf, by its `Admits`). Two
//!   answers of the printed text decide, and the rule models no runtime itself:
//!   - `print::class_item`, per outcome: its token sequence, the same in the string and as an
//!     array's item on a fresh client and on the server, every token one an array's later
//!     writes handle as a string's (no Unicode space JavaScript would split on, no `undefined`,
//!     no name a plain object inherits such as `toString` or `constructor`, which an array
//!     never removes once added, no array index, which an array prints first, no repeat,
//!     which an array prints once);
//!   - `print::class_array`, over the pieces: after any sequence of writes the array leaves
//!     its current tokens in piece order. The client applies an array as a difference (kept
//!     names stay in place, new ones are appended), so this holds when one piece changes, the
//!     last that prints, with outcomes that share no token, after pieces that always print the
//!     same: `` `btn ${on() ? "on" : "off"}` ``, not `` `${on() ? "on" : "off"} btn` `` (the
//!     array leaves `btn off`), not `` `btn ${on() ? "on shared" : "shared"}` `` (`btn shared
//!     on`), not two parts that change. Where the element may hydrate (the host does not say
//!     `hydratable: false`), that piece has two outcomes at most: with three, a class only the
//!     server's value held stays after the array's later writes.
//! - **Whole class names**: no outcome of a piece starts with a name character where what is
//!   before it may end with one (a piece printing nothing is transparent): `` `btn-${x}` `` and
//!   `"un" + (c ? "defined" : "")` build one name, which no structured form avoids.
//! - **A list**: a class always there (`ClassArray::fixed`) before the piece that changes
//!   (`ClassArray::outcomes` above one): `["a", c ? "b" : ""]`, not a single class, nor only
//!   white space.
//!
//! What is the same is the sequence of class tokens: what `classList`, a class selector and
//! `[class~=…]` read. The white space around them is not (the string leaves `"btn "` where the
//! array leaves `"btn"`): a selector on the attribute's exact text (`[class="btn"]`,
//! `[class$=" "]`) or code comparing `className` sees the difference, in every report.
//!
//! Cost: one pass over the element's attributes; the trigger walks each `class` value once
//! (iteratively); the analysis runs for that value only, each piece's leaves once (the facts
//! keep their answers by node), each outcome's text once (bounded by 1 KiB);
//! the render facts are planned on first use, after a candidate passed the cheaper checks.
//!
//! No fix: the string form writes the whole attribute on every change and wipes classes code
//! outside the element adds (a library, another element's `ref`, an event handler of the
//! element's own calling `classList.add`, an effect: the writers do not see them), the array
//! form keeps them; no fact proves which one the page sees.

use oxc_ast::ast::*;
use oxc_span::GetSpan;
use solid_plan::effective::print::{class_array, class_item, html_space};
use solid_plan::effective::{Mode, Sink, Sole, WritePath, WriteValue};
use solid_semantic::host::OutputMode;
use solid_semantic::values::{Admits, Const, Value};

use crate::{Check, CheckCx, Visits};

pub struct PreferStructuredClass;

/// The longest text of one piece the rule reads, in bytes: a longer one is declined before it
/// is read, so the work per outcome is bounded whatever the constants hold (up to their 8 KiB),
/// and a module reading one long `const` from many class values costs as many short reads.
const MAX_PIECE_TEXT: usize = 1024;

const MESSAGE: &str = "Manually building class strings re-runs the whole expression on every change. In Solid 2.0, `class` accepts arrays and objects directly: `class={[base, { active: active() }]}`.";

/// The rule's registration (`build.rs` collects it): its presets' levels and options.
pub(crate) const RULE: crate::RuleMeta =
    crate::RuleMeta::new(&PreferStructuredClass, crate::Presets::v2(1, 2));

impl Check for PreferStructuredClass {
    fn rule(&self) -> &'static str {
        "solid/prefer-structured-class"
    }

    fn description(&self) -> &'static str {
        "A class list built as a string from parts that re-run: Solid 2's `class` takes arrays and objects"
    }

    fn visits(&self) -> Visits {
        Visits {
            jsx_whole_elements: true,
            ..Visits::default()
        }
    }

    fn jsx_whole_element(&self, cx: &mut CheckCx<'_, '_>, element: &JSXElement<'_>) {
        let opening = &element.opening_element;
        if !matches!(opening.name, JSXElementName::Identifier(_)) {
            return;
        }
        // The trigger, then the text and the evaluation (constants and call graph), before the
        // render facts: a check-only run plans a module only for a candidate that passed them.
        let mut candidates = Vec::new();
        for item in &opening.attributes {
            solid_kernel::work::tick();
            if let JSXAttributeItem::Attribute(attribute) = item
                && attribute.is_identifier("class")
                && let Some(JSXAttributeValue::ExpressionContainer(container)) = &attribute.value
                && let Some(expression) = container.expression.as_expression()
                && trigger(expression)
            {
                candidates.push(expression);
            }
        }
        // A repeated `class` is never the sole writer: the writers say so below; analysing only
        // when there is one candidate keeps this linear in the attributes.
        let [expression] = candidates.as_slice() else {
            return;
        };
        // A compile for the server runs nothing again; a hydrating client is the print
        // fact's to answer, unless the host says nothing hydrates.
        let config = cx.render_config();
        if config.generate.known() == Some(&OutputMode::Ssr) {
            return;
        }
        let hydrates = config.hydratable.known() != Some(&false);
        if cx.depth().is_err()
            || !structured(cx, expression, hydrates)
            || !reruns(cx, expression)
        {
            return;
        }
        let Some(render) = cx.render() else {
            return;
        };
        let node = element.node_id();
        let Some(writers) = render.writers(node, Mode::Dom) else {
            return;
        };
        let Sole::Yes(index) = writers.of(&Sink::Class).sole() else {
            return;
        };
        // A class token written apart (`classList`-style toggles) is another class writer.
        if writers
            .sinks()
            .any(|sink| matches!(sink, Sink::ClassToken(_)))
        {
            return;
        }
        let Some(effective) = render.effective(node, Mode::Dom) else {
            return;
        };
        let Some(attribute) = effective.attributes.get(index) else {
            return;
        };
        let [write] = attribute.writes.as_slice() else {
            return;
        };
        let ours = matches!(
            &write.value,
            WriteValue::Dynamic { source: Some(source), reactive: true, marked: false }
                if source.0 == expression.node_id()
        );
        // Bound in the root's effect: known only where the host knows its effect wrapper.
        let effect = matches!(
            write.path,
            WritePath::Dom { effect: true, .. } | WritePath::Unknown { effect: Some(true) }
        );
        if ours && effect && write.target == "class" {
            cx.report(expression.span(), MESSAGE, Vec::new());
        }
    }
}

/// Whether `expression` re-runs on a change it reads (the evaluation fact): a certain read
/// (`Reruns::Yes`, `Slots::certain`), or a derived accessor's call whose body makes one
/// (`Slots::derived`, fact C7: `const placeOnTop = () => rect().y > h; … placeOnTop()`).
fn reruns(cx: &CheckCx<'_, '_>, expression: &Expression<'_>) -> bool {
    let slots = cx.slots(expression);
    slots.certain.is_some() || slots.derived.is_some()
}

/// The plugin's trigger: a template or `+` holding a dynamic part, or a `.join(…)` call.
fn trigger(expression: &Expression<'_>) -> bool {
    match expression {
        Expression::TemplateLiteral(template) => template.expressions.iter().any(dynamic_part),
        Expression::BinaryExpression(binary) if binary.operator == BinaryOperator::Addition => {
            dynamic_part(expression)
        }
        Expression::CallExpression(call) => matches!(
            &call.callee,
            Expression::StaticMemberExpression(member) if member.property.name == "join"
        ),
        _ => false,
    }
}

/// The plugin's "dynamic part": a conditional, a logical expression, a call, or a `+` or
/// template holding one (through parentheses). Iterative: a long `+` chain is deep on the left.
fn dynamic_part(expression: &Expression<'_>) -> bool {
    let mut pending = vec![expression];
    while let Some(expression) = pending.pop() {
        solid_kernel::work::tick();
        match expression {
            Expression::ConditionalExpression(_)
            | Expression::LogicalExpression(_)
            | Expression::CallExpression(_) => return true,
            Expression::ParenthesizedExpression(inner) => pending.push(&inner.expression),
            Expression::BinaryExpression(binary) if binary.operator == BinaryOperator::Addition => {
                pending.push(&binary.right);
                pending.push(&binary.left);
            }
            Expression::TemplateLiteral(template) => pending.extend(template.expressions.iter()),
            _ => {}
        }
    }
    false
}

/// How a piece's value reaches the string: converted (a template's part, a `+` operand), or a
/// join's item (`join` prints `null` and `undefined` as nothing), filtered first
/// (`.filter(Boolean)` drops every falsy item, in both forms).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Context {
    Converted,
    Joined,
    Filtered,
}

impl Context {
    /// The leaves both forms print nothing for, whatever their value.
    fn dropped(self) -> Admits {
        match self {
            Context::Converted => Admits::ALL.without(Admits::ALL),
            Context::Joined => Admits::NULLISH,
            Context::Filtered => Admits::FALSY,
        }
    }

    /// Whether both forms print nothing for `value`.
    fn drops(self, value: &Const) -> bool {
        match self {
            Context::Converted => false,
            Context::Joined => value.nullish(),
            Context::Filtered => !value.truthy(),
        }
    }
}

/// One piece of the class string: what it may print, and how.
#[derive(Default)]
struct Piece {
    /// The texts the string form prints for it (an empty one: nothing).
    texts: Vec<String>,
    /// Each text's class tokens, in order (`print::class_item`).
    outcomes: Vec<Vec<String>>,
}

impl Piece {
    /// A piece the string form prints only as white space (a join's separator, a hole): no
    /// class of the array form.
    fn separator(text: &str) -> Piece {
        Piece {
            texts: vec![text.to_owned()],
            outcomes: vec![Vec::new()],
        }
    }

    /// The piece that prints `value` converted to a string, when the class array's item
    /// prints the same tokens (`print::class_item`).
    fn add(&mut self, value: &Const) -> Option<()> {
        if value
            .as_str()
            .is_some_and(|text| text.len() > MAX_PIECE_TEXT)
        {
            return None;
        }
        self.outcomes.push(class_item(value)?);
        self.texts.push(value.to_js_string());
        Some(())
    }

    /// An outcome both forms print nothing for.
    fn nothing(&mut self) {
        self.texts.push(String::new());
        self.outcomes.push(Vec::new());
    }

    /// The piece `expression` (its result leaves, in `context`), when every outcome has an
    /// array form that prints the same classes; `None` otherwise.
    fn of(cx: &CheckCx<'_, '_>, expression: &Expression<'_>, context: Context) -> Option<Piece> {
        let mut piece = Piece::default();
        for leaf in cx.values().leaves(&cx.facts.scoping, expression) {
            solid_kernel::work::tick();
            match leaf.value.candidates() {
                Some(candidates) => {
                    for value in candidates {
                        solid_kernel::work::tick();
                        if context.drops(value) && !matches!(value, Const::Array(_)) {
                            piece.nothing();
                        } else {
                            piece.add(value)?;
                        }
                    }
                }
                // Not known: only where both forms print nothing whatever it is.
                None if !context.dropped().is_empty()
                    && context.dropped().contains(leaf.admits) =>
                {
                    piece.nothing();
                }
                None => return None,
            }
        }
        (!piece.texts.is_empty()).then_some(piece)
    }
}

/// Whether `expression` builds a class list by hand that the same parts, written as a class
/// array, render the same (see the module documentation).
fn structured(cx: &CheckCx<'_, '_>, expression: &Expression<'_>, hydrates: bool) -> bool {
    let Some(pieces) = pieces(cx, expression) else {
        return false;
    };
    whole_names(&pieces) && listed(&pieces, hydrates)
}

/// The pieces of `expression` (see the module documentation); `None` when one has no array
/// form of the same classes, or the expression is no form the rule reads.
fn pieces(cx: &CheckCx<'_, '_>, expression: &Expression<'_>) -> Option<Vec<Piece>> {
    let mut pieces = Vec::new();
    match expression {
        Expression::TemplateLiteral(template) => {
            for (index, quasi) in template.quasis.iter().enumerate() {
                let text = quasi.value.cooked.as_ref()?.as_str()?;
                let mut piece = Piece::default();
                piece.add(&Const::String(text.into()))?;
                pieces.push(piece);
                if let Some(part) = template.expressions.get(index) {
                    pieces.push(Piece::of(cx, part, Context::Converted)?);
                }
            }
        }
        Expression::BinaryExpression(_) => {
            // The operands left to right, along the left spine (iterative), with the spine node
            // ending at each (`spine[k]`: the operands `0..=k + 1`).
            let mut operands = Vec::new();
            let mut spine = Vec::new();
            let mut node = expression;
            while let Expression::BinaryExpression(binary) = crate::rules::unwrap_ts(node)
                && binary.operator == BinaryOperator::Addition
            {
                solid_kernel::work::tick();
                spine.push(crate::rules::unwrap_ts(node));
                operands.push(&binary.right);
                node = &binary.left;
            }
            operands.push(node);
            operands.reverse();
            spine.reverse();
            // String concatenation from the first operand known to be a string; the operands
            // before it are one piece (`1 + n + " btn"`), whatever they add up to.
            let first = operands.iter().position(|operand| {
                cx.value(operand)
                    .candidates()
                    .is_some_and(|values| values.iter().all(|v| matches!(v, Const::String(_))))
            })?;
            let prefix = match first {
                0 => None,
                1 => Some(operands[0]),
                _ => Some(spine[first - 2]),
            };
            if let Some(prefix) = prefix {
                pieces.push(Piece::of(cx, prefix, Context::Converted)?);
            }
            for operand in &operands[first..] {
                pieces.push(Piece::of(cx, operand, Context::Converted)?);
            }
        }
        Expression::CallExpression(call) => {
            let Expression::StaticMemberExpression(member) = &call.callee else {
                return None;
            };
            if member.optional || call.optional {
                return None;
            }
            // The separator: known, not empty, HTML white space only (`.join()` prints commas).
            let [separator] = call.arguments.as_slice() else {
                return None;
            };
            let Value::Known(Const::String(separator)) = cx.value(separator.as_expression()?)
            else {
                return None;
            };
            if separator.is_empty()
                || separator.len() > MAX_PIECE_TEXT
                || !separator.chars().all(html_space)
            {
                return None;
            }
            return joined(cx, &member.object, &separator);
        }
        _ => return None,
    }
    Some(pieces)
}

/// The pieces of `receiver.join(separator)`: an array literal, through `.filter(Boolean)` of
/// the global `Boolean` (written as calls in place, no spread).
fn joined(cx: &CheckCx<'_, '_>, receiver: &Expression<'_>, separator: &str) -> Option<Vec<Piece>> {
    let mut receiver = crate::rules::unwrap_ts(receiver);
    let mut context = Context::Joined;
    while let Expression::CallExpression(call) = receiver {
        let Expression::StaticMemberExpression(member) = &call.callee else {
            return None;
        };
        let [Argument::Identifier(boolean)] = call.arguments.as_slice() else {
            return None;
        };
        let global = boolean.reference_id.get().is_some_and(|reference| {
            cx.facts
                .scoping
                .get_reference(reference)
                .symbol_id()
                .is_none()
        });
        if member.property.name != "filter"
            || member.optional
            || call.optional
            || boolean.name != "Boolean"
            || !global
        {
            return None;
        }
        context = Context::Filtered;
        receiver = crate::rules::unwrap_ts(&member.object);
    }
    let Expression::ArrayExpression(array) = receiver else {
        return None;
    };
    let mut pieces = Vec::with_capacity(array.elements.len() * 2);
    for (index, element) in array.elements.iter().enumerate() {
        solid_kernel::work::tick();
        if index > 0 {
            pieces.push(Piece::separator(separator));
        }
        match element {
            ArrayExpressionElement::SpreadElement(_) => return None,
            // A hole prints nothing, and the array form skips it.
            ArrayExpressionElement::Elision(_) => pieces.push(Piece::separator("")),
            element => pieces.push(Piece::of(cx, element.as_expression()?, context)?),
        }
    }
    Some(pieces)
}

/// Whether no outcome of a piece glues a name to what is before it: where the string may end
/// in a name character so far, the next text that prints something starts with HTML white
/// space. A piece printing nothing passes what is before it on. One pass.
fn whole_names(pieces: &[Piece]) -> bool {
    let mut open = false;
    for piece in pieces {
        let mut next = false;
        for text in &piece.texts {
            solid_kernel::work::tick();
            let (Some(first), Some(last)) = (text.chars().next(), text.chars().next_back()) else {
                next |= open;
                continue;
            };
            if open && !html_space(first) {
                return false;
            }
            next |= !html_space(last);
        }
        open = next;
    }
    true
}

/// Whether the pieces are a list the class array prints in the same order after every write
/// (`print::class_array`): a class always there, before the one piece that changes.
fn listed(pieces: &[Piece], hydrates: bool) -> bool {
    class_array(
        pieces.iter().map(|piece| piece.outcomes.as_slice()),
        hydrates,
    )
    .is_some_and(|array| array.fixed > 0 && array.outcomes > 1)
}
