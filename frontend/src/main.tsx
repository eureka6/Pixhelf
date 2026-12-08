import { createRoot } from "react-dom/client";
import { authentication, initializeAuthentication, watchAuthentication } from "./auth";
import { AuthPage } from "./AuthPage";
import { GalleryEntry } from "./GalleryEntry";
import "./base.css";
import "./auth.css";
import "./styles.css";
import "./timeline.css";
import "./photoCardActions.css";
import "./selection.css";
import "./directories.css";
import "./PhotoInformation.css";
import "./settings.css";
import "./search.css";
import "./imageSearch.css";
import "./video.css";
import "./mobileOverlays.css";
import "./albums.css";
import "./mobileNavigation.css";
import "./sidebar.css";

const element = document.getElementById("root");
if (!element) throw new Error("Missing #root application container");
const root = createRoot(element);
async function start() {
  try {
    await initializeAuthentication();
    watchAuthentication();
    const showAuth = authentication.setupRequired || location.pathname === "/login" || location.pathname === "/setup"
      || (authentication.enabled && !authentication.authenticated && !authentication.guest);
    root.render(showAuth ? <AuthPage setup={authentication.setupRequired} /> : <GalleryEntry />);
  } catch {
    root.render(<main className="startup-page"><div role="alert"><h1>暂时无法连接服务器</h1>
      <p>请确认后端已启动，然后重试。</p><button type="button" onClick={() => void start()}>重试</button></div></main>);
  }
}
void start();
