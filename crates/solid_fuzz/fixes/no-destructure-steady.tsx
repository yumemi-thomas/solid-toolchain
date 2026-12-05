import { createSignal } from "solid-js";
const NONE = { value: "-" };
const [closed, setClosed] = createSignal(false);
const [mode, setMode] = createSignal("edit");
const [box, setBox] = createSignal({ value: "v" });
export { setClosed, setMode, setBox };
function Panel({ open, active, tone, inbox }) {
  const initial = inbox;
  return (
    <p class={tone}>
      {String(open)}|{String(active)}|{tone}|{inbox.value}|{String(inbox === initial)}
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
