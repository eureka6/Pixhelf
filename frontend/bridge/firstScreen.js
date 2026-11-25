// Paint cached photos while the interactive gallery downloads. Geometry comes
// from the server layout; React takes over when the gallery is ready.
(async () => {
  if (location.pathname !== '/' || location.search || document.documentElement.dataset.pixhelfInteractive) return;
  const read = id => { try { return JSON.parse(document.getElementById(id)?.textContent || 'null'); } catch { return null; } };
  const data = read('pixhelf-bootstrap'), auth = read('pixhelf-auth');
  if (!data?.images?.items?.length || data.summary.initializing || !auth || auth.setupRequired || auth.enabled && !auth.authenticated && !auth.guest) return;
  let resume;
  try { resume = JSON.parse(sessionStorage.getItem(`pixhelf:gallery-position:v1:${auth.guest ? 'guest' : auth.username || 'local'}`) || 'null'); } catch {}
  const historyEntry = history.state?.__pixhelfGallery;
  const filtersChanged = value => value && Object.entries(value).some(([key, value]) => value && value !== (key === 'sort' ? 'timeline' : 'all'));
  if (resume && (resume.offset || resume.anchor || resume.search || filtersChanged(resume.filters)) || historyEntry && (historyEntry.position && (historyEntry.position.offset || historyEntry.scrollY > 1) || historyEntry.source || historyEntry.search || historyEntry.viewerId || historyEntry.location?.section !== 'library' || filtersChanged(historyEntry.filters))) return;

  const host = document.createElement('div'); host.id = 'pixhelf-first-screen'; host.className = 'app-shell';
  const main = document.createElement('main'); main.className = 'content'; main.dataset.timeline = 'true'; main.dataset.timelineScrollbar = String(data.summary.total > 1);
  const gallery = document.createElement('div'); gallery.className = 'first-screen-gallery';
  main.append(gallery); host.append(main); document.body.append(host);
  const controller = new AbortController(); let observer, resize, dialog;
  const finish = () => { controller.abort(); observer?.disconnect(); resize?.disconnect(); document.removeEventListener('pixhelf:interactive', finish); if (dialog?.open) dialog.close(); dialog?.remove(); host.remove(); };
  document.addEventListener('pixhelf:interactive', finish, {once:true});
  const show = item => {
    if (!dialog) {
      dialog = document.createElement('dialog'); dialog.className = 'first-screen-viewer';
      const close = document.createElement('button'); close.type = 'button'; close.textContent = '关闭'; close.setAttribute('aria-label', '关闭查看器');
      close.onclick = () => dialog.close(); dialog.append(close, document.createElement('img'));
      dialog.addEventListener('close', () => host.removeAttribute('data-open-image'));
      document.body.append(dialog);
    }
    host.dataset.openImage = item.id;
    const photo = dialog.querySelector('img'); photo.src = `/api/images/${encodeURIComponent(item.id)}/thumbnail`; photo.alt = item.name;
    dialog.showModal();
  };
  let generation = 0, lastWidth = 0;
  const render = async () => { try {
    const current = ++generation, width = gallery.getBoundingClientRect().width;
    lastWidth = width;
    const gap = parseFloat(getComputedStyle(gallery).getPropertyValue('--gallery-gap')) || 4;
    const response = await fetch(`/api/gallery/first-screen?width=${width}&gap=${gap}&revision=${encodeURIComponent(data.summary.revision)}`, {signal:controller.signal, cache:'no-store'});
    if (!response.ok) { if (current === generation) finish(); return; }
    const layout = await response.json();
    if (current !== generation) return;
    if (document.documentElement.dataset.pixhelfInteractive) { finish(); return; }
    observer?.disconnect(); gallery.replaceChildren();
    gallery.dataset.layoutWidth = String(width);
    gallery.style.height = `${layout.height}px`;
    const date = (value, month) => {
      if (value === 'unknown') return '日期未知';
      const [year, m, d] = value.split('-').map(Number);
      if (month) return `${year}年${m}月`;
      const today = new Date(), yesterday = new Date(); yesterday.setDate(today.getDate()-1);
      const matches = date => date.getFullYear()===year && date.getMonth()+1===m && date.getDate()===d;
      return matches(today) ? '今天' : matches(yesterday) ? '昨天' : `${m}月${d}日${['周日','周一','周二','周三','周四','周五','周六'][new Date(Date.UTC(year,m-1,d)).getUTCDay()]}`;
    };
    for (const [rows, month] of [[layout.months,true],[layout.days,false]]) for (const row of rows) {
      const heading = document.createElement(month ? 'h2' : 'div'); heading.className = month ? 'timeline-month-header' : 'timeline-day-header'; heading.style.cssText = row.style;
      const text = document.createElement(month ? 'time' : 'h3'); text.textContent = date(row.date, month); heading.append(text); gallery.append(heading);
    }
    observer = new IntersectionObserver(entries => {
      for (const entry of entries) if (entry.isIntersecting) {
        const photo = entry.target.querySelector('img'); photo.src = photo.dataset.src; observer.unobserve(entry.target);
      }
    });
    for (const item of layout.items) {
      const card = document.createElement('button'); card.type = 'button'; card.className = 'first-screen-card'; card.style.cssText = item.style; card.dataset.imageId = item.id; card.setAttribute('aria-label', item.name); card.onclick = () => show(item);
      const photo = document.createElement('img'); photo.dataset.src = `/api/images/${encodeURIComponent(item.id)}/thumbnail`; photo.alt = item.name; photo.width = item.width; photo.height = item.height; photo.decoding = 'async'; photo.fetchPriority = 'high';
      card.append(photo); gallery.append(card); observer.observe(card);
    }
  } catch { if (!controller.signal.aborted) finish(); } };
  resize = new ResizeObserver(() => { if (Math.abs(gallery.getBoundingClientRect().width-lastWidth) > .5) void render(); });
  resize.observe(gallery);
  await render();
})();
