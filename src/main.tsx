// In a plain browser during development, fake the app's backend (see devmock.ts).
if (import.meta.env.DEV && !("__TAURI_INTERNALS__" in window)) {
  (await import("./devmock")).installDevMock();
}
import { createRoot } from "react-dom/client";
import "@xterm/xterm/css/xterm.css";
import "./styles.css";
import App from "./App";
import { Panel } from "./Panel";
import { QuickPrompt } from "./quickPrompt";
import { Guard } from "./Guard";
import "./modern.css";
import "./skins.css";
import "./studio.css";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { applyPrefs, loadPrefs } from "./prefs";
import { applyContrast, installErrorCapture, labelIconButtons } from "./prUi";

applyPrefs(loadPrefs());
applyContrast();
installErrorCapture();
labelIconButtons();

const label = getCurrentWebviewWindow().label;
const isPanel = label === "panel";
if (isPanel) document.documentElement.classList.add("is-panel");
if (label === "quick") document.documentElement.classList.add("is-quick");
createRoot(document.getElementById("root")!).render(<Guard name="Corral">{label === "quick" ? <QuickPrompt /> : isPanel ? <Panel /> : <App />}</Guard>);
