import { createSignal } from "solid-js";
const NONE = { value: "-" };
const [box, setBox] = createSignal(null);
export { setBox };
function Panel({ inbox }) {
  return (
    <div>
      <button onClick={() => setBox({ value: "n" })}>a</button>
      <i onClick={() => console.log("v", inbox.value)}>b</i>
    </div>
  );
}
export const App = () => <Panel inbox={box() ?? NONE} />;
