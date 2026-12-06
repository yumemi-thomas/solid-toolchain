import { createSignal } from "solid-js";
const [closed, setClosed] = createSignal(false);
export { setClosed };
let count = 0; const operand = { valueOf() { count++; return 0; } };
function Panel({ open }: { open: boolean }) {
  return <div><button onClick={() => setClosed(true)}>update</button>
    <i title={String(Math.max(Number(open), Number(operand)))}>value</i>
    <button onClick={() => console.log("coercions", count)}>read</button>
  </div>;
}
export const App = () => <Panel open={!closed()} />;
