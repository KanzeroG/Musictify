import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { startCloudEvents } from "./stores/cloud";
import { startLibraryEvents } from "./stores/library";
import { startPlayerEvents } from "./stores/player";
import { loadUiSettings } from "./stores/ui";
import "./styles/index.css";

async function boot() {
  // Load preferences first so the first paint uses the saved layout and accent colour.
  await loadUiSettings();
  createRoot(document.getElementById("root")!).render(
    <StrictMode>
      <App />
    </StrictMode>,
  );
  await Promise.all([startLibraryEvents(), startPlayerEvents(), startCloudEvents()]);
}

boot();
