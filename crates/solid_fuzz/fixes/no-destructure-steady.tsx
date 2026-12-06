import { createSignal } from "solid-js";
const NONE = { value: "-" };
const [closed, setClosed] = createSignal(false);
const [mode, setMode] = createSignal("edit");
const [box, setBox] = createSignal({ value: "v" });
export { setClosed, setMode, setBox };
function Panel({ open, active, tone, inbox }) {
  return (
    <p class={tone}>
      {open ? "open" : "closed"}|{active ? "active" : "idle"}|{tone}|{inbox === NONE ? "none" : "box"}
    </p>
  );
}
export const App = () => (
  <Panel
    open={!closed()}
    active={mode() === "edit"}
    tone={closed() ? "a" : "b"}
    inbox={box() ?? NONE}
  />
);
