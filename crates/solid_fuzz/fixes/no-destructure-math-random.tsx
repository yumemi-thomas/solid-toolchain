import { createSignal } from "solid-js";
const [closed, setClosed] = createSignal(false);
export { setClosed };
function Panel({ open }: { open: boolean }) {
  return <div><button onClick={() => setClosed(true)}>update</button>
    <i title={String(Math.max(Number(open), Math.random()))}>value</i>
    <button onClick={() => console.log("random", Math.random())}>read</button>
  </div>;
}
export const App = () => <Panel open={!closed()} />;
