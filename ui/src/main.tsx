import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import "./style.css";

const root = document.getElementById("root");
if (!root) throw new Error("index.html has no #root element");
// In development, StrictMode runs every effect twice to expose missing cleanup,
// so the page connects twice and drops the first connection.
createRoot(root).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
