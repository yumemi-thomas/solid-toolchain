import { createSignal } from "solid-js";
const [closed, setClosed] = createSignal(false);
export { setClosed };
function Panel({ open }) {
  return (
    <div>
      <button onClick={() => setClosed(true)}>a</button>
      <i onClick={() => console.log("open", String(open))}>b</i>
    </div>
  );
}
export const App = () => <Panel open={!closed()} />;
