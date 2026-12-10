import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "@fontsource/noto-sans/400.css";
import "@fontsource/noto-sans/700.css";
import "@fontsource/anton/400.css";
import "@fontsource/bangers/400.css";
import "@fontsource/comic-neue/700.css";
import "./styles/app.css";
import { App } from "./App";

// No right-click "Inspect"/"Reload" menu in the packaged app.
if (!import.meta.env.DEV) window.addEventListener("contextmenu", (e) => e.preventDefault());

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
