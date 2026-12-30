/* Fastc docs: theme, navigation, version switcher, search, copy buttons and
 * the "on this page" highlight. No dependencies and no network requests
 * beyond this site's own files (search-index.js and ../versions.json). */
(() => {
  const doc = document.documentElement;
  const ROOT = doc.dataset.root || './';
  const VERSION = doc.dataset.version;
  const $ = (s, el = document) => el.querySelector(s);
  const $$ = (s, el = document) => [...el.querySelectorAll(s)];

  /* ---------- Theme: system, light, dark ---------- */
  const themeBtn = $('.theme-btn');
  const modes = ['auto', 'light', 'dark'];
  const label = {auto: 'Theme: follows the system. Switch to light', light: 'Theme: light. Switch to dark', dark: 'Theme: dark. Switch to follow the system'};
  const getMode = () => { try { return localStorage.getItem('fastc-theme') || 'auto'; } catch { return 'auto'; } };
  const setMode = m => {
    if (m === 'auto') delete doc.dataset.theme; else doc.dataset.theme = m;
    try { m === 'auto' ? localStorage.removeItem('fastc-theme') : localStorage.setItem('fastc-theme', m); } catch {}
    themeBtn.dataset.mode = m;
    themeBtn.setAttribute('aria-label', label[m]);
    themeBtn.title = label[m].split('.')[0];
  };
  setMode(getMode());
  themeBtn.addEventListener('click', () => setMode(modes[(modes.indexOf(getMode()) + 1) % 3]));

  /* ---------- Sidebar: the drawer on small screens ---------- */
  const sideBtn = $('.side-btn'), scrim = $('.scrim'), sidebar = $('#sidebar');
  let setSide = () => {};
  if (sideBtn) {
  setSide = open => {
    document.body.classList.toggle('side-open', open);
    sideBtn.setAttribute('aria-expanded', open);
    sideBtn.setAttribute('aria-label', open ? 'Close navigation' : 'Open navigation');
    sideBtn.innerHTML = `<svg aria-hidden="true"><use href="#i-${open ? 'x' : 'menu'}"/></svg>`;
    scrim.hidden = !open;
    if (open) { const cur = $('a[aria-current=page]', sidebar) || $('a', sidebar); cur && cur.focus(); }
  };
  sideBtn.addEventListener('click', () => setSide(!document.body.classList.contains('side-open')));
  scrim.addEventListener('click', () => setSide(false));
  matchMedia('(min-width:901px)').addEventListener('change', e => { if (e.matches) setSide(false); });
  }
  const cur = sidebar && $('a[aria-current=page]', sidebar);
  // bring the current page's link into view in the sidebar only: scrollIntoView
  // would scroll the window too and lose a #heading the page was opened at
  if (cur) {
    const sr = sidebar.getBoundingClientRect(), r = cur.getBoundingClientRect();
    if (r.top - sr.top > sidebar.clientHeight * .6) sidebar.scrollTop += r.top - sr.top - sidebar.clientHeight / 2;
  }

  /* ---------- Copy buttons ---------- */
  $$('.code').forEach(box => {
    const head = $('.code-head', box), pre = $('pre', box);
    if (!head || !pre) return;
    const b = document.createElement('button');
    b.type = 'button';
    const face = k => {              // two sheets, or the tick they turn into
      b.className = 'copy' + (k ? ' done' : '');
      b.title = ['Copy', 'Copied', 'Selected: press Ctrl+C'][k];
      b.setAttribute('aria-label', b.title);
      b.innerHTML = k ? '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M5 12.5 10 17.5 19.5 7"/></svg>'
        : '<svg viewBox="0 0 24 24" aria-hidden="true"><rect x="8.5" y="8.5" width="11.5" height="11.5" rx="3"/><path d="M15.5 8.5V7a3 3 0 0 0-3-3H7a3 3 0 0 0-3 3v5.5a3 3 0 0 0 3 3h1.5"/></svg>';
      if (k) setTimeout(() => face(0), 1600);
    };
    face(0);
    b.addEventListener('click', async () => {
      const text = pre.innerText.replace(/^\$ /gm, '').replace(/\n$/, '');
      try { await navigator.clipboard.writeText(text); face(1); }
      catch { getSelection().selectAllChildren(pre); face(2); }
    });
    head.append(b);
  });

  /* ---------- On this page ---------- */
  const tocLinks = $$('.toc a[href^="#"]').filter(a => a.getAttribute('href') !== '#top');
  if (tocLinks.length && 'IntersectionObserver' in window) {
    const map = new Map(tocLinks.map(a => [decodeURIComponent(a.getAttribute('href').slice(1)), a]));
    const visible = new Set();
    const heads = [...map.keys()].map(id => document.getElementById(id)).filter(Boolean);
    const pick = () => {
      let best = null;
      for (const h of heads) { if (h.getBoundingClientRect().top < innerHeight * .35) best = h; }
      tocLinks.forEach(a => a.classList.remove('active'));
      const a = best ? map.get(best.id) : tocLinks[0];
      if (a) { a.classList.add('active'); a.setAttribute('aria-current', 'location'); }
      tocLinks.forEach(x => x !== a && x.removeAttribute('aria-current'));
    };
    let t = 0;
    addEventListener('scroll', () => { cancelAnimationFrame(t); t = requestAnimationFrame(pick); }, {passive: true});
    pick();
  }
  const area = $('.areas [aria-current]');
  if (area) { const box = $('.areas'); box.scrollLeft = area.offsetLeft - box.clientWidth / 2 + area.offsetWidth / 2; }
  $$('.mtoc a').forEach(a => a.addEventListener('click', () => a.closest('details').open = false));

  /* ---------- Version switcher ---------- */
  const ver = $('.ver'), verBtn = $('.ver-btn'), verMenu = $('.ver-menu');
  let versions = [];
  try { versions = JSON.parse(ver.dataset.versions); } catch {}
  const docsRoot = ROOT + '../';          // website/docs/
  const buildMenu = () => {
    verMenu.innerHTML = '';
    versions.forEach((v, i) => {
      const li = document.createElement('li');
      li.setAttribute('role', 'option'); li.id = 'ver-' + i;
      li.setAttribute('aria-selected', v.version === VERSION && v.kind === 'docs');
      li.dataset.href = docsRoot + v.path;
      const kind = v.unreleased ? 'what main has now' : v.kind === 'docs' ? (v.latest ? 'latest · full docs' : 'full docs') : 'release notes only';
      li.innerHTML = `<span class="v">${v.label}</span><span class="k">${kind}${v.date ? ' · ' + v.date : ''}</span>`;
      li.addEventListener('click', () => { location.href = li.dataset.href; });
      verMenu.append(li);
    });
    const foot = document.createElement('li');
    foot.className = 'ver-foot'; foot.setAttribute('role', 'presentation');
    foot.innerHTML = `Older releases have release notes, not full docs. <a href="${ROOT}../../versions.html">All versions</a>`;
    verMenu.append(foot);
  };
  buildMenu();
  let active = -1;
  const opts = () => $$('[role=option]', verMenu);
  const setActive = i => { const o = opts(); active = (i + o.length) % o.length; o.forEach((x, k) => x.classList.toggle('active', k === active)); verMenu.setAttribute('aria-activedescendant', o[active].id); o[active].scrollIntoView({block: 'nearest'}); };
  const openVer = open => {
    verMenu.hidden = !open; verBtn.setAttribute('aria-expanded', open);
    if (open) { verMenu.tabIndex = -1; verMenu.focus(); setActive(Math.max(0, opts().findIndex(o => o.getAttribute('aria-selected') === 'true'))); }
  };
  verBtn.addEventListener('click', () => openVer(verMenu.hidden));
  verBtn.addEventListener('keydown', e => { if (e.key === 'ArrowDown') { e.preventDefault(); openVer(true); } });
  verMenu.addEventListener('keydown', e => {
    if (e.key === 'ArrowDown') { e.preventDefault(); setActive(active + 1); }
    else if (e.key === 'ArrowUp') { e.preventDefault(); setActive(active - 1); }
    else if (e.key === 'Home') { e.preventDefault(); setActive(0); }
    else if (e.key === 'End') { e.preventDefault(); setActive(-1); }
    else if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); const o = opts()[active]; if (o) location.href = o.dataset.href; }
    else if (e.key === 'Escape' || e.key === 'Tab') { openVer(false); if (e.key === 'Escape') verBtn.focus(); }
  });
  document.addEventListener('click', e => { if (!ver.contains(e.target)) openVer(false); });
  // A newer build may have been published since this page was: versions.json
  // (website/docs/versions.json) is the list every version's pages read.
  if (location.protocol !== 'file:') {
    fetch(docsRoot + 'versions.json', {cache: 'no-cache'}).then(r => r.ok ? r.json() : null).then(j => {
      if (!j || !Array.isArray(j.versions)) return;
      versions = j.versions; buildMenu();
      if (VERSION === 'next') {
        const latest = j.versions.find(v => v.version === j.latest);
        const b = document.createElement('div');
        b.className = 'banner'; b.setAttribute('role', 'note');
        b.innerHTML = `These docs describe <code>main</code>: changes not in a release yet. The latest release is ${j.latest}. <a href="${docsRoot}${latest ? latest.path : ''}">Read its docs</a>`;
        $('.banner-slot').replaceWith(b);
      } else if (j.latest && j.latest !== VERSION) {
        const latest = j.versions.find(v => v.version === j.latest);
        const b = document.createElement('div');
        b.className = 'banner'; b.setAttribute('role', 'note');
        b.innerHTML = `You're reading the docs for Fastc ${VERSION}. The latest release is ${j.latest}. <a href="${docsRoot}${latest ? latest.path : ''}">Read the latest docs</a>`;
        $('.banner-slot').replaceWith(b);
      }
    }).catch(() => {});
  }

  /* ---------- Search ---------- */
  const dlg = $('.search'), input = $('input', dlg), list = $('.search-results', dlg);
  let index = null, results = [], sel = 0, lastFocus = null;
  const loadIndex = () => new Promise(res => {
    if (window.FASTC_SEARCH) return res(window.FASTC_SEARCH);
    const s = document.createElement('script');
    s.src = ROOT + 'search-index.js?v=2c71e93f33d6';
    s.onload = () => res(window.FASTC_SEARCH);
    s.onerror = () => res(null);
    document.head.append(s);
  });
  const norm = s => s.toLowerCase();
  const prep = raw => {
    const k = raw.keys;
    return raw.rows.map(r => {
      const o = {}; k.forEach((key, i) => o[key] = r[i]);
      o._t = norm(o.t); o._h = norm(o.h); o._x = norm(o.x); o._s = norm(o.s || '');
      return o;
    });
  };
  const escHtml = s => s.replace(/[&<>"]/g, c => ({'&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;'}[c]));
  const escRe = s => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const mark = (text, terms) => {
    let h = escHtml(text);
    if (!terms.length) return h;
    const re = new RegExp('(' + terms.map(t => escRe(escHtml(t))).sort((a, b) => b.length - a.length).join('|') + ')', 'gi');
    return h.replace(re, '<mark>$1</mark>');
  };
  const snippet = (text, terms) => {
    const low = norm(text);
    let at = -1;
    for (const t of terms) { const i = low.indexOf(t); if (i >= 0 && (at < 0 || i < at)) at = i; }
    if (at < 0) return text.slice(0, 150);
    const start = Math.max(0, at - 50);
    return (start ? '…' : '') + text.slice(start, start + 170) + (start + 170 < text.length ? '…' : '');
  };
  const score = (e, terms, q) => {
    let s = 0;
    for (const t of terms) {
      let hit = 0;
      if (e._h === t || e._t === t) hit = 60;
      else if (e._t.endsWith('.' + t) || e._t.endsWith(' ' + t)) hit = 45;
      else if (e._h.startsWith(t) || e._t.startsWith(t)) hit = 30;
      else if (new RegExp('\\b' + escRe(t)).test(e._h) || new RegExp('\\b' + escRe(t)).test(e._t)) hit = 20;
      else if (e._h.includes(t) || e._t.includes(t)) hit = 12;
      else if (new RegExp('\\b' + escRe(t)).test(e._x)) hit = 5;
      else if (e._x.includes(t)) hit = 2;
      else if (e._s.includes(t)) hit = 1;
      else return 0;
      s += hit;
    }
    if (q.length > 3 && (e._h.includes(q) || e._t.includes(q))) s += 25;
    else if (q.length > 3 && e._x.includes(q)) s += 6;
    if (e.k === 'api' || e.k === 'cmd') {
      s += 3;
      // an exact name (`decode`, `std.json.decode`, `fastc test`) comes first
      const last = e._t.split(/[. ]/).pop();
      if (last === q || e._t === q) s += 100;
    }
    if (!e.h) s += 2;               // a page's own top entry
    return s;
  };
  const render = q => {
    const terms = norm(q).split(/[\s,]+/).filter(Boolean);
    list.innerHTML = '';
    if (!index) { list.innerHTML = '<li class="search-empty">Loading the index…</li>'; return; }
    if (!terms.length) {
      results = [];
      list.innerHTML = '<li class="search-empty">Search every page, every std function, every command and recipe. Try <kbd>catch</kbd>, <kbd>json decode</kbd> or <kbd>transaction</kbd>.</li>';
      return;
    }
    const ql = norm(q.trim());
    results = index.map(e => [score(e, terms, ql), e]).filter(x => x[0] > 0)
      .sort((a, b) => b[0] - a[0]).slice(0, 40).map(x => x[1]);
    if (!results.length) { list.innerHTML = `<li class="search-empty">No results for “${escHtml(q)}”.</li>`; return; }
    sel = 0;
    results.forEach((e, i) => {
      const li = document.createElement('li');
      li.setAttribute('role', 'option'); li.id = 'sr-' + i;
      const href = ROOT + e.u + (e.a ? '#' + e.a : '');
      const kind = e.k === 'api' ? 'API' : e.k === 'cmd' ? 'command' : e.k === 'recipe' ? 'recipe' : '';
      const head = e.k ? e.t : (e.h || e.t);
      const path = e.k ? e.s : (e.h ? e.s + ' › ' + e.t : e.s);
      const sub = e.k === 'api' || e.k === 'cmd' ? `<span class="r-x r-sig">${mark(e.h, terms)}</span>` + (e.x ? `<span class="r-x">${mark(snippet(e.x, terms), terms)}</span>` : '')
        : (e.x ? `<span class="r-x">${mark(snippet(e.x, terms), terms)}</span>` : '');
      li.innerHTML = `<a href="${href}" tabindex="-1"><span class="r-top"><span class="r-h">${mark(head, terms)}</span>${kind ? `<span class="r-k">${kind}</span>` : ''}<span class="r-p">${escHtml(path)}</span></span>${sub}</a>`;
      li.addEventListener('mousemove', () => select(i, false));
      list.append(li);
    });
    select(0);
  };
  const select = (i, scroll = true) => {
    const items = $$('[role=option]', list);
    if (!items.length) return;
    sel = (i + items.length) % items.length;
    items.forEach((x, k) => x.setAttribute('aria-selected', k === sel));
    input.setAttribute('aria-activedescendant', items[sel].id);
    if (scroll) items[sel].scrollIntoView({block: 'nearest'});
  };
  const openSearch = async () => {
    if (!dlg.hidden) return;
    lastFocus = document.activeElement;
    dlg.hidden = false; document.body.style.overflow = 'hidden';
    input.focus(); input.select();
    render(input.value);
    if (!index) { const raw = await loadIndex(); index = raw ? prep(raw) : []; render(input.value); }
  };
  const closeSearch = () => {
    dlg.hidden = true; document.body.style.overflow = '';
    if (lastFocus) lastFocus.focus();
  };
  $$('.search-btn, .fh .big').forEach(b => b.addEventListener('click', openSearch));
  $('.search-close').addEventListener('click', closeSearch);
  dlg.addEventListener('click', e => { if (e.target === dlg) closeSearch(); });
  input.addEventListener('input', () => render(input.value));
  input.addEventListener('keydown', e => {
    if (e.key === 'ArrowDown') { e.preventDefault(); select(sel + 1); }
    else if (e.key === 'ArrowUp') { e.preventDefault(); select(sel - 1); }
    else if (e.key === 'Enter') { const a = $(`#sr-${sel} a`, list); if (a) { e.preventDefault(); closeSearch(); location.href = a.href; } }
    else if (e.key === 'Escape') { e.preventDefault(); closeSearch(); }
  });
  dlg.addEventListener('keydown', e => {   // keep focus inside the dialog
    if (e.key === 'Tab') { e.preventDefault(); (document.activeElement === input ? $('.search-close') : input).focus(); }
  });
  list.addEventListener('click', e => { if (e.target.closest('a')) closeSearch(); });
  addEventListener('keydown', e => {
    const typing = /^(INPUT|TEXTAREA|SELECT)$/.test(document.activeElement.tagName) || document.activeElement.isContentEditable;
    if ((e.key === 'k' || e.key === 'K') && (e.metaKey || e.ctrlKey)) { e.preventDefault(); dlg.hidden ? openSearch() : closeSearch(); }
    else if (e.key === '/' && !typing && dlg.hidden) { e.preventDefault(); openSearch(); }
    else if (e.key === 'Escape' && document.body.classList.contains('side-open')) { setSide(false); sideBtn.focus(); }
  });
  if (/Mac|iPhone|iPad/.test(navigator.platform)) $('.search-btn').setAttribute('title', 'Search (/ or ⌘K)');
  else $('.search-btn').setAttribute('title', 'Search (/ or Ctrl+K)');
  const q = new URLSearchParams(location.search).get('q');
  if (q) { input.value = q; openSearch(); }
})();

/* Smooth scrolling for in-page links only: a page opened at #heading jumps there at once. */
addEventListener('load', () => setTimeout(() => document.documentElement.classList.add('smooth'), 0));

/* Instant navigation where speculation rules aren't supported: fetch a
 * same-site page in the background when its link is hovered, touched or
 * focused, so the click finds it in the cache. */
(() => {
  if (window.HTMLScriptElement && HTMLScriptElement.supports && HTMLScriptElement.supports('speculationrules')) return;
  const done = new Set();
  const warm = e => {
    const a = e.target.closest && e.target.closest('a[href]');
    if (!a || a.hasAttribute('download') || a.origin !== location.origin) return;
    const url = a.href.split('#')[0];
    if (url === location.href.split('#')[0] || done.has(url) || !/(\.html|\/)$/.test(new URL(url).pathname) || new URL(url).pathname.startsWith('/api/')) return;
    done.add(url);
    const l = document.createElement('link');
    l.rel = 'prefetch'; l.href = url;
    document.head.append(l);
  };
  addEventListener('pointerover', warm, { passive: true });
  addEventListener('touchstart', warm, { passive: true });
  addEventListener('focusin', warm);
})();
