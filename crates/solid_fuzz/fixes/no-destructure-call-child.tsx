import { createSignal } from "solid-js";
const Child = (p) => <b onClick={() => console.log(String(p.x))}>c</b>;
const [closed, setClosed] = createSignal(false);
export { setClosed };
function Panel({ open }) {
  return (
    <div>
      <button onClick={() => setClosed(true)}>a</button>
      {Child({ x: open })}
    </div>
  );
}
export const App = () => <Panel open={!closed()} />;
