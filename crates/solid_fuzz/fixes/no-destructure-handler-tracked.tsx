import { createSignal } from "solid-js";
const [closed, setClosed] = createSignal(false);
export { setClosed };
function Panel({ open, label }) {
  const initial = String(open);
  return (
    <div title={open ? "open" : "closed"}>
      <button onClick={() => setClosed(true)}>a</button>
      <i onClick={() => console.log("initial", initial)}>{open ? "open" : "closed"}</i>
      {label}
    </div>
  );
}
export const App = () => <Panel open={!closed()} label={closed()} />;
