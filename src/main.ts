// Fonts are bundled (the app works offline): Be Vietnam Pro for UI text,
// Chakra Petch for the BIZZTALK brand and big numbers.
import "@fontsource/be-vietnam-pro/400.css";
import "@fontsource/be-vietnam-pro/500.css";
import "@fontsource/be-vietnam-pro/600.css";
import "@fontsource/be-vietnam-pro/700.css";
import "@fontsource/chakra-petch/600.css";
import "@fontsource/chakra-petch/700.css";
import "./app.css";
import { mount } from "svelte";
import { startDiag } from "./lib/diag";

startDiag();
import App from "./App.svelte";

const target = document.getElementById("app");
if (!target) {
  throw new Error("Mount target #app not found");
}

const app = mount(App, { target });

export default app;
