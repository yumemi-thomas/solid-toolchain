import { createSignal } from "solid-js";
const [box, setBox] = createSignal({ text: "v" });
export { setBox };
function Mailbox(props) {
  const { value, open } = props.inbox;
  return <p>{value.text}|{String(open)}</p>;
}
export const App = () => <Mailbox inbox={{ value: box(), open: !box(), n: 1 }} />;
