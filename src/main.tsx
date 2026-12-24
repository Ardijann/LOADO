import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { restoreTheme } from "./hooks/useSettings";
import "./index.css";

restoreTheme();

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>,
);
