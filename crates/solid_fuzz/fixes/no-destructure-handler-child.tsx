import { createSignal } from "solid-js";
const [closed, setClosed] = createSignal(false);
export { setClosed };
function Logger(props) {
  return <i onClick={() => console.log("open", String(props.value))}>b</i>;
}
function Panel({ open }) {
  return (
    <div>
      <button onClick={() => setClosed(true)}>a</button>
      <Logger value={open} />
    </div>
  );
}
export const App = () => <Panel open={!closed()} />;
