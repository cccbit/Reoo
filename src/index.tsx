import { render } from "solid-js/web";
import "./styles/tokens.css";
import "./styles/app.css";
import App from "./App";

const root = document.getElementById("root");

function showFatalError(err: unknown) {
  if (!root || root.childElementCount > 0) return;
  const msg = err instanceof Error ? `${err.name}: ${err.message}` : String(err);
  root.innerHTML = `<div style="padding:24px;font-family:monospace;font-size:13px;color:#fda4af;background:#0e1015;height:100%;box-sizing:border-box;">Reoo startup error:<br/><pre style="white-space:pre-wrap;margin-top:8px;color:#dfe3ec;">${msg.replace(/</g, "&lt;")}</pre></div>`;
}

window.addEventListener("error", (ev) => showFatalError(ev.error ?? ev.message));
window.addEventListener("unhandledrejection", (ev) => showFatalError(ev.reason));

try {
  if (root) {
    render(() => <App />, root);
  }
} catch (err) {
  showFatalError(err);
}
