(() => {
  const base = location.pathname.split('/').slice(0, 2).join('/');
  const post = (kind, data) => navigator.sendBeacon(location.origin + base + '/log', JSON.stringify({ kind, page: location.pathname.split('/').pop(), ...data }));
  const words = e => (e?.closest?.('[aria-label]')?.getAttribute('aria-label') || e?.innerText || e?.tagName || '').trim().slice(0, 60);
  let moved = 0;
  const bump = () => { moved++; };
  new MutationObserver(l => { if (l.some(m => !m.target.closest?.('[data-ticks]'))) bump(); }).observe(document, { subtree: true, childList: true, attributes: true, characterData: true });
  for (const k of ['input', 'change', 'focusin', 'selectionchange']) document.addEventListener(k, bump, true);
  addEventListener('click', e => {
    if (!e.isTrusted) return;
    const was = moved, trap = e.target.closest?.('[data-trap]');
    if (trap) post('wrong', { what: words(e.target) });
    setTimeout(() => { if (moved === was) post('dead', { what: words(e.target), x: e.clientX, y: e.clientY }); }, 500);
  }, true);
  addEventListener('change', e => { if (e.target.closest?.('[data-trap]')) post('wrong', { what: words(e.target) }); }, true);
  const last = new Map();
  addEventListener('scroll', e => {
    const t = e.target;
    if (t === document || !t.dataset || 'area' in t.dataset) return;
    const now = Date.now();
    if (now - (last.get(t) || 0) > 700) post('scroll', { what: t.id || t.className });
    last.set(t, now);
  }, true);
  const text = () => post('text', { text: (document.body?.innerText || '').slice(0, 4000) });
  setInterval(text, 2000);
  addEventListener('pagehide', text);
  globalThis.kit = { effect: bump, wrong: what => post('wrong', { what }), state: s => { bump(); post('state', { state: s }); }, submit: s => { bump(); post('submit', { state: s }); } };
})();
