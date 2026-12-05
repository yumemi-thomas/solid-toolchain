import { createSignal } from "solid-js";
const [on, setOn] = createSignal(false);
export { setOn };
const keep = (el) => console.log("ref", el.tagName);
function Panel({ r, n }) {
  return <p><i {...{ ref: r }}>b</i><u>{n ? "y" : "n"}</u></p>;
}
export const App = () => <Panel r={keep} n={on()} />;
