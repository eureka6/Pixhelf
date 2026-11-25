// Only served by external-frontend test builds. No production reload client.
(() => {
  const script = document.currentScript;
  let applied = { app: script.dataset.app, css: script.dataset.css };
  let latest = applied;
  let stream;
  let updating = false;
  let reloading = false;

  function apply() {
    if (reloading) return;
    if (latest.app !== applied.app) {
      reloading = true;
      location.reload();
      return;
    }
    if (updating || latest.css === applied.css) return;
    const previous = document.querySelector("link[data-pixhelf-style]");
    if (!previous) return;
    const next = previous.cloneNode();
    const revision = latest;
    next.href = `/assets/${revision.app}/app.css?v=${revision.css}`;
    updating = true;
    next.onload = () => {
      previous.remove();
      applied = revision;
      updating = false;
      apply();
    };
    next.onerror = () => {
      next.remove();
      updating = false;
      setTimeout(apply, 1000);
    };
    previous.after(next);
  }

  function connect() {
    if (stream || document.hidden) return;
    stream = new EventSource("/_pixhelf/dev/events");
    stream.addEventListener("change", event => {
      latest = JSON.parse(event.data);
      apply();
    });
  }

  function disconnect() {
    stream?.close();
    stream = undefined;
  }

  document.addEventListener("visibilitychange", () => document.hidden ? disconnect() : connect());
  window.addEventListener("pagehide", disconnect);
  window.addEventListener("pageshow", connect);
  connect();
})();
