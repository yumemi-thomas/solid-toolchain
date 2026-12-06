import { createSignal } from "solid-js";
const [closed, setClosed] = createSignal(false);
export { setClosed };
function Panel({ open }) {
  const label = <b>{open ? "true" : "false"}</b>;
  return (
    <div>
      <button onClick={() => setClosed(true)}>a</button>
      <i onClick={() => console.log(label.textContent)}>{label}</i>
    </div>
  );
}
export const App = () => <Panel open={!closed()} />;
