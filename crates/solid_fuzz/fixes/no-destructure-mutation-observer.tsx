import { createSignal } from "solid-js";
const [closed, setClosed] = createSignal(false);
export { setClosed };
let seen = 0;
const observer = new MutationObserver(() => { seen++; });
function Panel({ open }) {
  return <div>
    <button onClick={() => { observer.observe(document.body, { attributes: true, subtree: true }); setClosed(true); }}>a</button>
    <i title={open ? "true" : "false"}>b</i>
    <button onClick={() => console.log("records", observer.takeRecords().length)}>c</button>
  </div>;
}
export const App = () => <Panel open={!closed()} />;
