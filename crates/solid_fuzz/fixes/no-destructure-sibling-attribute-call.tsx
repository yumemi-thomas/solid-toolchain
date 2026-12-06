import { createSignal } from "solid-js";
const [closed, setClosed] = createSignal(false);
export { setClosed };
let count = 0; function make() { return String(++count); }
function Panel({ open }: { open: boolean }) {
  return <div><button onClick={() => setClosed(true)}>update</button>
    <i title={open ? "true" : "false"} data-other={make()}>value</i>
    <button onClick={() => console.log("sibling calls", count)}>read</button>
  </div>;
}
export const App = () => <Panel open={!closed()} />;
