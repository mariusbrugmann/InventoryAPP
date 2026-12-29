import { render } from "preact";
import { App } from "./app";
import { start } from "./state/app";
import { listenForScanner } from "./state/scans";
import "./theme/tokens.css";
import "./styles/base.css";
import "./styles/objects.css";
import "./styles/views.css";

listenForScanner();
start();
render(<App />, document.getElementById("app") as HTMLElement);
