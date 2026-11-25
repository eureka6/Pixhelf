import { useLayoutEffect } from "react";
import App from "./App";
import { ManagementProvider } from "./management";
export function GalleryApp() {
  useLayoutEffect(() => { document.documentElement.dataset.pixhelfInteractive = "true"; document.dispatchEvent(new Event("pixhelf:interactive")); }, []);
  return <ManagementProvider><App /></ManagementProvider>;
}
