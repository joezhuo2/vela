(() => {
  if (globalThis.__v) return;
  const idOf = new WeakMap(), els = new Map();
  let next = 1, pool = null;
  const ROLES = new Set('button link checkbox radio switch tab menuitem menuitemcheckbox menuitemradio option combobox textbox searchbox slider spinbutton treeitem'.split(' '));
  const SKIP = new Set(['SCRIPT', 'STYLE', 'NOSCRIPT', 'TEMPLATE', 'HEAD', 'META', 'LINK', 'TITLE', 'svg', 'SVG', 'OPTION', 'OPTGROUP', 'DATALIST']);
  const FIELDS = 'button,a[href],input:not([type=hidden]),select,textarea,summary,[contenteditable=""],[contenteditable=true],[onclick],[role=button],[role=link],[role=checkbox],[role=radio],[role=switch],[role=tab],[role=menuitem],[role=option],[role=combobox],[role=textbox]';
  const strip = s => (s || '').replace(/[\u{E0000}-\u{E007F}\u200b-\u200f\u202a-\u202e\u2060-\u2069\ufeff]/gu, '');
  const clean = s => strip(s).replace(/\s+/g, ' ').trim();
  const hushed = new WeakSet();
  const cut = (s, n) => s.length > n ? s.slice(0, n - 1) + '…' : s;
  const editable = el => el.isContentEditable && !(el.parentElement && el.parentElement.isContentEditable);

  const id = el => {
    let i = idOf.get(el);
    if (!i) { i = next++; idOf.set(el, i); els.set(i, { w: new WeakRef(el) }); }
    return i;
  };

  const words = n => {
    const out = [], w = document.createTreeWalker(n, 4);
    for (let s = 0; s < 300 && w.nextNode();) { out.push(w.currentNode.data); s += w.currentNode.data.trim().length; }
    return clean(out.join(' ')).slice(0, 300);
  };
  const around = el => {
    const own = words(el);
    for (let n = el.parentElement, d = 0; n && n !== document.body && d < 6; n = n.parentElement, d++) {
      const t = words(n).replace(own, ' ').trim();
      if (t) return t;
    }
    return '';
  };
  const marks = s => new Set(s.toLowerCase().split(/[^\p{L}\p{N}.,:]+/u).map(w => w.replace(/^[.,:]+|[.,:]+$/g, '')).filter(w => /\p{L}/u.test(w) || /^\d{3,}$/.test(w)));
  const alike = (a, b) => { const x = marks(a), y = marks(b); return x.size ? [...x].filter(w => y.has(w)).length / x.size : a === b ? 1 : 0; };
  const best = (list, score) => {
    const l = list.map(x => [x, score(x)]).filter(x => x[1] > 0.5).sort((a, b) => b[1] - a[1]);
    return l.length && (l.length === 1 || l[0][1] > l[1][1]) ? l[0][0] : null;
  };

  const again = (el, r, n) => {
    const l = !idOf.has(el) && pool?.get(r + '|' + n);
    if (l?.length) {
      const near = l.some(i => els.get(i).c) && around(el);
      const old = near ? best(l, i => alike(els.get(i).c || '', near)) : l[0];
      if (old) { l.splice(l.indexOf(old), 1); idOf.set(el, old); els.get(old).w = new WeakRef(el); }
    }
    return id(el);
  };
  const twins = () => {
    const by = new Map();
    for (const e of els.values()) if (e.n && e.w.deref()?.isConnected) by.set(e.r + '|' + e.n, [...(by.get(e.r + '|' + e.n) || []), e]);
    for (const l of by.values()) for (const e of l) e.c = l.length > 1 ? around(e.w.deref()) : '';
  };
  const reuse = () => {
    pool = new Map();
    for (const [i, e] of els) {
      if (e.w.deref()?.isConnected) continue;
      const k = e.r + '|' + e.n;
      if (e.n) pool.set(k, [...(pool.get(k) || []), i]);
    }
  };
  const prune = () => {
    pool = null;
    for (const [i, e] of els) if (!e.w.deref()?.isConnected) els.delete(i);
  };

  const grabs = (el, cur) => {
    if (el.draggable && el.tagName !== 'IMG' && el.tagName !== 'A') return true;
    if (/(^|\s)(ui-draggable|ui-sortable-handle|draggable)(\s|$)/.test(typeof el.className === 'string' ? el.className : '')) return true;
    return /^(grab|move|all-scroll)$/.test(cur) && !!el.parentElement && getComputedStyle(el.parentElement).cursor !== cur;
  };

  const role = el => {
    const r = (el.getAttribute('role') || '').split(' ')[0];
    if (ROLES.has(r)) return r;
    switch (el.tagName) {
      case 'A': return el.hasAttribute('href') ? 'link' : 'clickable';
      case 'BUTTON': case 'SUMMARY': return 'button';
      case 'SELECT': return 'select';
      case 'TEXTAREA': return 'textbox';
      case 'LABEL': return el.control ? role(el.control) : 'clickable';
      case 'INPUT': {
        const t = el.type;
        if (t === 'checkbox' || t === 'radio' || t === 'file') return t;
        if (t === 'range') return 'slider';
        if (t === 'button' || t === 'submit' || t === 'reset' || t === 'image') return 'button';
        if (t === 'search') return 'searchbox';
        if (t === 'text' || t === '') return 'textbox';
        return t;
      }
    }
    return editable(el) ? 'textbox' : grabs(el, getComputedStyle(el).cursor) ? 'draggable' : 'clickable';
  };

  const own = el => {
    let t = clean(el.innerText);
    if (!t && el.shadowRoot) t = clean([...el.shadowRoot.children].filter(c => !SKIP.has(c.tagName)).map(c => c.innerText || '').join(' '));
    if (!t) for (const c of el.querySelectorAll('[alt],[aria-label],[title],svg title')) {
      t = clean(c.getAttribute('aria-label') || c.getAttribute('alt') || c.getAttribute('title') || c.textContent);
      if (t) break;
    }
    return t;
  };

  const name = el => {
    const by = el.getAttribute('aria-labelledby');
    if (by) {
      const t = clean(by.split(/\s+/).map(i => { const n = el.getRootNode().getElementById?.(i); return n ? n.innerText || n.textContent : ''; }).join(' '));
      if (t) return cut(t, 100);
    }
    let t = clean(el.getAttribute('aria-label'));
    if (t) return cut(t, 100);
    const tag = el.tagName;
    if (tag === 'INPUT' || tag === 'SELECT' || tag === 'TEXTAREA' || editable(el)) {
      if (['submit', 'button', 'reset'].includes(el.type) && tag === 'INPUT') return cut(clean(el.value) || el.type, 100);
      if (el.labels) for (const l of el.labels) {
        t = tag === 'SELECT' ? clean([...l.childNodes].filter(n => n !== el && !n.contains?.(el)).map(n => n.textContent).join(' ')) : clean(l.innerText);
        if (t) return cut(t, 100);
      }
      return cut(clean(el.getAttribute('placeholder') || el.getAttribute('data-placeholder') || el.title || el.alt || el.name || el.id), 100);
    }
    t = own(el) || clean(el.title);
    if (t) return cut(t, 100);
    const use = el.querySelector('use');
    const hint = el.getAttribute('data-testid') || el.getAttribute('data-icon') || (use && (use.getAttribute('href') || use.getAttribute('xlink:href') || '').split('#').pop()) || el.id ||
      (el.tagName === 'A' ? (el.getAttribute('href') || '').split(/[?#]/)[0].split('/').filter(Boolean).pop() : '');
    return hint ? '(' + cut(clean(hint), 40) + ')' : '';
  };

  const seen = el => el.checkVisibility({ checkVisibilityCSS: true });
  const native = el => /^(INPUT|SELECT|TEXTAREA|BUTTON|SUMMARY)$/.test(el.tagName) || (el.tagName === 'A' && el.hasAttribute('href'));

  const kind = (el, cs, ptr) => {
    if (el.tagName === 'INPUT' && el.type === 'hidden') return false;
    if (native(el)) return true;
    if (el.tagName === 'LABEL' && el.control) return !seen(el.control) || el.control.getBoundingClientRect().width < 2;
    if (el.tagName === 'LABEL' && el.htmlFor) return false;
    if (ROLES.has((el.getAttribute('role') || '').split(' ')[0])) return true;
    if (editable(el) || el.hasAttribute('onclick')) return true;
    if (cs.cursor === 'pointer' && !ptr && el !== document.body) return true;
    if (grabs(el, cs.cursor)) return true;
    return el.hasAttribute('tabindex') && el.tabIndex >= 0 && cs.cursor === 'pointer';
  };

  const state = el => {
    const c = el.tagName === 'LABEL' && el.control ? el.control : el, r = role(el), out = [];
    const a = k => c.getAttribute('aria-' + k);
    if (c.tagName === 'SELECT') {
      const o = [...c.options];
      out.push('= "' + cut(clean(c.selectedOptions[0]?.label), 60) + '"');
      out.push('options: ' + o.slice(0, 12).map(x => cut(clean(x.label), 30)).join(' | ') + (o.length > 12 ? ` | …${o.length - 12} more` : ''));
    } else if (r === 'checkbox' || r === 'radio' || r === 'switch' || r.startsWith('menuitemc') || r.startsWith('menuitemr')) {
      out.push((c.checked ?? a('checked') === 'true') ? 'checked' : 'unchecked');
    } else if (c.tagName === 'INPUT' && c.type === 'file') {
      if (c.files.length) out.push('= "' + [...c.files].map(f => f.name).join(', ') + '"');
    } else if ((c.tagName === 'INPUT' && r !== 'button') || c.tagName === 'TEXTAREA') {
      if (c.value) out.push(c.type === 'password' || hushed.has(c) ? '= (hidden)' : '= "' + cut(clean(c.value), 80) + '"');
    } else if (editable(c)) {
      const t = clean(c.innerText); if (t) out.push('= "' + cut(t, 80) + '"');
    }
    if (a('expanded')) out.push(a('expanded') === 'true' ? 'open' : 'closed');
    if (a('selected') === 'true' || a('pressed') === 'true') out.push('selected');
    if (a('current') && a('current') !== 'false') out.push('current');
    if (c.disabled || a('disabled') === 'true') out.push('disabled');
    if (c.required && !c.value) out.push('required');
    if (a('invalid') === 'true' || (c.matches?.(':user-invalid'))) out.push('invalid' + (c.validationMessage ? ': ' + cut(c.validationMessage, 80) : ''));
    return out;
  };

  const LAND = { NAV: 'nav', FOOTER: 'footer', ASIDE: 'aside', DIALOG: 'dialog', FORM: 'form', FIELDSET: 'group' };
  const LROLE = { dialog: 'dialog', alertdialog: 'dialog', alert: 'alert', navigation: 'nav', menu: 'menu', listbox: 'listbox', tablist: 'tabs', status: 'status', search: 'search' };

  const modal = () => {
    let best = null;
    for (const d of document.querySelectorAll('dialog[open],[aria-modal=true]')) {
      if (d.tagName === 'DIALOG' && !d.matches(':modal') && d.getAttribute('aria-modal') !== 'true') continue;
      const r = d.getBoundingClientRect();
      const box = r.width > 40 && r.height > 20 ? r : d.firstElementChild?.getBoundingClientRect();
      if (d.checkVisibility({ checkOpacity: true, checkVisibilityCSS: true }) && box && box.width > 40 && box.height > 20 && box.right > 0 && box.bottom > 0 && box.left < innerWidth && box.top < innerHeight) best = d;
    }
    return best;
  };

  let rules = [], ruled = '';
  const reveals = () => {
    const sig = [...document.styleSheets].map(s => { try { return s.cssRules.length; } catch { return 0; } }).join();
    if (sig !== ruled) {
      ruled = sig; rules = [];
      const read = list => {
        for (const r of list) {
          if (rules.length >= 200) return;
          if (r.selectorText?.includes(':hover') && (r.style.visibility === 'visible' || (r.style.display && r.style.display !== 'none'))) {
            for (const s of r.selectorText.split(/,(?![^(]*\))/)) {
              const m = /^\s*(.*?):hover([^\s>+~]*)\s*([\s>+~])\s*([^:]+)$/.exec(s);
              if (m && m[1]) rules.push([m[1].replace(/[\s>+~]$/, '$&*') + m[2], m[3].trim(), m[4]]);
            }
          } else if (r.cssRules?.length && !r.selectorText && (!r.media || matchMedia(r.media.mediaText).matches)) read(r.cssRules);
        }
      };
      for (const s of document.styleSheets) try { if (!s.disabled) read(s.cssRules); } catch { }
    }
    const out = new Set();
    for (const [host, how, rest] of rules) {
      try {
        for (const h of [...document.querySelectorAll(host)].slice(0, 60)) {
          if (out.size >= 40) return out;
          let t = null;
          if (how === '+' || how === '~') { for (let n = h.nextElementSibling; n && !t; n = how === '~' && n.nextElementSibling) if (n.matches(rest)) t = n; }
          else t = h.querySelector(how === '>' ? ':scope > ' + rest : rest);
          if (t && !seen(t) && clean(t.textContent) && !out.has(h)) out.add(h);
        }
      } catch { }
    }
    return out;
  };

  const walk = (root, o) => {
    const more = o.refs ? reveals() : new Set();
    const lines = [], max = o.full ? 1e6 : 220;
    let cur = null;
    const once = p => {
      const out = [];
      for (let i = 0, n; i < p.length; i += n) {
        for (n = 1; p[i][0] === '(' && p[i + n] === p[i];) n++;
        out.push(p[i] + (n > 1 ? ' x' + n : ''));
      }
      return out;
    };
    const flush = () => { if (cur && cur.p.some(x => x !== '|')) lines.push([cur.d, once(cur.p).join(' ').replace(/(\| )+\|/g, '|').replace(/^\| | \|$/g, ''), cur.v ? 1 : 0, 0]); cur = null; };
    const put = (s, d, v) => { if (!cur) cur = { d, p: [], v: false }; cur.p.push(s); cur.v ||= v; };
    const inView = r => r.bottom > 0 && r.top < innerHeight && r.right > 0 && r.left < innerWidth;
    const kids = (el, c) => {
      if (el.shadowRoot) for (const k of el.shadowRoot.childNodes) go(k, c);
      else if (el.tagName === 'SLOT' && el.assignedNodes().length) for (const k of el.assignedNodes({ flatten: true })) go(k, c);
      else for (const k of el.childNodes) go(k, c);
    };
    const go = (n, c) => {
      if (n.nodeType === 3) {
        if (c.mute || c.ghost) return;
        const t = clean(n.data);
        if (t) put(cut(t, max), c.d, c.v);
        return;
      }
      if (n.nodeType !== 1 || SKIP.has(n.tagName)) return;
      const el = n, tag = el.tagName;
      if (tag === 'BR') return flush();
      const cs = getComputedStyle(el);
      if (cs.display === 'none') return;
      if (cs.display === 'contents') return kids(el, c);
      const r = el.getBoundingClientRect(), hid = cs.visibility !== 'visible';
      const field = native(el);
      if ((r.width <= 1 || r.height <= 1) && !(field && !hid && r.width + r.height > 0) && (cs.overflow !== 'visible' || cs.clip !== 'auto' || cs.clipPath !== 'none')) return;
      if (r.width > 0 && r.height > 0 && (r.right + scrollX <= 0 || r.bottom + scrollY <= 0)) return;
      const v = inView(r), ghost = c.ghost || cs.opacity === '0';
      const k = { ...c, v, ghost, mute: hid || parseFloat(cs.fontSize) < 2, ptr: cs.cursor === 'pointer' };
      if (tag === 'IFRAME' || tag === 'FRAME') {
        if (r.width < 20 || r.height < 20 || ghost || hid) return;
        flush(); lines.push([c.d, 'iframe' + (el.title ? ' ' + cut(clean(el.title), 60) : ''), v ? 1 : 0, id(el)]); return;
      }
      const block = !/^(inline|ruby|table-cell)/.test(cs.display);
      if (block) flush(); else if (cs.display === 'table-cell' && cur) put('|', c.d, v);
      const box = field && o.refs && !c.in && /^(INPUT|SELECT|TEXTAREA)$/.test(tag) && !/^(submit|button|reset|image)$/.test(el.type) && !c.cell;
      if (box) flush();
      if (tag === 'LABEL' && el.control && o.refs && seen(el.control) && el.control.getBoundingClientRect().width > 1 && !el.control.value?.includes?.('\n')) k.mute = true;
      if (tag === 'TD' || tag === 'TH') k.cell = true;
      if (!c.in && !hid && r.width > 0 && r.height > 0 && kind(el, cs, c.ptr)) {
        const lab = tag === 'LABEL' && el.control, nest = !field && !lab && el.querySelector(FIELDS);
        const nm = nest ? cut(clean(el.getAttribute('aria-label') || el.querySelector('h1,h2,h3,h4')?.innerText), 60) : name(el);
        if (o.refs) {
          const st = state(el); if (more.has(el)) st.push('hover for more');
          const rec = els.get(again(el, role(el), nm));
          rec.r = role(el); rec.n = nm;
          put('[' + o.p + 'e' + id(el) + ' ' + role(el) + (nm ? ' ' + nm.replace(/[\[\]]/g, '') : '') + (st.length ? (st[0][0] === '=' ? ' ' : '; ') + st.join('; ') : '') + (ghost && !/^(INPUT|SELECT)$/.test(tag) ? '; shows on hover' : '') + ']', c.d, v);
        } else if (tag === 'A' && o.links) put('[' + nm + '](' + el.href + ')', c.d, v);
        else if (tag === 'A' || (!field && !editable(el))) kids(el, { ...k, in: true });
        if (nest) kids(el, k);
        if (block || box) flush();
        return;
      }
      if (more.has(el) && !hid && r.width > 0 && !c.in) {
        const rec = els.get(again(el, role(el), ''));
        rec.r = role(el); rec.n = '';
        put('[' + o.p + 'e' + id(el) + ' hover for more]', c.d, v);
      }
      if (tag === 'IMG' || el.getAttribute('role') === 'img') {
        const a = clean(el.alt || el.getAttribute('aria-label'));
        if (a && r.width > 24 && !ghost && !c.in) put('(image: ' + cut(a, 100) + ')', c.d, v);
        if (tag === 'IMG') return;
      }
      if (tag === 'CANVAS' || tag === 'VIDEO') {
        if (r.width > 60 && o.refs) put(`[${o.p}e${id(el)} ${tag.toLowerCase()} ${Math.round(r.width)}x${Math.round(r.height)}]`, c.d, v);
        return;
      }
      if (o.refs || o.full) {
        const cls = typeof el.className === 'string' ? el.className : '';
        if (/\b(star-?s?|rating|stars)\b|rating/i.test(cls) && r.width > 8 && !ghost && !clean(el.innerText) && !el.querySelector(FIELDS) && !c.star) {
          const word = el.getAttribute('aria-label') || el.getAttribute('title') || el.getAttribute('data-rating') || cls.split(/\s+/).filter((t, _, l) => !l.some(u => u.startsWith(t + '-'))).join(' ');
          put('(' + (/star|rating/i.test(word) ? '' : 'rating ') + cut(clean(word), 50) + ')', c.d, v);
          k.star = true;
        }
      }
      const h = /^H([1-6])$/.exec(tag)?.[1] || (el.getAttribute('role') === 'heading' && (el.getAttribute('aria-level') || 2));
      if (h) { flush(); put('#'.repeat(+h), c.d, v); kids(el, k); if (cur && cur.p.length === 1) cur = null; flush(); return; }
      if (o.refs && r.height > 60 && r.width > 100 && !hid && el !== document.scrollingElement && el !== document.body && ((el.scrollHeight > el.clientHeight + 40 && /auto|scroll/.test(cs.overflowY)) || (el.scrollWidth > el.clientWidth + 80 && /auto|scroll/.test(cs.overflowX)))) {
        flush();
        const of = Math.ceil(el.scrollHeight / el.clientHeight);
        lines.push([c.d, `[${o.p}e${id(el)} scroll area${of > 1 ? `, screen ${Math.floor(el.scrollTop / el.clientHeight) + 1} of ${of}` : ''}${el.scrollWidth > el.clientWidth + 80 ? ', more to the side' : ''}]`, v ? 1 : 0, 0]);
      }
      const land = LROLE[el.getAttribute('role')] || LAND[tag];
      if (land && !hid) {
        flush();
        const at = lines.length, lab = clean(el.getAttribute('aria-label') || (tag === 'FIELDSET' && el.querySelector('legend')?.innerText));
        lines.push([c.d, land + (lab ? ' ' + cut(lab, 60) : '') + ':', v ? 1 : 0, 0]);
        kids(el, { ...k, d: c.d + 1 }); flush();
        if (lines.length === at + 1) lines.pop();
        return;
      }
      kids(el, k);
      if (block) flush();
    };
    go(root, { d: 0, v: true });
    flush();
    return lines;
  };

  const CAP = 'iframe[src*="challenges.cloudflare.com"],iframe[src*="hcaptcha.com"],iframe[src*="recaptcha"][src*="bframe"],iframe[src*="recaptcha"][src*="anchor"],iframe[src*="arkoselabs"],iframe[src*="funcaptcha"],iframe[src*="captcha-delivery.com"],#px-captcha,#challenge-form,#challenge-stage';
  const signals = () => {
    const vis = el => { const r = el.getBoundingClientRect(); return r.width > 60 && r.height > 40 && el.checkVisibility({ checkOpacity: true, checkVisibilityCSS: true }) && r.bottom > 0 && r.top < Math.max(innerHeight, 900); };
    const t = document.title.toLowerCase();
    const wall = /^(just a moment|are you a robot|robot check|security check|verify you are human|pardon our interruption|human verification)/.test(t);
    const cap = [...document.querySelectorAll(CAP)].some(e => vis(e) && !(e.src || '').includes('size=invisible'));
    const long = (document.body?.innerText.length || 0) >= 1500;
    const big = [...document.querySelectorAll('iframe[src*="recaptcha"][src*="bframe"],iframe[src*="hcaptcha.com"][src*="frame=challenge"]')].some(vis);
    const words = document.body && !long && /verify (that )?you('| a)re (a )?human|unusual traffic|press (&|and) hold|are you a robot|not a robot|confirm you('| a)re (a )?human/i.test(document.body.innerText);
    const pw = [...document.querySelectorAll('input[type=password]')].some(vis2) || (/\b(sign|log)[-_ ]?in\b/i.test(t + ' ' + location.pathname + location.search.slice(0, 200)) &&
      [...document.querySelectorAll('input[type=email],input[autocomplete*=username],input[name*=email i],input[name*=user i],input[name*=login i],input[name=identifier]')].some(vis2));
    const otp = [...document.querySelectorAll('input[autocomplete=one-time-code]')].some(vis2);
    const denied = !cap && !long && (/^(access denied|attention required|403 forbidden)/.test(t) || /you have been blocked|access (to this page )?(has been|is) denied/i.test(document.body?.innerText || ''));
    return { challenge: !denied && (wall || big || (cap && !long) || !!words), denied, check: cap && long && !big, password: pw, otp };
  };
  const vis2 = el => el.getBoundingClientRect().width > 20 && seen(el);

  const middle = () => {
    const c = document.querySelector('main,[role=main]') || document.querySelector('article');
    return c && c.innerText.length > document.body.innerText.length * 0.4 ? c : document.body;
  };

  const markdown = i => {
    const root = i ? get(i) : middle(), raw = [];
    if (!root) return '';
    const flat = s => s.replace(/\s+/g, ' ').trim();
    const mark = (s, m) => s.trim() ? s.replace(/^(\s*)([\s\S]*?)(\s*)$/, `$1${m}$2${m}$3`) : s;
    const kids = n => [...(n.shadowRoot ? n.shadowRoot.childNodes : n.tagName === 'SLOT' && n.assignedNodes().length ? n.assignedNodes({ flatten: true }) : n.childNodes)].map(go).join('');
    const go = n => {
      if (n.nodeType === 3) return strip(n.data).replace(/\s+/g, ' ');
      const t = n.tagName;
      if (n.nodeType !== 1 || SKIP.has(t) || /^(INPUT|SELECT|TEXTAREA|BUTTON|CANVAS|VIDEO|AUDIO)$/.test(t)) return '';
      const cs = getComputedStyle(n), r = n.getBoundingClientRect();
      if (cs.display === 'none' || cs.visibility !== 'visible' || cs.opacity === '0' || parseFloat(cs.fontSize) < 2) return '';
      if (cs.display !== 'contents' && (r.width <= 1 || r.height <= 1) && cs.overflow !== 'visible') return '';
      if (t === 'BR') return '\n';
      if (t === 'HR') return '\n\n---\n\n';
      if (t === 'IMG') return clean(n.alt) && /^http/.test(n.currentSrc || n.src) ? `![${clean(n.alt)}](${n.currentSrc || n.src})` : '';
      if (t === 'IFRAME') return r.width < 20 || r.height < 20 ? '' : `\n\n\u0001${id(n)}\u0001\n\n`;
      if (t === 'PRE') return `\n\n\u0002${raw.push('```\n' + strip(n.innerText).replace(/\n$/, '') + '\n```') - 1}\u0002\n\n`;
      if (t === 'UL' || t === 'OL') {
        let k = (n.start || 1) - 1;
        return '\n\n' + [...n.children].map(c => c.tagName === 'LI' ? [t === 'OL' ? ++k + '. ' : '- ', go(c)] : ['', go(c)]).filter(x => x[1].trim())
          .map(([m, x]) => m + x.trim().replace(/\n{2,}/g, '\n').replace(/\n/g, '\n' + ' '.repeat(m.length))).join('\n') + '\n\n';
      }
      if (t === 'TABLE' && !n.querySelector('table') && n.rows[0]?.cells.length > 1) {
        const rows = [...n.rows].map(w => '| ' + [...w.cells].map(c => flat(go(c)).replace(/\|/g, '\\|')).join(' | ') + ' |');
        rows.splice(1, 0, '|' + ' --- |'.repeat(n.rows[0].cells.length));
        return '\n\n' + (n.caption ? flat(n.caption.innerText) + '\n\n' : '') + rows.join('\n') + '\n\n';
      }
      const s = kids(n), h = /^H([1-6])$/.exec(t);
      if (h) return flat(s) ? `\n\n${'#'.repeat(h[1])} ${flat(s)}\n\n` : '';
      if (t === 'A') { const x = flat(s).replace(/#+ /g, ''); return x && /^(https?|mailto):/.test(n.href) ? `[${x}](${n.href})` : s; }
      if (t === 'CODE' || t === 'KBD') return mark(s, '`');
      if (t === 'STRONG' || t === 'B') return mark(s, '**');
      if (t === 'EM' || t === 'I') return mark(s, '*');
      if (t === 'BLOCKQUOTE') return '\n\n' + s.trim().replace(/\n{3,}/g, '\n\n').replace(/^/gm, '> ') + '\n\n';
      if (/^(inline|ruby|contents)$/.test(cs.display)) return s;
      return cs.display.startsWith('inline') ? ` ${s} ` : `\n\n${s.trim()}\n\n`;
    };
    return go(root).replace(/[ \t]+\n/g, '\n').replace(/(\S)[ \t]{2,}/g, '$1 ').replace(/\)\[/g, ') [').replace(/\n\n +(?! *([-*]|\d+\.) )/g, '\n\n').replace(/\n{3,}/g, '\n\n').trim()
      .replace(/\u0002(\d+)\u0002/g, (_, k) => raw[k]);
  };

  const extract = (fields, i) => {
    const read = (f, el) => {
      if (!el) return null;
      if (f.fields) return all(f.fields, el);
      if (!f.attr) return clean(el.innerText ?? el.textContent);
      if (f.attr === 'value' && (el.type === 'password' || hushed.has(el))) return null;
      return /^(href|src|action)$/.test(f.attr) && el.hasAttribute(f.attr) && typeof el[f.attr] === 'string' ? el[f.attr] : el.getAttribute(f.attr);
    };
    const all = (fs, root) => Object.fromEntries(Object.entries(fs).map(([k, v]) => {
      const f = typeof v === 'string' ? { selector: v } : v || {};
      let found;
      try { found = f.selector ? [...root.querySelectorAll(f.selector)] : [root]; } catch { throw `${k}: "${f.selector}" is not a CSS selector`; }
      return [k, f.all ? found.map(e => read(f, e)) : read(f, found[0])];
    }));
    try { return { got: all(fields, i ? get(i) : document.documentElement) }; } catch (e) { return { err: e + '' }; }
  };

  const meta = () => {
    const out = { title: clean(document.title), url: location.href, lang: document.documentElement.lang || undefined, canonical: document.querySelector('link[rel=canonical]')?.href, meta: {}, data: [] };
    for (const m of document.querySelectorAll('meta[content]')) {
      const k = m.getAttribute('property') || m.getAttribute('name') || m.getAttribute('itemprop');
      if (k && !/csrf|token|nonce|verif|viewport|theme-color/i.test(k)) out.meta[k] ??= cut(clean(m.content), 500);
    }
    for (const s of document.querySelectorAll('script[type="application/ld+json"]')) try { out.data.push(JSON.parse(s.textContent)); } catch { }
    return out;
  };

  const links = i => {
    const out = new Map();
    for (const a of (i ? get(i) : document).querySelectorAll('a[href]')) if (/^(https?|mailto|tel):/.test(a.href) && !out.has(a.href)) out.set(a.href, name(a));
    return [...out].map(([u, t]) => (t ? t + ' | ' : '') + u);
  };

  const html = i => {
    const copy = document.implementation.createHTMLDocument('').importNode(i ? get(i) : document.documentElement, true);
    for (const e of [copy, ...copy.querySelectorAll('input')]) if (e.type === 'password' || /cc-|one-time|password/.test(e.autocomplete || '')) e.removeAttribute('value');
    return copy.outerHTML;
  };

  const forms = p => {
    const out = [], by = new Map();
    for (const e of document.querySelectorAll('input,select,textarea,button')) by.set(e.form, [...(by.get(e.form) || []), e]);
    for (const [f, list] of by) {
      if (!f && list.every(e => e.tagName === 'BUTTON')) continue;
      const a = k => f.getAttribute(k) || '';
      out.push(f ? `form ${clean(a('name') || a('id') || a('aria-label'))} ${(a('method') || 'get').toUpperCase()} ${new URL(a('action') || location.href, location.href).href}`.replace(/ +/g, ' ') : 'fields outside a form');
      for (const e of list) {
        const k = e.getAttribute('name');
        if (e.type === 'hidden') { out.push(` hidden name=${k}`); continue; }
        const r = role(e), n = name(e), i = again(e, r, n), more = [];
        Object.assign(els.get(i), { r, n });
        if (k) more.push('name=' + k);
        for (const x of ['type', 'pattern', 'min', 'max', 'maxlength', 'accept', 'autocomplete']) if (e.getAttribute(x) && e.tagName !== 'BUTTON') more.push(x + '=' + e.getAttribute(x));
        if (e.required) more.push('required');
        if (e.disabled) more.push('disabled');
        if (e.tagName === 'SELECT') more.push('options: ' + [...e.options].slice(0, 30).map(o => cut(clean(o.label), 30)).join(' | ') + (e.options.length > 30 ? ` | …${e.options.length - 30} more` : ''));
        out.push(` [${p}e${i} ${r}${n ? ' ' + n : ''}] ${more.join(' ')}`.trimEnd());
      }
    }
    return out;
  };
  const hush = i => { const e = get(i), c = e?.tagName === 'LABEL' && e.control ? e.control : e; if (c) { hushed.add(c); hidden.push(new WeakRef(c)); } };
  const hidden = [];
  const exposed = () => hidden.some(r => { const e = r.deref(); return e?.isConnected && e.value && e.type !== 'password' && seen(e); });

  const snap = o => {
    const m = !o.all && !o.on && modal();
    const root = o.on ? get(o.on) : m || document.body;
    if (!root) return { url: location.href, title: document.title, lines: [], modal: false, y: 0, h: 0, vh: innerHeight, sig: {} };
    const de = document.scrollingElement || document.documentElement;
    const start = o.main ? middle() : root;
    if (o.refs) reuse();
    const lines = walk(start, o);
    if (o.refs && !o.on) { prune(); twins(); }
    return { url: location.href, title: clean(document.title), lines, modal: !!m, y: Math.round(de.scrollTop), h: de.scrollHeight, vh: innerHeight, sig: document.body ? signals() : {} };
  };

  const all = () => {
    const out = [], m = modal();
    const rec = (n, ptr) => {
      if (n.nodeType !== 1 || SKIP.has(n.tagName)) return;
      const cs = getComputedStyle(n);
      if (cs.display === 'none') return;
      const r = n.getBoundingClientRect();
      if (cs.visibility === 'visible' && r.width > 0 && r.height > 0 && kind(n, cs, ptr)) out.push(n);
      const p = cs.cursor === 'pointer';
      if (n.shadowRoot) for (const k of n.shadowRoot.children) rec(k, p);
      if (n.tagName === 'SLOT') for (const k of n.assignedElements({ flatten: true })) rec(k, p);
      else for (const k of n.children) if (!n.shadowRoot) rec(k, p);
    };
    rec(m || document.body, false);
    return out;
  };

  const plain = want => {
    const out = [];
    const rec = n => {
      if (SKIP.has(n.tagName) || !clean(n.textContent).toLowerCase().includes(want)) return false;
      let hit = false;
      for (const k of n.children) if (rec(k)) hit = true;
      if (!hit && clean(n.innerText).toLowerCase() === want && seen(n) && n.getBoundingClientRect().width > 0) out.push(n), hit = true;
      return hit;
    };
    rec(modal() || document.body);
    return out;
  };

  const query = (sel, root) => {
    const m = /^(.*?):has-text\((["'])(.*?)\2\)(.*)$/.exec(sel);
    if (!m) return [...root.querySelectorAll(sel)];
    const has = [...root.querySelectorAll(m[1].trim() || '*')].filter(e => clean(e.innerText).toLowerCase().includes(m[3].toLowerCase()));
    const rest = m[4].trim(), inner = has.filter(e => !has.some(x => x !== e && e.contains(x)));
    return rest ? [...new Set(inner.flatMap(e => query(rest[0] === '>' ? ':scope ' + rest : rest, e)))] : inner;
  };

  const locate = (r, nm, css) => {
    const want = nm.toLowerCase(), list = all().filter(e => !r || role(e) === r);
    const names = list.map(e => name(e).toLowerCase());
    let hit = list.filter((_, i) => names[i] === want);
    if (!hit.length && want) hit = list.filter((_, i) => names[i].startsWith(want));
    if (!hit.length && want.length > 2) hit = list.filter((_, i) => names[i].includes(want));
    if (hit.length > 1) hit = hit.filter(e => !hit.some(x => x !== e && e.contains(x)));
    if (!hit.length && !r && /^[#.\[]|^[a-z]+[#.\[]|\s>\s|:[a-z-]+\(/i.test(nm)) try { hit = query(nm, document).filter(seen); } catch { }
    if (!hit.length && want && !ROLES.has(r)) hit = plain(want);
    if (hit.length !== 1 && css) {
      try { const c = document.querySelectorAll(css); if (c.length === 1 && (!hit.length ? !want : hit.includes(c[0]))) hit = [c[0]]; } catch { }
    }
    reuse();
    const out = hit.slice(0, 8).map(e => {
      const r = role(e), n = name(e), i = again(e, r, n);
      Object.assign(els.get(i), { r, n });
      return { id: i, d: r + ' "' + n + '"' };
    });
    pool = null;
    return out;
  };

  const get = i => {
    const e = els.get(i);
    if (!e) return null;
    const el = e.w.deref();
    if (el && el.isConnected && !(e.c && !alike(e.c, around(el)))) return el;
    if (e.r && e.n) {
      const same = all().filter(x => role(x) === e.r && name(x) === e.n);
      const hit = e.c ? best(same, x => alike(e.c, around(x))) : same.length === 1 ? same[0] : null;
      if (hit) { e.w = new WeakRef(hit); idOf.set(hit, i); return hit; }
    }
    return null;
  };

  const css = el => {
    const p = [];
    for (let e = el; e && e.nodeType === 1 && p.length < 8; e = e.parentElement) {
      if (e.id && !/\d{3,}|[:.]/.test(e.id)) { p.unshift('#' + CSS.escape(e.id)); break; }
      const s = e.parentElement ? [...e.parentElement.children].filter(x => x.tagName === e.tagName) : [e];
      p.unshift(e.tagName.toLowerCase() + (s.length > 1 ? `:nth-of-type(${s.indexOf(e) + 1})` : ''));
    }
    return p.join('>');
  };

  const about = el => {
    const c = el.tagName === 'LABEL' && el.control ? el.control : el;
    const f = c.form || c.closest('form');
    const q = s => !!(f && f.querySelector(s));
    const href = el.closest('a[href]')?.getAttribute('href') || '';
    return {
      role: role(el), name: name(el), tag: c.tagName, type: c.type || '', auto: c.autocomplete || '', css: css(el),
      nav: !!href && !/^(#|javascript:)/i.test(href), href: el.closest('a[href]')?.href || '',
      disabled: !!c.disabled || c.getAttribute('aria-disabled') === 'true',
      submit: !!f && ((c.tagName === 'BUTTON' && c.type === 'submit') || (c.tagName === 'INPUT' && /^(submit|image)$/.test(c.type))),
      card: q('[autocomplete^=cc-],[name*=cardnumber i],[name*=cvc i],[name*=cvv i]') || /cc-|cardnumber|cvc|cvv/i.test((c.autocomplete || '') + (c.name || '')),
      form: q('textarea,input[type=email],input[type=tel],input[type=file]'), edit: el.isContentEditable,
      checked: c.checked ?? (c.getAttribute('aria-checked') === 'true'),
      value: c.type === 'password' || hushed.has(c) ? '' : (c.value ?? (el.isContentEditable ? el.innerText : '')) + '',
    };
  };
  const info = i => { const el = get(i); return el ? about(el) : null; };

  const deep = (x, y) => {
    let e = document.elementFromPoint(x, y);
    while (e && e.shadowRoot) { const k = e.shadowRoot.elementFromPoint(x, y); if (!k || k === e) break; e = k; }
    return e;
  };
  const under = (a, b) => { for (let n = b; n; n = n.assignedSlot || n.parentNode || n.host) if (n === a) return true; return false; };
  const at = (x, y) => {
    const e = deep(x, y);
    if (!e) return null;
    for (let n = e; n && n.nodeType === 1; n = n.parentElement || n.getRootNode().host) if (kind(n, getComputedStyle(n), true)) return { id: id(n), ...about(n) };
    return { id: id(e), ...about(e) };
  };

  const frame = () => new Promise(r => { let d = 0; const f = () => d++ || r(); requestAnimationFrame(f); setTimeout(f, 60); });

  const point = async i => {
    let el = get(i);
    if (!el) return { gone: true };
    let last = null, cover = null;
    for (let t = 0; t < 25; t++) {
      if (!el.isConnected) { el = get(i); last = null; if (!el) return { gone: true }; }
      let box = el.getBoundingClientRect();
      if (box.width === 0 || box.height === 0) { await new Promise(r => setTimeout(r, 80)); cover = 'hidden'; continue; }
      const mx = box.left + box.width / 2, my = box.top + Math.min(box.height / 2, innerHeight / 2);
      if (t === 0 || t === 12 || my < 0 || my > innerHeight || mx < 0 || mx > innerWidth) {
        if (my < 60 || my > innerHeight - 60 || mx < 0 || mx > innerWidth || t === 12) el.scrollIntoView({ block: 'center', inline: 'nearest', behavior: 'instant' });
      }
      await frame();
      box = el.getBoundingClientRect();
      const key = [box.left, box.top, box.width, box.height].map(Math.round).join();
      if (key !== last) { last = key; continue; }
      const rects = [...el.getClientRects()].filter(r => r.width > 1 && r.height > 1).sort((a, b) => b.width * b.height - a.width * a.height).slice(0, 3);
      const targets = [el, ...(el.labels || [])];
      for (const r of rects.length ? rects : [box]) for (const [fx, fy] of [[.5, .5], [.25, .5], [.75, .5], [.5, .25], [.5, .75], [.08, .2]]) {
        const x = r.left + r.width * fx, y = r.top + r.height * fy;
        if (x < 0 || y < 0 || x >= innerWidth || y >= innerHeight) continue;
        const h = deep(x, y);
        if (h && targets.some(t => under(t, h))) return { x, y, w: box.width, h: box.height };
        if (h) cover = h;
      }
      if (t < 6) await new Promise(r => setTimeout(r, 80));
      else if (t > 14) break;
    }
    for (const l of el.labels || []) {
      const r = l.getBoundingClientRect(), x = r.left + r.width / 2, y = r.top + r.height / 2, h = r.width && deep(x, y);
      if (h && under(l, h)) return { x, y, w: r.width, h: r.height };
    }
    if (cover === 'hidden' || !cover) return { hidden: true };
    let c = cover;
    while (c.parentElement && c.parentElement !== document.body && !under(c.parentElement, el) && !c.id && !name(c)) c = c.parentElement;
    return { covered: (c.getAttribute('role') || c.tagName.toLowerCase()) + ' "' + cut(name(c), 60) + '"' };
  };

  let shot = null;
  const PRESS = ['pointerdown', 'mousedown', 'pointerup', 'mouseup', 'click'];
  const arm = i => {
    const a = { i, el: get(i), hit: false }, f = e => {
      if (a.hit) return;
      const t = e.composedPath()[0], now = get(i) || (a.el?.isConnected ? a.el : null);
      const ours = !!now && [now, now.control, ...(now.labels || [])].some(x => x && under(x, t));
      const inside = ours || (!!now && [...now.getClientRects()].some(r => e.clientX >= r.left && e.clientX <= r.right && e.clientY >= r.top && e.clientY <= r.bottom));
      if (e.type === 'pointerdown' && !inside) a.stop = true;
      if (a.stop) { e.preventDefault(); e.stopImmediatePropagation(); return; }
      if (e.type !== 'click') return;
      a.hit = ours || (!now && !a.el);
      if (!a.hit && !(now && under(t, now))) a.other = t;
    };
    shot?.off(); shot = a;
    a.off = () => PRESS.forEach(k => removeEventListener(k, f, true));
    PRESS.forEach(k => addEventListener(k, f, true));
  };
  const missed = () => {
    const a = shot;
    if (!a) return false;
    shot = null; a.off();
    if (a.stop) return 'moved';
    if (a.other && !a.el?.isConnected) return (a.other.closest?.('a,button,[role]') || a.other).tagName.toLowerCase() + ' "' + cut(name(a.other), 60) + '"';
    return !a.hit && !!a.el && !a.el.isConnected && !!get(a.i);
  };

  const focus = i => {
    const el = get(i); if (!el) return false;
    let host = el;
    while (host.isContentEditable && host.parentElement?.isContentEditable) host = host.parentElement;
    host.focus({ preventScroll: true });
    if (el.isContentEditable) getSelection().selectAllChildren(el); else if (el.select) el.select();
    const a = el.getRootNode().activeElement;
    return a === host || under(host, a);
  };
  const choose = (i, t) => {
    const el = get(i);
    if (!el || !focus(i)) return false;
    const list = [], w = document.createTreeWalker(el, 4);
    let all = '';
    while (w.nextNode()) { list.push([w.currentNode, all.length]); all += w.currentNode.data.replace(/\u00a0/g, ' '); }
    const at = all.indexOf(t);
    if (at < 0 || !t) return false;
    const spot = k => { const [n, s] = list.findLast(x => x[1] <= k); return [n, k - s]; };
    const r = document.createRange(), [a, x] = spot(at), [b, y] = spot(at + t.length - 1);
    r.setStart(a, x); r.setEnd(b, y + 1);
    const s = getSelection(); s.removeAllRanges(); s.addRange(r);
    return true;
  };
  const set = (i, v) => {
    const el = get(i); if (!el) return '';
    const p = el.tagName === 'TEXTAREA' ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
    Object.getOwnPropertyDescriptor(p, 'value').set.call(el, v);
    el.dispatchEvent(new Event('input', { bubbles: true })); el.dispatchEvent(new Event('change', { bubbles: true }));
    return el.value;
  };
  const pick = (i, v) => {
    const el = get(i), w = clean(v).toLowerCase(); if (!el || el.tagName !== 'SELECT') return { custom: true };
    const o = [...el.options], l = x => clean(x.label).toLowerCase();
    let m = o.filter(x => l(x) === w); if (!m.length) m = o.filter(x => x.value.toLowerCase() === w); if (!m.length) m = o.filter(x => l(x).includes(w));
    if (m.length !== 1) return { err: (m.length ? 'More than one option matches' : 'No option matches') + '. Options: ' + (m.length ? m : o).slice(0, 40).map(x => clean(x.label)).join(' | ') };
    if (m[0].disabled) return { err: 'That option is disabled.' };
    el.focus({ preventScroll: true });
    if (el.multiple) m[0].selected = true; else { Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value').set.call(el, m[0].value); el.selectedIndex = m[0].index; }
    el.dispatchEvent(new Event('input', { bubbles: true })); el.dispatchEvent(new Event('change', { bubbles: true }));
    return { ok: clean(el.selectedOptions[0]?.label) };
  };

  const quiet = (gap, max) => new Promise(done => {
    let t, end;
    const stop = () => { clearTimeout(t); clearTimeout(end); m.disconnect(); done(); };
    const m = new MutationObserver(() => { clearTimeout(t); t = setTimeout(stop, gap); });
    m.observe(document, { subtree: true, childList: true, attributes: true, characterData: true });
    t = setTimeout(stop, gap); end = setTimeout(stop, max);
  });

  const change = max => new Promise(done => {
    const m = new MutationObserver(() => stop()), t = setTimeout(() => stop(), max);
    const stop = () => { clearTimeout(t); m.disconnect(); done(); };
    m.observe(document, { subtree: true, childList: true, attributes: true, characterData: true });
  });
  const busy = () => [...document.querySelectorAll('[aria-busy=true],[role=progressbar]:not([aria-valuenow]),[class*=skeleton i],[class*=spinner i],[class*=loading i]')].slice(0, 60)
    .some(e => { const r = e.getBoundingClientRect(); return r.width > 4 && r.height > 4 && r.top < innerHeight && r.bottom > 0 && e.checkVisibility({ checkOpacity: true, checkVisibilityCSS: true }); });
  const idle = async max => { for (const end = Date.now() + max; Date.now() < end && busy();) await new Promise(r => setTimeout(r, 120)); };

  const enter = () => {
    let a = document.activeElement;
    while (a && a.shadowRoot && a.shadowRoot.activeElement) a = a.shadowRoot.activeElement;
    if (!a || a === document.body) return null;
    if (a.tagName === 'IFRAME') return { frame: id(a) };
    if (a.tagName === 'BUTTON' || (a.tagName === 'A' && a.href) || a.type === 'submit') return about(a);
    const big = a.tagName === 'TEXTAREA' || a.isContentEditable;
    for (let n = a.parentElement, d = 0; n && d < (big ? 8 : 0); n = n.parentElement, d++) {
      const b = [...n.querySelectorAll('button,[role=button],input[type=submit]')].find(x => seen(x) && /\b(send|post|reply|comment|tweet|publish|submit)\b/i.test(name(x)));
      if (b) return about(b);
    }
    const f = a.form;
    if (f && !big) { const b = f.querySelector('button[type=submit],button:not([type]),input[type=submit]'); if (b) return about(b); }
    return about(a);
  };

  const has = t => clean(document.body?.innerText).toLowerCase().includes(clean(t).toLowerCase());
  const box = i => { const el = get(i); if (!el) return null; el.scrollIntoView({ block: 'center', behavior: 'instant' }); const r = el.getBoundingClientRect(); return [r.left, r.top, r.width, r.height]; };
  const off = i => { const el = get(i); if (!el) return null; const r = el.getBoundingClientRect(); return [r.left + el.clientLeft, r.top + el.clientTop]; };
  const over = (i, x, y) => { const el = get(i), h = deep(x, y); return !h || !el || under(el, h) ? null : (h.getAttribute('role') || h.tagName.toLowerCase()) + ' "' + cut(name(h), 60) + '"'; };
  const see = i => { const el = get(i); if (el) { const r = el.getBoundingClientRect(); if (r.top < 0 || r.bottom > innerHeight) el.scrollIntoView({ block: 'nearest', behavior: 'instant' }); } };
  const ready = i => { const el = get(i); return !!el && seen(el) && !el.disabled && el.getAttribute('aria-disabled') !== 'true'; };
  const size = () => document.body.innerText.length + ':' + document.scrollingElement.scrollHeight;
  const scroll = async (i, by, side, part) => {
    let el = i ? get(i) : null;
    const rolls = e => side ? e.scrollWidth > e.clientWidth + 4 && /auto|scroll/.test(getComputedStyle(e).overflowX) : e.scrollHeight > e.clientHeight + 4 && /auto|scroll/.test(getComputedStyle(e).overflowY);
    if (el && !rolls(el)) {
      const inside = [...el.querySelectorAll('*')].filter(rolls);
      if (inside.length === 1) el = inside[0];
    }
    while (el && !rolls(el)) el = el.parentElement;
    el ||= document.scrollingElement;
    const root = el === document.scrollingElement, k = side ? 'scrollLeft' : 'scrollTop';
    const view = side ? (root ? innerWidth : el.clientWidth) : root ? innerHeight : el.clientHeight, full = side ? el.scrollWidth : el.scrollHeight, was = el[k];
    el.scrollTo({ [side ? 'left' : 'top']: part ? by * (full - view) : was + by * view, behavior: 'instant' });
    await Promise.race([new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r))), new Promise(r => setTimeout(r, 1000))]);
    return { moved: Math.round(el[k] - was), root, at: Math.floor(el[k] / view) + 1, of: Math.ceil(full / view) };
  };

  globalThis.__v = { id, snap, locate, info, point, focus, set, pick, quiet, enter, has, box, off, over, see, scroll, ready, size, at, node: get, signals, change, idle, arm, missed, choose, markdown, extract, meta, links, html, forms, hush, exposed };
})()
