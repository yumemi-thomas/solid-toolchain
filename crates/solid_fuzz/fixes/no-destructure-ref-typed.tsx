import { createSignal } from "solid-js";
const [tracking, setTracking] = createSignal(false);
export { setTracking };
const track = (el: HTMLElement) => console.log("ref", el.tagName);
function Panel({ r }: { r?: (el: HTMLElement) => void }) {
  return <p><i ref={r}>b</i><u>{r ? "y" : "n"}</u></p>;
}
export const App = () => <Panel r={tracking() ? track : undefined} />;
