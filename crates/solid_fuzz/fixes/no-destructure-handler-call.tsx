import { createSignal } from "solid-js";
const [closed, setClosed] = createSignal(false);
export { setClosed };
const make = (v) => () => console.log("open", String(v));
function Panel({ open }) {
  return (
    <div>
      <button onClick={() => setClosed(true)}>a</button>
      <i onClick={make(open)}>b</i>
      <u>{open ? "y" : "n"}</u>
    </div>
  );
}
export const App = () => <Panel open={!closed()} />;
