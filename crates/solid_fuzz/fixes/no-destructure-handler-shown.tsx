import { createSignal } from "solid-js";
const [mode, setMode] = createSignal("view");
export { setMode };
function Panel({ editing }) {
  const [shown, setShown] = createSignal("");
  return (
    <div>
      <button onClick={() => setMode("edit")}>edit</button>
      <i onClick={() => setShown(editing ? "editing" : "viewing")}>{shown()}</i>
    </div>
  );
}
export const App = () => <Panel editing={mode() === "edit"} />;
