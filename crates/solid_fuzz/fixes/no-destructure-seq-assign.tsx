import { createSignal } from "solid-js";
const [closed, setClosed] = createSignal(false);
export { setClosed };
function Panel({ open }) {
  let saved;
  return (
    <div>
      <button onClick={() => setClosed(true)}>a</button>
      <i title={(saved = open, "x")} onClick={() => console.log(String(saved))}>b</i>
    </div>
  );
}
export const App = () => <Panel open={!closed()} />;
