import { createSignal } from "solid-js";
const [closed, setClosed] = createSignal(false);
export { setClosed };
let score = 0;
const tag = "review-counter-c1";
if (!window.customElements.get(tag)) {
  window.customElements.define(tag, class extends window.HTMLElement {
    static observedAttributes = ["data-state"];
    attributeChangedCallback(_name, _prev, next) { this.reviewUpdate?.(next); }
  });
}
function attach(el) {
  el.reviewUpdate = (next) => { score = next === "false" ? 1 : 0; };
  // solid_equiv uses an inert document with no custom-element registry.
  if (!(el instanceof window.customElements.get(tag))) {
    const parent = el.parentNode;
    const next = el.nextSibling;
    window.document.adoptNode(el);
    window.customElements.upgrade(el);
    if (parent) parent.insertBefore(el, next);
  }
}
function Panel({ open }) {
  return <div>
    <button onClick={() => setClosed(true)}>update</button>
    <review-counter-c1 ref={attach} data-state={open ? "true" : "false"} />
    <button onClick={() => console.log("callback score", score)}>read state</button>
  </div>;
}
export const App = () => <Panel open={!closed()} />;
