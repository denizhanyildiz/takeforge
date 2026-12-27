/**
 * UI entry point: mounts the React app into #root. Styling is Tailwind v4 with the shadcn/PanelUI
 * tokens in app.css (ADR-0009); nothing here talks to the network.
 */
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import { loadLanguage } from "./i18n";
import "./app.css";

const root = document.getElementById("root");
if (!root) throw new Error("#root element missing from index.html");

const start = () =>
  createRoot(root).render(
    <StrictMode>
      <App />
    </StrictMode>,
  );
// A language that cannot be loaded leaves the app in English.
void loadLanguage().then(start, start);
