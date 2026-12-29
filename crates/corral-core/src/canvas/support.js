// Draws a Claude Design screen (.dc.html) without claude.ai: the page's own <x-dc> markup, with its
// {{ holes }}, <sc-for>, <sc-if> and <dc-import>, filled in by the class in its text/x-dc script.
// Loaded after React, in the page's head, wherever a screen asks for ./support.js.
(() => {
  if (window.__dc) return;
  window.__dc = true;
  const R = window.React, h = R.createElement;
  const hide = document.createElement("style");
  hide.textContent = "x-dc{display:none}";
  document.head.appendChild(hide);

  // ---- reading the markup ----
  // Not the browser's parser: that one moves <sc-for> out of tables and forgets capitals in names.
  const VOID = new Set(["area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track", "wbr"]);
  const RAW = new Set(["style", "script", "textarea", "title"]);
  const area = document.createElement("textarea");
  const plain = (s) => { if (!s.includes("&")) return s; area.innerHTML = s; return area.value; };
  function parse(src) {
    const top = { kids: [] }, open = [top];
    const add = (n) => open[open.length - 1].kids.push(n);
    let i = 0;
    while (i < src.length) {
      const lt = src.indexOf("<", i);
      if (lt < 0) { add(plain(src.slice(i))); break; }
      if (lt > i) add(plain(src.slice(i, lt)));
      if (src.startsWith("<!--", lt)) { const e = src.indexOf("-->", lt + 4); i = e < 0 ? src.length : e + 3; continue; }
      if (src[lt + 1] === "!") { const e = src.indexOf(">", lt); i = e < 0 ? src.length : e + 1; continue; }
      const end = /^<\/([A-Za-z][^\s>]*)\s*>/.exec(src.slice(lt, lt + 200));
      if (end) {
        const at = open.findLastIndex((n) => n.tag === end[1]);
        if (at > 0) open.length = at;
        i = lt + end[0].length;
        continue;
      }
      const name = /^<([A-Za-z][^\s/>]*)/.exec(src.slice(lt, lt + 200));
      if (!name) { add("<"); i = lt + 1; continue; }
      const node = { tag: name[1], at: [], kids: [] };
      i = lt + name[0].length;
      const attr = /\s*(?:(\/?>)|([^\s=/>]+)(?:\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+)))?|\/)/y;
      let closed = false;
      for (;;) {
        attr.lastIndex = i;
        const m = attr.exec(src);
        if (!m) { i = src.length; break; }
        i = attr.lastIndex;
        if (m[1]) { closed = m[1] === "/>"; break; }
        if (m[2]) { const v = m[3] ?? m[4] ?? m[5]; node.at.push([m[2], v == null ? true : plain(v)]); }
      }
      add(node);
      if (RAW.has(node.tag.toLowerCase())) {
        const e = src.toLowerCase().indexOf("</" + node.tag.toLowerCase(), i), to = e < 0 ? src.length : e;
        node.kids.push(node.tag === "textarea" || node.tag === "title" ? plain(src.slice(i, to)) : src.slice(i, to));
        i = e < 0 ? src.length : src.indexOf(">", e) + 1 || src.length;
      } else if (!closed && !VOID.has(node.tag.toLowerCase())) open.push(node);
    }
    return top.kids;
  }

  // ---- {{ holes }} ----
  const look = (path, scope) => {
    const p = path.trim();
    if (/^(true|false|null|undefined)$/.test(p)) return { true: true, false: false, null: null }[p];
    if (/^-?\d+(\.\d+)?$/.test(p)) return Number(p);
    if (/^(["']).*\1$/.test(p)) return p.slice(1, -1);
    return p.split(".").reduce((o, k) => (o == null ? undefined : o[k]), scope);
  };
  const fill = (s, scope) => {
    if (s === true || !s.includes("{{")) return s;
    const whole = /^\s*\{\{([^{}]*)\}\}\s*$/.exec(s);
    return whole ? look(whole[1], scope) : s.replace(/\{\{([^{}]*)\}\}/g, (_, p) => { const v = look(p, scope); return v == null || v === false ? "" : String(v); });
  };
  const words = (s, scope) => {
    if (!s.includes("{{")) return [s];
    return s.split(/(\{\{[^{}]*\}\})/).filter(Boolean).map((p) => {
      if (!p.startsWith("{{")) return p;
      const v = look(p.slice(2, -2), scope);
      return typeof v === "boolean" || v == null ? null : typeof v === "object" && !R.isValidElement(v) && !Array.isArray(v) ? String(v) : v;
    });
  };

  // ---- drawing ----
  const NAMES = { class: "className", for: "htmlFor", tabindex: "tabIndex", readonly: "readOnly", maxlength: "maxLength", autocomplete: "autoComplete", autofocus: "autoFocus", colspan: "colSpan", rowspan: "rowSpan", contenteditable: "contentEditable", spellcheck: "spellCheck", srcset: "srcSet", crossorigin: "crossOrigin" };
  const YES = new Set(["disabled", "checked", "readOnly", "required", "multiple", "open", "hidden", "autoFocus", "controls", "loop", "muted", "autoPlay", "selected", "playsInline"]);
  const camel = (s) => s.replace(/-([a-z])/g, (_, c) => c.toUpperCase());
  const element = (n, scope, key) => {
    const props = { key };
    let css = null, ref = null;
    for (const [k, raw] of n.at) {
      if (k.startsWith("hint-")) continue;
      let v = fill(raw, scope);
      const name = NAMES[k] ?? k;
      if (name === "style" && typeof v === "string") { css = v; continue; }
      if (name === "ref") { ref = v; continue; }
      if (/^on[A-Z]/.test(name)) { if (typeof v === "function") props[name] = v; continue; }
      if (YES.has(name)) v = v === "" || v === "true" ? true : v === "false" ? false : v;
      props[name] = v;
    }
    // A field nothing listens to can still be typed in.
    if (!props.onChange && !props.onInput) {
      if ("value" in props && /^(input|textarea|select)$/.test(n.tag) && !/^(button|submit|reset|checkbox|radio|hidden)$/.test(props.type ?? "")) { props.defaultValue = props.value ?? ""; delete props.value; }
      if ("checked" in props) { props.defaultChecked = !!props.checked; delete props.checked; }
    }
    // As written, so "all: unset", "!important" and the order of rules all count.
    if (css != null || ref) props.ref = (el) => {
      if (typeof ref === "function") ref(el); else if (ref) ref.current = el;
      if (el && css != null && el.__css !== css) { el.style.cssText = css; el.__css = css; }
    };
    if (n.tag === "style" || n.tag === "script") return n.tag === "script" ? null : h("style", { key, dangerouslySetInnerHTML: { __html: n.kids.join("") } });
    if (n.tag === "textarea") { if (!("value" in props) && !("defaultValue" in props)) props.defaultValue = String(fill(n.kids.join(""), scope) ?? ""); return h("textarea", props); }
    return VOID.has(n.tag.toLowerCase()) ? h(n.tag, props) : h(n.tag, props, ...draw(n.kids, scope));
  };
  const get = (n, name) => n.at.find(([k]) => k === name)?.[1];
  const draw = (kids, scope) => kids.flatMap((n, i) => {
    if (typeof n === "string") return words(n, scope);
    if (n.tag === "helmet") return [];
    if (n.tag === "sc-if") return fill(get(n, "value") ?? "", scope) ? [h(R.Fragment, { key: i }, ...draw(n.kids, scope))] : [];
    if (n.tag === "sc-for") {
      const list = fill(get(n, "list") ?? "", scope), as = get(n, "as") ?? "item";
      return [h(R.Fragment, { key: i }, ...(Array.isArray(list) ? list : []).map((item, x) => h(R.Fragment, { key: x }, ...draw(n.kids, { ...scope, [as]: item, $index: x }))))];
    }
    if (n.tag === "dc-import") {
      const data = {};
      for (const [k, v] of n.at) if (k !== "name" && !k.startsWith("hint-")) data[camel(k)] = fill(v, scope);
      return [h(Import, { key: i, name: String(fill(get(n, "name") ?? "", scope)), size: get(n, "hint-size"), data })];
    }
    return [element(n, scope, i)];
  });

  /** What a screen's class extends. The same shape as a React component, without render(). */
  class DCLogic {
    constructor(props) { this.props = props ?? {}; this.state = {}; }
    setState(next, done) { this.__host?.change(next, done); }
    forceUpdate(done) { this.__host?.forceUpdate(done); }
    renderVals() { return {}; }
  }
  class Screen extends R.Component {
    constructor(p) {
      super(p);
      this.l = new p.dc.Logic(p.data);
      this.l.props = p.data;
      this.l.state ??= {};
      this.l.__host = this;
    }
    change(next, done) {
      const l = this.l, add = typeof next === "function" ? next(l.state, l.props) : next;
      if (add) l.state = { ...l.state, ...add };
      this.forceUpdate(done);
    }
    componentDidMount() { this.l.componentDidMount?.(); }
    componentDidUpdate(was) { this.l.componentDidUpdate?.(was.data, this.l.state); }
    componentWillUnmount() { this.l.componentWillUnmount?.(); }
    render() {
      this.l.props = this.props.data;
      return h(R.Fragment, null, ...draw(this.props.dc.kids, { ...this.props.dc.defaults, ...this.props.data, ...this.l.renderVals() }));
    }
  }

  // ---- files ----
  const seen = new Set();
  const read = (text) => {
    const from = text.search(/<x-dc[\s>]/), a = text.indexOf(">", from) + 1, b = text.lastIndexOf("</x-dc>");
    if (from < 0 || b < a) throw new Error("no design in this file");
    const kids = parse(text.slice(a, b)), s = /<script\b([^>]*(?:'[^']*'|"[^"]*")*[^>]*\bdata-dc-script\b(?:'[^']*'|"[^"]*"|[^>'"])*)>([\s\S]*?)<\/script>/i.exec(text.slice(b));
    const defaults = {};
    if (s) {
      const raw = parse(`<i ${s[1]}></i>`)[0].at.find(([k]) => k === "data-props")?.[1];
      try { for (const [k, v] of Object.entries(JSON.parse(raw ?? "{}"))) if (!k.startsWith("$") && v && "default" in v) defaults[k] = v.default; } catch { /* no defaults then */ }
    }
    // Fonts and page basics, once each. Imported screens bring theirs too.
    const heads = [];
    const walk = (l) => l.forEach((n) => { if (typeof n !== "string") { if (n.tag === "helmet") heads.push(...n.kids); else walk(n.kids); } });
    walk(kids);
    for (const n of heads) {
      if (typeof n === "string" || !/^(link|style|meta|title)$/.test(n.tag)) continue;
      const el = document.createElement(n.tag);
      for (const [k, v] of n.at) el.setAttribute(k, v === true ? "" : v);
      if (n.kids.length) el.textContent = n.kids.join("");
      if (!seen.has(el.outerHTML)) { seen.add(el.outerHTML); document.head.appendChild(el); }
    }
    const Logic = s?.[2].trim() ? new Function("DCLogic", "React", `${s[2]}\n;return Component;`)(DCLogic, R) : DCLogic;
    return { kids, defaults, Logic };
  };
  const files = new Map();
  const file = (url) => { if (!files.has(url)) files.set(url, fetch(url).then((r) => { if (!r.ok) throw new Error("file missing"); return r.text(); }).then(read)); return files.get(url); };
  function Import({ name, size, data }) {
    const [dc, set] = R.useState(null);
    R.useEffect(() => { let on = true; file(new URL(`${name}.dc.html`, location.href.split(/[?#]/)[0]).href).then((d) => on && set(d), () => {}); return () => { on = false; }; }, [name]);
    const [width, height] = String(size ?? "").split(",");
    return dc ? h(Screen, { dc, data }) : h("div", { style: { width, height } });
  }
  class Safe extends R.Component {
    constructor(p) { super(p); this.state = { bad: false }; }
    static getDerivedStateFromError() { return { bad: true }; }
    render() { return this.state.bad ? sorry() : this.props.children; }
  }
  const sorry = () => h("p", { style: { font: "15px system-ui", padding: 24, color: "#777" } }, "This screen couldn't be drawn here. Open it live to see it.");

  const start = () => {
    const at = document.createElement("div");
    at.id = "dc-root";
    const was = document.querySelector("x-dc");
    if (was) was.replaceWith(at); else document.body.prepend(at);
    const root = window.ReactDOM.createRoot(at);
    file(location.href.split(/[?#]/)[0]).then((dc) => root.render(h(Safe, null, h(Screen, { dc, data: {} }))), () => root.render(sorry()));
  };
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", start); else start();
})();
