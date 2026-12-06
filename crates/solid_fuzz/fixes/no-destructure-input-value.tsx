import { createSignal } from "solid-js";
const [closed, setClosed] = createSignal(false);
export { setClosed };
function Panel({ open }: { open: boolean }) {
  return <div><button onClick={() => setClosed(true)}>update</button>
    <input value={open ? "true" : "false"} onInput={e => console.log("value", e.currentTarget.value)} />
  </div>;
}
export const App = () => <Panel open={!closed()} />;
