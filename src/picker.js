// Drawn over the page being designed, on an HTML <canvas>: point at parts, click or drag a box to
// select them, and it reports what was picked. Runs inside that page with no Corral permissions.
// Plain JS because src-tauri/src/canvas.rs injects this file as it is.
export function corralPicker(win, report) {
  const doc = win.document;
  const MAX = 12;
  // An SVG opened on its own has no <body> and makes plain XML elements unless told otherwise.
  const root = doc.body ?? doc.documentElement;
  const make = (tag) => doc.createElementNS("http://www.w3.org/1999/xhtml", tag);
  const host = make("div");
  host.setAttribute("data-corral", "");
  host.style.cssText = "all:initial;position:fixed;inset:0;z-index:2147483647;pointer-events:none;";
  const cv = make("canvas");
  cv.style.cssText = "position:absolute;inset:0;width:100%;height:100%;";
  host.attachShadow({ mode: "closed" }).appendChild(cv);
  const g = cv.getContext("2d");
  // Off to begin with: the page works as usual until you ask to select. Holding ⌥ selects meanwhile.
  let on = false, held = false, hover = null, sel = [], flash = null, down = null, box = null, raf = 0, timer = 0;
  const queue = [];

  const clip = (s, n) => (s.length > n ? s.slice(0, n) + "…" : s);
  const text = (el) => clip((el.innerText ?? el.textContent ?? "").replace(/\s+/g, " ").trim(), 140);
  const mine = (el) => el === host || el === doc.documentElement || el === doc.body;
  const visible = (el) => { const r = el.getBoundingClientRect(); return r.width > 1 && r.height > 1 && win.getComputedStyle(el).visibility !== "hidden"; };

  // One message at a time: each is a navigation the app catches, and two at once would cancel out.
  const send = (m) => {
    const i = queue.findIndex((x) => x.type === m.type);
    if (i >= 0) queue.splice(i, 1);
    queue.push(m);
    if (!timer) timer = win.setInterval(() => { const n = queue.shift(); if (n) report(n); else { win.clearInterval(timer); timer = 0; } }, 90);
  };

  const selector = (el) => {
    const parts = [];
    for (let e = el; e && e.nodeType === 1 && e !== doc.documentElement; e = e.parentElement) {
      const id = e.id && /^[A-Za-z][\w-]*$/.test(e.id) && doc.querySelectorAll("#" + e.id).length === 1;
      if (id) { parts.unshift("#" + e.id); break; }
      let p = e.localName.replace(/[^\w-]/g, "\\$&");
      const cls = [...e.classList].filter((c) => /^[A-Za-z][\w-]*$/.test(c)).slice(0, 2);
      if (cls.length) p += "." + cls.join(".");
      const same = e.parentElement ? [...e.parentElement.children].filter((x) => x.matches(p)) : [];
      if (same.length > 1) p += `:nth-child(${[...e.parentElement.children].indexOf(e) + 1})`;
      parts.unshift(p);
      if (doc.querySelectorAll(parts.join(" > ")).length === 1) break;
    }
    return parts.join(" > ");
  };

  // Which component drew it, when the page is a React, Vue or Svelte dev build.
  const source = (el) => {
    try {
      const k = Object.keys(el).find((x) => x.startsWith("__reactFiber$"));
      const names = [];
      let at = null;
      for (let f = k && el[k], n = 0; f && n < 60 && names.length < 3; f = f.return, n++) {
        const s = f._debugSource;
        if (s?.fileName && !at) at = `${s.fileName}:${s.lineNumber}`;
        const name = typeof f.type === "function" ? f.type.displayName || f.type.name : "";
        if (name && name.length > 1) names.push(name);
      }
      const vue = el.__vueParentComponent?.type?.__file;
      const sv = el.__svelte_meta?.loc;
      return { component: names.reverse().join(" › "), source: at ?? vue ?? (sv ? `${sv.file}:${sv.line}` : "") };
    } catch { return { component: "", source: "" }; }
  };

  // ---- colour contrast ----
  const rgba = (c) => { const m = /rgba?\(([^)]+)\)/.exec(c); if (!m) return null; const p = m[1].split(/[\s,/]+/).filter(Boolean).map(parseFloat); return [p[0], p[1], p[2], p[3] ?? 1]; };
  const over = (a, b) => [0, 1, 2].map((i) => a[i] * a[3] + b[i] * (1 - a[3])).concat(1);
  const lum = (c) => { const f = (v) => { v /= 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; }; return 0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2]); };
  // null when a picture, gradient or unknown colour is behind it: no guessing.
  const behind = (el) => {
    const layers = [];
    for (let e = el; e; e = e.parentElement) {
      const s = win.getComputedStyle(e);
      if (s.backgroundImage !== "none") return null;
      const c = rgba(s.backgroundColor);
      if (!c) return null;
      if (c[3] > 0) layers.push(c);
      if (c[3] >= 1) break;
    }
    return layers.reduceRight((b, a) => over(a, b), [255, 255, 255, 1]);
  };
  const contrast = (el) => {
    const bg = behind(el), fg = rgba(win.getComputedStyle(el).color);
    if (!bg || !fg) return null;
    const [a, b] = [lum(over(fg, bg)), lum(bg)].sort((x, y) => y - x);
    return (a + 0.05) / (b + 0.05);
  };

  const CONTROL = "a[href],button,input:not([type=hidden]),select,textarea,[role=button],[role=link],[role=checkbox],[role=switch],[role=tab]";
  const named = (el) => {
    const by = (el.getAttribute("aria-labelledby") ?? "").split(/\s+/).filter(Boolean).map((i) => doc.getElementById(i)?.textContent ?? "").join("");
    return !!(el.getAttribute("aria-label") || by || el.getAttribute("title") || el.labels?.length || (el.textContent ?? "").trim() || el.querySelector("img[alt]:not([alt='']),svg title") || (["submit", "button", "reset"].includes(el.type) && el.value) || (el.type === "image" && el.alt));
  };
  const issues = (el) => {
    const out = [], r = el.getBoundingClientRect(), s = win.getComputedStyle(el);
    const own = [...el.childNodes].some((n) => n.nodeType === 3 && n.textContent.trim());
    if (own) {
      const size = parseFloat(s.fontSize), big = size >= 24 || (size >= 18.66 && parseInt(s.fontWeight) >= 700), c = contrast(el);
      if (c != null && c < (big ? 3 : 4.5)) out.push(`Low contrast: ${c.toFixed(1)}:1, needs ${big ? 3 : 4.5}:1`);
      if (size < 11) out.push(`Tiny text: ${Math.round(size * 10) / 10}px`);
      if (s.overflow === "hidden" && s.textOverflow !== "ellipsis" && el.scrollWidth > el.clientWidth + 2) out.push("Text is cut off");
    }
    if (el.matches(CONTROL)) {
      if (!named(el)) out.push("No label for screen readers");
      const inline = el.localName === "a" && s.display === "inline";
      if (!inline && (r.width < 24 || r.height < 24)) out.push(`Small target: ${Math.round(r.width)}×${Math.round(r.height)}px, needs 24×24`);
    }
    if (el.localName === "img" && !el.hasAttribute("alt")) out.push("Image has no alt text");
    return out;
  };

  const KEYS = ["color", "background-color", "font-family", "font-size", "font-weight", "line-height", "letter-spacing", "padding", "margin", "gap", "display", "border", "border-radius", "box-shadow"];
  const DULL = new Set(["none", "normal", "0px", "auto", "rgba(0, 0, 0, 0)", "0px none rgb(0, 0, 0)"]);
  const styles = (el, keys = KEYS) => { const s = win.getComputedStyle(el); return keys.map((k) => [k, s.getPropertyValue(k)]).filter(([, v]) => v && !DULL.has(v)).map(([k, v]) => `${k}: ${clip(v, 120)}`).join("; "); };
  // Markup without scripts, typed-in values or long data: URIs.
  const markup = (el, n) => {
    const c = el.cloneNode(true);
    for (const x of c.querySelectorAll("script,noscript,style,link,template,[data-corral]")) x.remove();
    for (const x of [c, ...c.querySelectorAll("*")]) {
      if (x.matches("input,textarea,option")) { x.removeAttribute("value"); if (x.localName === "textarea") x.textContent = ""; }
      for (const a of [...x.attributes]) if (a.value.startsWith("data:") || a.name.startsWith("on")) x.setAttribute(a.name, a.value.slice(0, 24));
    }
    return clip(c.outerHTML.replace(/\s+/g, " "), n);
  };
  const describe = (el, i) => {
    const r = el.getBoundingClientRect();
    const seen = [];
    for (const k of el.querySelectorAll("*")) { if (seen.length >= 24) break; if (visible(k)) seen.push(k); }
    const kids = seen.map((k) => `${k.localName}${k.classList[0] ? "." + k.classList[0] : ""} { ${styles(k, ["color", "background-color", "font-size", "font-weight", "padding", "border-radius", "display"])} }`);
    const bg = behind(el);
    return {
      n: i + 1, selector: selector(el), tag: el.localName, text: text(el), width: Math.round(r.width), height: Math.round(r.height),
      ...source(el), styles: styles(el), inner: clip(kids.join("\n"), 4000), html: markup(el, 6000), issues: issues(el),
      backdrop: bg ? `rgb(${bg.slice(0, 3).map(Math.round).join(", ")})` : "", font: win.getComputedStyle(el).fontFamily,
    };
  };
  const tell = () => send({ type: "selection", items: sel.map(describe) });

  // ---- drawing ----
  let quiet = 0, u = 1; // u: how much bigger to draw labels when the page is drawn smaller
  const draw = () => {
    raf = 0;
    const d = win.devicePixelRatio || 1, w = win.innerWidth, h = win.innerHeight;
    if (cv.width !== Math.round(w * d) || cv.height !== Math.round(h * d)) { cv.width = Math.round(w * d); cv.height = Math.round(h * d); }
    g.setTransform(d, 0, 0, d, 0, 0);
    g.clearRect(0, 0, w, h);
    if (quiet) return;
    const ring = (el, color, fill) => { const r = el.getBoundingClientRect(); g.fillStyle = fill; g.strokeStyle = color; g.lineWidth = 2; g.fillRect(r.left, r.top, r.width, r.height); g.strokeRect(r.left - 1, r.top - 1, r.width + 2, r.height + 2); return r; };
    const tag = (s, x, y, color) => { g.font = `600 ${11 * u}px system-ui, sans-serif`; const tw = g.measureText(s).width + 10 * u; x = Math.max(0, Math.min(x, w - tw)); y = Math.max(0, Math.min(y, h - 18 * u)); g.fillStyle = color; g.fillRect(x, y, tw, 18 * u); g.fillStyle = "#fff"; g.fillText(s, x + 5 * u, y + 13 * u); };
    // The number sits beside the part where it covers nothing, else in its own corner.
    const badge = (el, r, s, w, h, taken) => {
      const c = 10 * u, gap = 3 * u + c, half = Math.min(r.height / 2, c + 1);
      const spots = [[r.left - gap, r.top + half], [r.right + gap, r.top + half], [r.right - c, r.top - gap], [r.left + c, r.bottom + gap]];
      const free = ([x, y]) => x >= c && y >= c && x <= w - c && y <= h - c && !taken.some(([a, b]) => Math.hypot(a - x, b - y) < c * 2);
      const empty = ([x, y]) => [[x, y], [x - c, y], [x + c, y]].every(([a, b]) => { const o = doc.elementFromPoint(a, b); return !o || (o !== el && o.contains(el)); });
      const [x, y] = spots.find((p) => free(p) && empty(p)) ?? [[r.right - c - 3 * u, r.top + c + 3 * u], [r.left + c + 3 * u, r.top + c + 3 * u]].find(free) ?? spots.find(free) ?? [r.right - c, r.top + c];
      taken.push([x, y]);
      g.beginPath(); g.arc(x, y, c, 0, Math.PI * 2); g.fillStyle = "#3f6bff"; g.fill(); g.strokeStyle = "#fff"; g.lineWidth = 1.5 * u; g.stroke();
      g.font = `600 ${(s.length > 1 ? 10 : 11) * u}px system-ui, sans-serif`; g.fillStyle = "#fff"; g.textAlign = "center"; g.textBaseline = "middle";
      g.fillText(s, x, y + 0.5 * u);
      g.textAlign = "start"; g.textBaseline = "alphabetic";
    };
    sel = sel.filter((e) => e.isConnected);
    const taken = [];
    // While you use the page the outline stays, but nothing is tinted.
    sel.forEach((el, i) => { const r = ring(el, "#3f6bff", on ? "#3f6bff1a" : "#0000"); badge(el, r, String(i + 1), w, h, taken); });
    if (flash?.isConnected) ring(flash, "#f0a132", "#f0a13233");
    if (hover?.isConnected && !sel.includes(hover) && !box) {
      const r = ring(hover, "#3f6bff99", "#3f6bff12");
      tag(`${hover.localName}${hover.classList[0] ? "." + clip(hover.classList[0], 24) : ""}  ${Math.round(r.width)}×${Math.round(r.height)}`, r.left - 1, r.bottom + 2, "#1c1c22");
    }
    if (box) { g.fillStyle = "#3f6bff1f"; g.strokeStyle = "#3f6bff"; g.lineWidth = 1; g.fillRect(box.x, box.y, box.w, box.h); g.strokeRect(box.x + 0.5, box.y + 0.5, box.w, box.h); }
  };
  const redraw = () => { if (!raf) raf = win.requestAnimationFrame(draw); };

  const at = (e) => { const el = doc.elementsFromPoint(e.clientX, e.clientY).find((x) => !mine(x)), svg = el?.closest("svg"); return (svg && !mine(svg) ? svg : el) ?? null; };
  const toggle = (el) => { sel = sel.includes(el) ? sel.filter((x) => x !== el) : [...sel, el].slice(-MAX); tell(); redraw(); };
  // The biggest parts that lie wholly inside the box, not all their children too.
  const inside = (b) => {
    const all = [...root.querySelectorAll("*")].filter((el) => { if (mine(el) || !visible(el)) return false; const r = el.getBoundingClientRect(); return r.left >= b.x && r.top >= b.y && r.right <= b.x + b.w && r.bottom <= b.y + b.h; });
    const set = new Set(all);
    return all.filter((el) => !set.has(el.parentElement)).slice(0, MAX);
  };
  const stop = (e) => { e.preventDefault(); e.stopImmediatePropagation(); };
  const listen = (t, f) => win.addEventListener(t, (e) => { if (on || held) f(e); }, { capture: true, passive: false });
  const mode = (v) => { on = !!v; held = false; hover = down = box = null; redraw(); };
  win.addEventListener("pointerdown", (e) => { held = e.altKey; }, true);
  win.addEventListener("pointermove", (e) => { if (!on && !held) { const h = e.altKey ? at(e) : null; if (h !== hover) { hover = h; redraw(); } } }, true);
  win.addEventListener("keyup", (e) => { if (e.key === "Alt" && !on && !held && hover) { hover = null; redraw(); } }, true);
  listen("pointerdown", (e) => { stop(e); if (e.button === 0) down = { x: e.clientX, y: e.clientY }; });
  listen("pointermove", (e) => {
    if (down) {
      const w = Math.abs(e.clientX - down.x), h = Math.abs(e.clientY - down.y);
      if (box || w + h > 8) box = { x: Math.min(e.clientX, down.x), y: Math.min(e.clientY, down.y), w, h };
    } else hover = at(e);
    redraw();
  });
  listen("pointerup", (e) => {
    stop(e);
    if (box) { const got = inside(box); if (got.length) { sel = [...new Set([...sel, ...got])].slice(-MAX); tell(); } }
    else if (down) { const el = at(e); if (el) toggle(el); }
    down = box = null;
    if (!on) hover = null;
    // The click that follows is part of this one.
    win.setTimeout(() => { held = false; }, 50);
    redraw();
  });
  listen("pointercancel", () => { down = box = null; held = false; redraw(); });
  for (const t of ["click", "mousedown", "mouseup", "dblclick", "auxclick", "contextmenu", "submit", "dragstart"]) listen(t, stop);
  listen("keydown", (e) => {
    if (e.key === "Escape") { stop(e); if (sel.length) { sel = []; tell(); redraw(); } else { mode(false); send({ type: "mode", on: false }); } }
    else if (e.key === "ArrowUp" && sel.length) { const p = sel[sel.length - 1].parentElement; if (p && !mine(p)) { stop(e); sel = [...sel.slice(0, -1).filter((x) => x !== p), p]; tell(); redraw(); } }
  });
  win.addEventListener("pointerout", (e) => { if (!e.relatedTarget) { hover = null; redraw(); } }, true);
  win.addEventListener("scroll", redraw, { capture: true, passive: true });
  win.addEventListener("resize", redraw);

  const find = (s) => { try { return doc.querySelector(s); } catch { return null; } };
  const audit = () => {
    const out = [];
    for (const el of root.querySelectorAll("*")) {
      if (out.length >= 60) break;
      if (el === host || !visible(el)) continue;
      for (const what of issues(el)) out.push({ what, selector: selector(el), text: clip(text(el), 60) });
    }
    if (doc.body && !doc.documentElement.lang) out.push({ what: "The page doesn't say its language", selector: "html", text: "" });
    if (doc.documentElement.scrollWidth > win.innerWidth + 2) out.push({ what: "The page scrolls sideways at this width", selector: "html", text: "" });
    send({ type: "audit", issues: out });
  };
  const whole = () => ({ url: win.location.href, title: doc.title, page: markup(root, 40000) + "\n" + styles(root) });
  // Many sites change page without loading one.
  let was = "";
  const look = () => { was = win.location.href; send({ type: "page", ...whole() }); };
  win.setInterval(() => { if (was && was !== win.location.href && !doc.hidden) look(); }, 700);
  // Corral's own page of all screens says which you opened or chose.
  win.addEventListener("corral-board", (e) => { if (e.detail?.type === "board" || e.detail?.type === "chosen") send({ type: e.detail.type, file: e.detail.file, files: e.detail.files }); });
  doc.documentElement.appendChild(host);
  return Object.freeze({
    ready: () => { was = win.location.href; send({ type: "ready", ...whole() }); redraw(); },
    mode,
    look,
    clear: () => { sel = []; tell(); redraw(); },
    remove: (i) => { sel = sel.filter((_, j) => j !== i); tell(); redraw(); },
    show: (i) => { sel[i]?.scrollIntoView({ block: "center", behavior: "smooth" }); redraw(); },
    restore: (list) => { const add = list.map(find).filter((e) => e && !mine(e)); sel = [...new Set([...sel, ...add])].slice(-MAX); add[0]?.scrollIntoView({ block: "center" }); flash = null; tell(); redraw(); },
    // Clears the outlines for a picture of the page, and says where to take it.
    drawnAt: (k) => { u = k > 0 ? 1 / k : 1; redraw(); },
    still: (s, top) => {
      win.clearTimeout(quiet);
      quiet = win.setTimeout(() => { quiet = 0; redraw(); }, 2500);
      if (top != null) win.scrollTo({ top, behavior: "instant" });
      const el = s && find(s);
      if (el) { const r = el.getBoundingClientRect(); if (r.top < 0 || r.bottom > win.innerHeight) el.scrollIntoView({ block: r.height > win.innerHeight ? "start" : "center", behavior: "instant" }); }
      draw();
      const r = el ? el.getBoundingClientRect() : { left: 0, top: 0, right: win.innerWidth, bottom: win.innerHeight };
      const x = Math.max(0, r.left), y = Math.max(0, r.top);
      return { x, y, w: Math.min(win.innerWidth, r.right) - x, h: Math.min(win.innerHeight, r.bottom) - y, top: win.scrollY, vw: win.innerWidth };
    },
    loud: () => { win.clearTimeout(quiet); quiet = 0; redraw(); },
    audit,
  });
}
