import { createSignal } from "solid-js";
const [closed, setClosed] = createSignal(false);
export { setClosed };
let score = 0;
function attach(el) {
  const set = el.setAttribute.bind(el);
  const setNS = el.setAttributeNS.bind(el);
  const changed = (name, value) => { if (name === "data-state") score += value === "false" ? 1 : -1; };
  el.setAttribute = (name, value) => { changed(name, value); return set(name, value); };
  el.setAttributeNS = (ns, name, value) => { changed(name, value); return setNS(ns, name, value); };
}
function Panel({ open }) {
  return <div>
    <button onClick={() => setClosed(true)}>update</button>
    <i ref={attach} data-state={open ? "true" : "false"} />
    <button onClick={() => console.log("setter score", score)}>read state</button>
  </div>;
}
export const App = () => <Panel open={!closed()} />;
