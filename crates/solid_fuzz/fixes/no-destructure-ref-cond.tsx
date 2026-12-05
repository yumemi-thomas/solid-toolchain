import { createSignal } from "solid-js";
const [on, setOn] = createSignal(false);
export { setOn };
const keep = (el) => console.log("ref", el.tagName);
function Panel({ r }) {
  return <p><i ref={r}>b</i><u>{r ? "y" : "n"}</u></p>;
}
export const App = () => <Panel r={on() ? keep : undefined} />;
