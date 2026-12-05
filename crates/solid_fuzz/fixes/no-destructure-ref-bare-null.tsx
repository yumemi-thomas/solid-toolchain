import { createSignal } from "solid-js";
const [el, setEl] = createSignal(null);
export { setEl };
function Panel({ r }) {
  return <p><i ref={r}>b</i><u>{r ? "y" : "n"}</u></p>;
}
export const App = () => <Panel r={el()} />;
