import { createSignal } from "solid-js";
const [pick, setPick] = createSignal(null);
export { setPick };
function Panel({ onPick }) {
  return (
    <div>
      <button onClick={() => setPick(() => () => console.log("picked"))}>a</button>
      <i onClick={onPick}>{onPick ? "set" : "none"}</i>
    </div>
  );
}
export const App = () => <Panel onPick={pick()} />;
