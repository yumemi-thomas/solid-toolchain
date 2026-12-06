import { createSignal } from "solid-js";
const [closed, setClosed] = createSignal(false);
export { setClosed };
function Panel({ open }) {
  return (
    <div>
      <button onClick={() => setClosed(true)}>a</button>
      <i title={open ? "true" : "false"} onClick={(e) => console.log("t", e.currentTarget.title)}>b</i>
    </div>
  );
}
export const App = () => <Panel open={!closed()} />;
