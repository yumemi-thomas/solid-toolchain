import { createSignal } from "solid-js";
const [closed, setClosed] = createSignal(false);
export { setClosed };
function Panel({ open }) {
  return <button onClick={() => { setClosed(true); console.log("open", String(open)); }}>{String(open)}</button>;
}
export const App = () => <Panel open={!closed()} />;
