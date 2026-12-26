/* Shared behaviour for the Fastc site: copy buttons, tabs, the mobile menu,
 * the header and reveal-on-scroll. */
(()=>{
  const copyText=async(btn,text)=>{
    const label=btn.lastChild;const old=label.textContent;
    try{await navigator.clipboard.writeText(text);label.textContent='Copied';btn.classList.add('done')}
    catch{label.textContent='Select to copy'}
    setTimeout(()=>{label.textContent=old;btn.classList.remove('done')},1600);
  };
  // Copy buttons on code windows that hold a <pre>
  document.querySelectorAll('.window').forEach(win=>{
    const head=win.querySelector(':scope > .window-head');
    if(!head||!win.querySelector(':scope > pre, :scope > .panel'))return;
    const b=document.createElement('button');b.type='button';b.className='copy';b.setAttribute('aria-label','Copy code');
    b.innerHTML='<svg width="13" height="13" aria-hidden="true"><use href="#i-copy"/></svg>';b.append('Copy');
    b.addEventListener('click',()=>{
      const code=win.querySelector(':scope > .panel:not([hidden]) pre code')||win.querySelector(':scope > pre code');
      if(code)copyText(b,code.textContent.replace(/^\$ /gm,''));
    });
    head.append(b);
  });
  document.querySelectorAll('[data-copy]').forEach(b=>b.addEventListener('click',()=>copyText(b,document.querySelector(b.dataset.copy).textContent)));

  // Tabs
  document.querySelectorAll('[data-tabs]').forEach(box=>{
    const tabs=[...box.querySelectorAll('[role=tab]')];
    const select=t=>tabs.forEach(x=>{const on=x===t;x.setAttribute('aria-selected',on);x.tabIndex=on?0:-1;document.getElementById(x.getAttribute('aria-controls')).hidden=!on});
    tabs.forEach((t,i)=>{
      t.addEventListener('click',()=>select(t));
      t.addEventListener('keydown',e=>{const d=e.key==='ArrowRight'?1:e.key==='ArrowLeft'?-1:0;if(d){const n=tabs[(i+d+tabs.length)%tabs.length];select(n);n.focus()}});
    });
    select(tabs[0]);
  });

  // Header state, the menu on small screens, and the active section
  const head=document.querySelector('.site-head');
  const menu=head.querySelector('.menu-btn');
  const setMenu=open=>{head.classList.toggle('open',open);menu.setAttribute('aria-expanded',open);menu.setAttribute('aria-label',open?'Close menu':'Open menu')};
  if(menu){
    menu.addEventListener('click',()=>setMenu(!head.classList.contains('open')));
    head.querySelectorAll('.nav a').forEach(a=>a.addEventListener('click',()=>setMenu(false)));
    document.addEventListener('click',e=>{if(head.classList.contains('open')&&!head.contains(e.target))setMenu(false)});
    addEventListener('keydown',e=>{if(e.key==='Escape'&&head.classList.contains('open')){setMenu(false);menu.focus()}});
    matchMedia('(min-width:1101px)').addEventListener('change',e=>{if(e.matches)setMenu(false)});
  }
  // Theme toggle (cycles system -> light -> dark, synced with docs via fastc-theme)
  const themeBtn=document.querySelector('.theme-btn');
  if(themeBtn){
    const order=['','light','dark'];
    const labels={'':'Theme: system (click for light)','light':'Theme: light (click for dark)','dark':'Theme: dark (click for system)'};
    const applyTheme=t=>{
      if(t){document.documentElement.dataset.theme=t;try{localStorage.setItem('fastc-theme',t)}catch{}}
      else{delete document.documentElement.dataset.theme;try{localStorage.removeItem('fastc-theme')}catch{}}
      themeBtn.setAttribute('aria-label',labels[t]||labels['']);
      themeBtn.title=labels[t]||labels[''];
    };
    const cur=document.documentElement.dataset.theme||'';
    themeBtn.setAttribute('aria-label',labels[cur]||labels['']);
    themeBtn.title=labels[cur]||labels[''];
    themeBtn.addEventListener('click',()=>{
      const now=document.documentElement.dataset.theme||'';
      applyTheme(order[(order.indexOf(now)+1)%order.length]);
    });
  }
  const onScroll=()=>head.classList.toggle('scrolled',scrollY>8);
  addEventListener('scroll',onScroll,{passive:true});onScroll();
  if(!('IntersectionObserver' in window))return;
  const links=[...document.querySelectorAll('.nav a')];
  const spy=new IntersectionObserver(es=>es.forEach(e=>{if(e.isIntersecting)links.forEach(l=>{if(l.getAttribute('href').startsWith('#'))l.classList.toggle('active',l.getAttribute('href')==='#'+e.target.id)})}),{rootMargin:'-45% 0px -50% 0px'});
  document.querySelectorAll('section[id]').forEach(s=>spy.observe(s));
  if(matchMedia('(prefers-reduced-motion: reduce)').matches)return;
  document.documentElement.classList.add('reveal-ready');
  const io=new IntersectionObserver(es=>es.forEach(e=>{if(e.isIntersecting){e.target.classList.add('in');io.unobserve(e.target)}}),{threshold:.1});
  document.querySelectorAll('[data-reveal]').forEach(el=>io.observe(el));
  const showAll=()=>document.querySelectorAll('[data-reveal]').forEach(el=>el.classList.add('in'));
  addEventListener('beforeprint',showAll);
})();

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
