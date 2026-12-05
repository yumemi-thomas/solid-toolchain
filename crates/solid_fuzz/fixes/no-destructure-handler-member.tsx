import { createSignal } from "solid-js";
const [box, setBox] = createSignal("a");
export { setBox };
function Panel(props) {
  const { value } = props.inbox;
  return (
    <div>
      <button onClick={() => setBox("b")}>a</button>
      <i onClick={() => console.log("v", value)}>{value}</i>
    </div>
  );
}
export const App = () => <Panel inbox={{ value: box() === "a" ? "x" : "y" }} />;
