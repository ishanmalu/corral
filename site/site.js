(() => {
  const $ = (s, r = document) => r.querySelector(s), $$ = (s, r = document) => [...r.querySelectorAll(s)];
  const root = document.documentElement, RM = matchMedia('(prefers-reduced-motion: reduce)').matches;

  // Corral's own pixel marks, the same ones as in the app (src/Logo.tsx)
  const G = {
    claude: ['..#######..', '..#.###.#..', '###########', '###########', '..#######..', '..#.#.#.#..', '..#.#.#.#..'],
    openai: ['..#####..', '.##...##.', '##..#..##', '#..###..#', '#.##.##.#', '#..###..#', '##..#..##', '.##...##.', '..#####..'],
    gemini: ['....#....', '....#....', '...###...', '..#####..', '#########', '..#####..', '...###...', '....#....', '....#....'],
    openrouter: ['.........', '.#...#...', '..#...#..', '...#...#.', '....#...#', '...#...#.', '..#...#..', '.#...#...', '.........'],
    ollama: ['..#...#..', '..#...#..', '.#######.', '##.###.##', '#########', '####.####', '.#######.', '.#######.', '..##.##..'],
    kimi: ['.##...##.', '.##..##..', '.##.##...', '.####....', '.###.....', '.####....', '.##.##...', '.##..##..', '.##...##.'],
    copilot: ['.........', '..#####..', '.#######.', '##.###.##', '##.###.##', '#########', '#.#####.#', '#.......#', '.#######.'],
    cursor: ['#........', '##.......', '###......', '####.....', '#####....', '######...', '###......', '#.##.....', '...##....'],
    grok: ['#.......#', '.#.....#.', '..#...#..', '...#.#...', '....#....', '...#.#...', '..#...#..', '.#.....#.', '#.......#'],
    opencode: ['#########', '#.......#', '#.#####.#', '#.#...#.#', '#.#...#.#', '#.#...#.#', '#.#####.#', '#.......#', '#########'],
    qwen: ['....#....', '...###...', '..##.##..', '.##...##.', '##.....##', '.##...##.', '..##.##..', '...###...', '....#....'],
    amp: ['.....##..', '....##...', '...##....', '..######.', '....##...', '...##....', '..##.....', '.##......', '.#.......'],
  };
  const INK = { claude: '#d97757', openai: '#10a37f', gemini: '#4f8df9', openrouter: '#7b7ff7', kimi: '#7c8cf5', copilot: '#a371f7', qwen: '#7c5cff', amp: '#e0983f' };
  const logos = (r = document) => $$('svg[data-logo]', r).forEach((s) => {
    const g = G[s.dataset.logo], w = g[0].length, side = Math.max(w, g.length), ox = (side - w) / 2, oy = (side - g.length) / 2;
    let d = ''; g.forEach((row, y) => [...row].forEach((c, x) => { if (c === '#') d += `M${x + ox} ${y + oy}h1v1h-1z`; }));
    s.setAttribute('viewBox', `0 0 ${side} ${side}`); s.setAttribute('shape-rendering', 'crispEdges'); s.setAttribute('aria-hidden', 'true');
    s.innerHTML = `<path d="${d}" fill="${s.dataset.ink || INK[s.dataset.logo] || 'currentColor'}"/>`;
  });
  logos();

  // time of day follows the section in view
  const secs = $$('[data-t]'), dot = $('.clock circle'), clock = $('.clock span'), theme = $('meta[name="theme-color"]');
  const SKY = { morning: '#d5e6fb', day: '#f4f7fb', dusk: '#43203a', night: '#0b1122', dawn: '#ffdcc4' };
  let q = 0;
  const when = () => {
    q = 0; let cur = secs[0]; const line = innerHeight * .55;
    for (const s of secs) if (s.getBoundingClientRect().top < line) cur = s;
    if (root.dataset.time !== cur.dataset.t) { root.dataset.time = cur.dataset.t; theme.content = SKY[cur.dataset.t]; }
    clock.textContent = cur.dataset.clock;
    const p = scrollY / Math.max(1, root.scrollHeight - innerHeight), a = Math.PI * (1 - p);
    dot.setAttribute('cx', 32 + Math.cos(a) * 28); dot.setAttribute('cy', 21 - Math.sin(a) * 19);
  };
  const soon = () => { if (!q) q = requestAnimationFrame(when); };
  addEventListener('scroll', soon, { passive: true }); addEventListener('resize', soon); when();

  // the app window: tabs
  const SAY = {
    chats: 'Up to four real terminals side by side. A dot shows who works, who is done and who waits for you.',
    live: 'Which project, which chat, which file. Read from each agent\'s own log while it works.',
    compare: 'Give one task to up to four agents. Your tests run on each result, and you keep the one you like.',
    design: 'Pick a part of your running site and get new versions of it. Drag across the page to compare.',
    tasks: 'What a chat says it left undone lands here by itself. Continue it in the same chat with one click.',
  };
  const tabs = $$('[role="tab"]'), pick = (t) => {
    tabs.forEach((b) => { const on = b === t; b.setAttribute('aria-selected', String(on)); b.tabIndex = on ? 0 : -1; $('#' + b.getAttribute('aria-controls')).hidden = !on; });
    $('.tabsay').textContent = SAY[t.id.slice(2)]; t.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  };
  tabs.forEach((b, i) => {
    b.addEventListener('click', () => pick(b));
    b.addEventListener('keydown', (e) => { const n = e.key === 'ArrowRight' ? 1 : e.key === 'ArrowLeft' ? -1 : 0; if (!n) return; const t = tabs[(i + n + tabs.length) % tabs.length]; pick(t); t.focus(); });
  });
  $$('.lane').forEach((l) => l.addEventListener('click', () => { $$('.lane').forEach((x) => x.setAttribute('aria-pressed', String(x === l))); $('.kept b').textContent = $('b', l).textContent; }));
  $('.ba input').addEventListener('input', (e) => $('.ba').style.setProperty('--x', e.target.value + '%'));

  // terminals print once, when first seen
  $$('[data-type]').forEach((pre, k) => {
    const lines = pre.innerHTML.split('\n'); pre.innerHTML = lines.map((l) => `<span class="ln">${l}</span>`).join('');
    const ln = $$('.ln', pre); if (RM) return ln.forEach((l) => l.classList.add('in'));
    new IntersectionObserver(([e], o) => { if (!e.isIntersecting) return; o.disconnect(); ln.forEach((l, i) => setTimeout(() => l.classList.add('in'), 300 + k * 250 + i * 420)); }, { threshold: .2 }).observe(pre);
  });

  // limits: how long the water lasts at this pace (it is 13:00 here)
  const pace = $('.pace input'), T = $$('.trough');
  const fill = () => {
    const p = pace.value / 5; let low = null, best = null; pace.style.setProperty('--v', (pace.value - 1) / 9 * 100 + '%');
    T.forEach((t) => {
      const left = +t.dataset.left, h = left / (t.dataset.rate * p), reset = +t.dataset.reset, out = h < reset, m = Math.round((13 * 60 + h * 60) / 5) * 5;
      t.now = left / 100; t.end = Math.max(0, left - t.dataset.rate * p * reset) / 100; t.classList.toggle('low', out);
      $('span', t).textContent = `${left}% left · ` + (out ? `empty at ${String(Math.floor(m / 60)).padStart(2, '0')}:${String(m % 60).padStart(2, '0')}` : `lasts until ${13 + reset}:00`);
      const o = { n: $('b', t).textContent, h }; if (out && (!low || h < low.h)) low = o; if (!best || h > best.h) best = o;
    });
    const b = (s) => { const e = document.createElement('b'); e.textContent = s; return e; };
    if (low && best.n !== low.n) $('.hint').replaceChildren(b(low.n), ' runs dry first. Corral offers to move its chats to ', b(best.n), '.'); else $('.hint').textContent = 'Every plan lasts until its reset. Nothing to move.';
  };
  pace.addEventListener('input', fill); fill();

  // one wooden trough per plan, with its animal drinking faster at a harder pace
  const HAY = { rim: '#b87d4e', wood: '#9a6a45', dark: '#74492d', back: '#d3a97d', seam: '#bd8f62', ground: '#86b06d', tuft: '#5f9549' };
  const drawTrough = (t, ms) => {
    const cv = $('canvas', t), g = cv.getContext('2d'), W = Math.ceil(cv.clientWidth / 3), H = 28; if (!W) return;
    if (cv.width !== W) { cv.width = W; cv.height = H; t.lv ??= t.end; }
    const px = (c, x, y, w, h) => { g.fillStyle = c; g.fillRect(Math.round(x), Math.round(y), w, h); }, beat = RM ? 0 : ms / (900 - pace.value * 60);
    g.clearRect(0, 0, W, H); px(HAY.ground, 0, 25, W, 3); for (let i = 4; i < W; i += 13 + (i * 7) % 11) { px(HAY.tuft, i, 23, 1, 2); px(HAY.tuft, i + 2, 24, 1, 1); }
    const L = 27, R = W - 5, w = R - L, top = 5, bot = 20, deep = bot - top; // inside of the trough
    px(HAY.dark, L + 6, 22, 4, 4); px(HAY.dark, R - 10, 22, 4, 4);
    px(HAY.back, L, top, w, deep); px(HAY.seam, L, top + 5, w, 1); px(HAY.seam, L, top + 10, w, 1); for (let i = 20; i < w; i += 38) { px(HAY.seam, L + i, top, 1, 5); px(HAY.seam, L + i + 17, top + 6, 1, 4); } t.lv = RM ? t.end : t.lv + (t.end - t.lv) * .25;
    const now = bot - Math.max(1, Math.round(t.now * deep)), end = bot - Math.round(t.lv * deep);
    px('#a9daf7', L, now, w, bot - now); px('#2f8fd6', L, end, w, bot - end);
    for (let i = 0; i < w; i++) if (Math.sin(i / 5 + beat * 1.6) > .55) px('#ffffff', L + i, now, 1, 1);
    for (let i = 9; i < w; i += 26) if (bot - end > 4) px('#63b1e8', L + i + Math.sin(beat / 2 + i) * 2, end + 3, 6, 1);
    px(HAY.wood, L - 3, bot, w + 6, 3); px(HAY.dark, L - 3, bot + 2, w + 6, 1); px(HAY.wood, L - 3, top - 3, 3, deep + 3); px(HAY.wood, R, top - 3, 3, deep + 3); px(HAY.rim, L - 4, top - 4, 5, 2); px(HAY.rim, R - 1, top - 4, 5, 2);
    const m = G[cv.dataset.id], sip = Math.sin(beat) > 0 ? 1 : 0, legs = cv.dataset.id === 'claude' ? 0 : 4, oy = 25 - legs - m.length * 2; if (legs) { px(INK[cv.dataset.id], 6 + sip, 21, 2, 4); px(INK[cv.dataset.id], 12 + sip, 21, 2, 4); } m.forEach((r, y) => [...r].forEach((c, x) => { if (c === '#') px(INK[cv.dataset.id], x * 2 + 1 + sip, y * 2 + oy, 2, 2); }));
  };
  let seen = false, frame = 0; const paint = (ms) => T.forEach((t) => drawTrough(t, ms));
  const tick = (ms) => { if (!seen) return; if (ms - frame > 70) { frame = ms; paint(ms); } requestAnimationFrame(tick); };
  paint(0); addEventListener('resize', () => paint(performance.now()));
  if (RM) pace.addEventListener('input', () => paint(0));
  else new IntersectionObserver(([e]) => { const was = seen; seen = e.isIntersecting; if (seen && !was) requestAnimationFrame(tick); }).observe($('.troughs'));

  // looks
  const LOOKS = [['corral', 'Corral'], ['minimal', 'Minimal'], ['glass', 'Liquid Glass'], ['glasswhite', 'Glass White'], ['vintage', 'Vintage'], ['win11', 'Windows 11'], ['win95', 'Windows 95'], ['nokia', 'Nokia']];
  const mini = (l) => `<div class="mini" data-l="${l}" aria-hidden="true"><div class="mt"><i></i><i></i><i></i>Corral<span>5h 42%</span></div><div class="mb"><div class="ms"><span class="on">new pricing</span><span>fix auth tests</span><span>refactor store</span><span>release notes</span></div><div class="mm"><div class="tl"><div><small>Working</small><b>3</b></div><div><small>Needs you</small><b>1</b></div><div><small>This week</small><b>48</b></div></div><div class="msg"><em>Claude</em>The pricing page is live on the preview. Three plans, a yearly switch, tests pass.</div><div class="msg"><em>Codex</em>The store is split into slices. 112 tests pass, 6 files are ready for review.</div><span class="go">Review changes</span></div></div></div>`;
  $('.big').innerHTML = mini('corral');
  $('.thumbs').innerHTML = LOOKS.map(([l, n], i) => `<button type="button" data-l="${l}" aria-pressed="${!i}">${mini(l)}${n}</button>`).join('');
  $$('.thumbs button').forEach((b) => b.addEventListener('click', () => { $('.big .mini').dataset.l = b.dataset.l; $$('.thumbs button').forEach((x) => x.setAttribute('aria-pressed', String(x === b))); }));

  // the iPhone app: the same screens as mobile/ios (Now, Chats, Brain, Tasks, Settings, one chat)
  const I = {
    now: '<path d="M13 2 5 13h5l-1 9 9-12h-6z" fill="currentColor"/>', chats: '<path d="M3 4h11a2 2 0 0 1 2 2v1H11a4 4 0 0 0-4 4v3H6l-3 3z" fill="currentColor" opacity=".6"/><path d="M11 9h8a2 2 0 0 1 2 2v10l-4-3h-6a2 2 0 0 1-2-2v-5a2 2 0 0 1 2-2z" fill="currentColor"/>',
    brain: '<path d="M5 6h14M5 6l7 12 7-12" stroke="currentColor" stroke-width="1.4" stroke-dasharray="1.5 2" fill="none"/><g fill="currentColor"><circle cx="5" cy="6" r="3.2"/><circle cx="19" cy="6" r="3.2"/><circle cx="12" cy="18" r="3.2"/></g>',
    tasks: '<g fill="none" stroke="currentColor" stroke-width="2"><circle cx="5.5" cy="7" r="3"/><circle cx="5.5" cy="17" r="3"/><path d="M12 7h9M12 17h9"/></g>', settings: '<g fill="none" stroke="currentColor"><circle cx="12" cy="12" r="5.4" stroke-width="4"/><circle cx="12" cy="12" r="9" stroke-width="3.4" stroke-dasharray="3.4 3.67"/></g>',
    hand: '<path d="M6 12V6.5a1.5 1.5 0 0 1 3 0V11V4a1.5 1.5 0 0 1 3 0v7V5a1.5 1.5 0 0 1 3 0v7V7.5a1.5 1.5 0 0 1 3 0V15a7 7 0 0 1-13 3.500L3 14c-.6-1.400 1-2.300 2-1z" fill="currentColor"/>', say: '<path d="M4 5h16v11h-9l-4 4v-4H4zM8 9h8M8 12h5" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"/>',
    back: '<path d="m15 4-8 8 8 8" fill="none" stroke="currentColor" stroke-width="2.600"/>', play: '<path d="M6 4v16l14-8z" fill="currentColor"/>', tick: '<path d="m4 13 5 6L20 5" fill="none" stroke="currentColor" stroke-width="2.600"/>', add: '<path d="M4 6h16M10 12h10M10 18h10M5 11v8M1 15h8" fill="none" stroke="currentColor" stroke-width="2"/>',
  };
  const ic = (n) => `<svg viewBox="0 0 24 24" aria-hidden="true">${I[n]}</svg>`;
  const AC = { Work: '#7c9cff', Personal: '#e5d36b', Codex: '#f2a65a' }, DOT = { working: 'var(--pg)', waiting: 'var(--pw)' };
  const badge = (logo, acc, st) => `<span class="pbadge" style="--k:${AC[acc]}"><svg data-logo="${logo}" data-ink="currentColor"></svg>${DOT[st] ? `<i style="--d:${DOT[st]}"></i>` : ''}</span>`;
  const rowOf = ([title, acc, dir, logo, st, ago]) => `${badge(logo, acc, st)}<span><b>${title}</b><small>${acc} · ${dir}</small></span>${st === 'waiting' ? '<span class="pill w">needs you</span>' : st === 'working' ? '<span class="pill">working</span>' : `<small>${ago}</small>`}`;
  const strip = (dir, n, act) => `<span class="pstrip"><span><b>${dir}</b> ${n}</span><code>${act}</code></span>`;
  const AUTH = ['fix auth tests', 'Work', 'api', 'claude', 'working'], STORE = ['refactor store', 'Codex', 'app', 'openai', 'working'], PRICE = ['new pricing', 'Personal', 'site', 'claude'];
  const live = (c, st) => `<button type="button" class="pcard pad" data-go="${c[0]}"><span class="prow">${rowOf(c)}</span>${st}</button>`;
  const task = (t, who, end, run) => `<div class="prow"><span class="o${run ? ' run' : ''}"></span><span><b>${t}</b><small>${who}</small></span>${end ? ic(end) : ''}</div>`;
  const ring = (u, k, l) => `<span><i style="--u:${u};--k:${u > 60 ? 'var(--pw)' : `color-mix(in srgb, #000 var(--dk), ${k})`}">${u}%</i>${l}</span>`;
  const node = (x, y, t, on) => `<rect x="${x - t.length * 3.4 - 11}" y="${y - 12}" width="${t.length * 6.8 + 22}" height="24" rx="12" fill="color-mix(in srgb, var(${on ? '--pg' : '--pi'}) ${on ? 30 : 14}%, var(--pb))"/><text x="${x}" y="${y + 4}">${t}</text>`;
  const mark = (x, y, l, k, d) => `<rect x="${x - 13}" y="${y - 13}" width="26" height="26" rx="7" fill="color-mix(in srgb, ${k} 24%, var(--pb))"/><svg x="${x - 8}" y="${y - 8}" width="16" height="16" data-logo="${l}" data-ink="color-mix(in srgb, #000 var(--dk), ${k})"></svg><circle cx="${x + 12}" cy="${y + 12}" r="4" fill="${d}"/>`;
  const PL = [['corral', 'Corral', '#0d0e11', '#24262d', '#7c9cff'], ['glass', 'Liquid Glass', '#10131d', '#222635', '#0a84ff'], ['white', 'Glass White', '#f2f3f8', '#ffffff', '#0a84ff'], ['vintage', 'Vintage', '#f1e8d4', '#dccfb1', '#a0522d'], ['win95', 'Windows 95', '#c0c0c0', '#e6e6e6', '#000080'], ['nokia', 'Nokia', '#c3d4a0', '#a9bc86', '#1b2410']];
  const LIST = [[...PRICE, 'waiting'], AUTH, STORE, ['release notes', 'Work', 'docs', 'claude', '', '12 min ago'], ['landing page', 'Personal', 'site', 'claude', '', '1 h ago'], ['flaky e2e', 'Codex', 'ci', 'openai', '', '3 h ago'], ['write tests', 'Work', 'api', 'claude', '', '1 day ago']];
  const DID = { 'fix auth tests': strip('api', '2 files <u>+64</u> <s>−6</s>', 'Edit · session.ts'), 'refactor store': strip('app', '6 files <u>+212</u> <s>−180</s>', 'Read · store.ts'), 'new pricing': strip('site', '3 files <u>+128</u> <s>−41</s>', 'Bash · npm run build') };
  const TALK = { // yours and the agent's, in turns
    'fix auth tests': ['The auth tests fail at night. Can you find out why?', "Found it. The session test uses the real clock, so it breaks after midnight.\n\nHere's what I'll change:\n- pass the time in\n- add a test for an old session", 'Yes, do that', "Done. All 24 tests pass.\n\nNext I'm checking the login page, because it uses the same helper."],
    'refactor store': ['Split the store into smaller files.', 'The cart, the user and the settings each have their own file now. I am moving the last imports.'],
    'new pricing': ['Put the new pricing on the site.', 'Three plans and a yearly switch are in. I kept the old page as a backup.\n\nI need to build it once to check.'],
    'release notes': ['Write the release notes for this week.', 'They are in docs/release.md: four new things, six fixes. Read them before you send them.'],
    'landing page': ['Make the landing page faster.', 'The images are half the size and load when you reach them. Three things are left, and they are in your tasks.'],
    'flaky e2e': ['Why does the checkout test fail sometimes?', 'It clicked before the button was ready. It waits for the button now, and passed 50 times in a row.'],
    'write tests': ['Write tests for the invoice code.', 'I wrote 18 tests. One found a rounding error of one cent, and I fixed it.'],
  };
  const ASK = `<div class="pcard pask"><div class="prow" style="display:flex">${badge('claude', 'Personal')}<span><b>new pricing</b><small>Personal · site</small></span><span class="pill w">Bash</span></div><code>npm run build</code><div><button type="button" data-go="new pricing" aria-label="Open chat">${ic('say')}</button><button type="button" data-no>Deny</button><button type="button" data-yes>Allow</button></div></div>`;
  const ph = $('.screen');
  ph.innerHTML = `<div class="pstat" aria-hidden="true"><span>18:30</span><svg viewBox="0 0 44 12"><path d="M1 4.500a10 10 0 0 1 14 0M3.500 7.200a6.500 6.500 0 0 1 9 0" fill="none" stroke="currentColor" stroke-width="1.700"/><circle cx="8" cy="10" r="1.500" fill="currentColor"/><rect x="21" y="1" width="20" height="10" rx="3" fill="currentColor"/><rect x="42" y="4" width="2" height="4" rx="1" fill="currentColor"/></svg></div>
  <div class="pv" data-p="now"><p class="pt">Good evening</p>
    <div data-ask><p class="ph">Needs you <small>1</small></p>${ASK}</div>
    <div class="ps3"><div class="pcard"><b><span data-n="ask">1</span><i style="display:contents;--c:var(--pw)">${ic('hand')}</i></b><small>Needs you</small></div><div class="pcard"><b><span data-n="work">2</span><i style="display:contents;--c:var(--pg)">${ic('now')}</i></b><small>Working</small></div><div class="pcard"><b>5<i style="display:contents;--c:var(--pa)">${ic('tasks')}</i></b><small>Tasks</small></div></div>
    <p class="ph">Working <small data-n="work">2</small></p>
    <div data-ok hidden>${live([...PRICE, 'working'], strip('site', '3 files <u>+128</u> <s>−41</s>', 'Bash · npm run build'))}</div>
    ${live(AUTH, strip('api', '2 files <u>+64</u> <s>−6</s>', 'Edit · session.ts'))}${live(STORE, strip('app', '6 files <u>+212</u> <s>−180</s>', 'Read · store.ts'))}</div>
  <div class="pv" data-p="chats" hidden><p class="pt">Chats</p><div class="pchips">${['All', 'Live', 'Work', 'Personal', 'Codex'].map((n, i) => `<button type="button" data-f="${n}" aria-pressed="${!i}">${AC[n] ? `<span class="pdot" style="--c:${AC[n]}"></span>` : ''}${n}</button>`).join('')}</div>
    <div class="plist">${LIST.map((r) => `<button type="button" class="prow" data-go="${r[0]}" data-acc="${r[1]}" data-st="${r[4]}">${rowOf(r)}</button>`).join('')}</div></div>
  <div class="pv" data-p="brain" hidden><p class="pt">Brain</p><svg class="pgraph" viewBox="0 0 318 312" role="img" aria-label="Your Mac linked to the projects site, api, app, docs and ci, and to the chats in them"><line x1="159" y1="160" x2="159" y2="66"/><line x1="159" y1="66" x2="159" y2="22"/><line x1="159" y1="66" x2="204" y2="30"/><line class="live" x1="159" y1="160" x2="258" y2="138"/><line class="live" x1="258" y1="138" x2="284" y2="94"/><line class="live" x1="159" y1="160" x2="216" y2="246"/><line class="live" x1="216" y1="246" x2="242" y2="288"/><line x1="159" y1="160" x2="60" y2="138"/><line x1="60" y1="138" x2="34" y2="94"/><line x1="159" y1="160" x2="102" y2="246"/><line x1="102" y1="246" x2="76" y2="288"/><circle cx="159" cy="160" r="31" fill="color-mix(in srgb, var(--pa) 46%, var(--pb))"/><path d="M148 145h22v14h-22zM144 162h30" fill="none" stroke="var(--pi)" stroke-width="2"/><text x="159" y="178">2 live</text>${node(159, 66, 'site')}${node(258, 138, 'api', 1)}${node(216, 246, 'app', 1)}${node(60, 138, 'docs')}${node(102, 246, 'ci')}${mark(159, 22, 'claude', AC.Personal, 'var(--pw)')}${mark(284, 94, 'claude', AC.Work, 'var(--pg)')}${mark(242, 288, 'openai', AC.Codex, 'var(--pg)')}${mark(34, 94, 'claude', AC.Work, '#77797f')}${mark(76, 288, 'openai', AC.Codex, '#77797f')}${mark(297, 144, 'claude', AC.Work, '#77797f')}${mark(204, 30, 'claude', AC.Personal, '#77797f')}</svg>
    <p class="pcard pkey"><span><i style="--c:var(--pg)"></i>Working 2</span><span><i style="--c:var(--pw)"></i>Needs you 1</span><span><i style="--c:#77797f"></i>Idle 4</span></p><p class="ph">Live <small>2</small></p>${live(AUTH, strip('api', '2 files <u>+64</u> <s>−6</s>', 'Edit · session.ts'))}</div>
  <div class="pv" data-p="tasks" hidden><p class="pt">Tasks</p><p class="ph">Running</p><div class="pcard ptasks">${task('Add dark mode to settings', 'Claude Code · app', '', 1)}</div><p class="ph">To do</p><div class="pcard ptasks">${task('Bump dependencies', 'Codex · api', 'play')}</div><p class="ph">Left in landing page <em>Continue all</em></p><div class="pcard ptasks">${task('Test the login page on a phone', 'Claude Code', 'play')}${task('Write the release notes', 'Claude Code', 'play')}${task('Sign in to the app store', 'For you', 'tick')}</div></div>
  <div class="pv" data-p="settings" hidden><p class="pt">Settings</p><p class="ph">Usage</p><div class="pcard puse">${[['Work', 62, 48], ['Personal', 36, 23], ['Codex', 18, 30]].map(([n, a, w]) => `<div><b>${n}</b>${ring(a, AC[n], '5 hours')}${ring(w, AC[n], 'Week')}</div>`).join('')}</div><p class="ph">Look</p><div class="pcard plooks">${PL.map(([k, n, b, c, a], i) => `<button type="button" data-pl="${k}" aria-pressed="${!i}"><i style="--b:${b};--c:${c};--a:${a}"></i>${n}</button>`).join('')}</div></div>
  <div class="pv pchat" data-p="chat" hidden><div class="pbar"><button type="button" data-back aria-label="Back">${ic('back')}</button><span class="pwho"></span></div><div class="pmsgs" aria-live="polite"></div><div class="pdid"></div>
    <div class="pchips">${['Continue', 'Run the tests', 'What changed?'].map((q) => `<button type="button" data-q>${q}</button>`).join('')}</div><div class="psend" aria-hidden="true"><span></span><span>${ic('add')}</span></div></div>
  <div class="ptoast" role="status" hidden></div>
  <nav class="pnav" aria-label="iPhone app">${['now', 'chats', 'brain', 'tasks', 'settings'].map((k, i) => `<button type="button" data-tab="${k}"${i ? '' : ' aria-current="page"'}>${ic(k)}<span>${k[0].toUpperCase() + k.slice(1)}</span>${i ? '' : '<i>1</i>'}</button>`).join('')}</nav>`;
  logos(ph);
  let from = 'now', toastT = 0, resetT = 0;
  const go = (p) => { $$('.pv', ph).forEach((v) => { v.hidden = v.dataset.p !== p; }); $('.pnav', ph).hidden = p === 'chat'; if (p !== 'chat') { from = p; $$('[data-tab]', ph).forEach((b) => { if (b.dataset.tab === p) b.setAttribute('aria-current', 'page'); else b.removeAttribute('aria-current'); }); } };
  const toast = (t) => { const e = $('.ptoast', ph); e.textContent = t; e.hidden = false; clearTimeout(toastT); toastT = setTimeout(() => { e.hidden = true; }, 2400); };
  const answered = (yes) => { // null puts the question back
    const open = yes === null; $('[data-ask]', ph).hidden = !open; $('[data-ok]', ph).hidden = !yes; $('.pnav i', ph).hidden = !open;
    $$('[data-n="ask"]', ph).forEach((e) => { e.textContent = open ? 1 : 0; }); $$('[data-n="work"]', ph).forEach((e) => { e.textContent = yes ? 3 : 2; });
    const st = open ? 'waiting' : yes ? 'working' : '', row = $('.plist [data-go="new pricing"]', ph); row.dataset.st = st; row.innerHTML = rowOf([...PRICE, st, 'now']); logos(row);
    if (!$('[data-p="chat"]', ph).hidden && $('.pwho', ph).textContent.includes('new pricing')) chat('new pricing', !open);
    clearTimeout(resetT); if (!open) { toast(yes ? 'Allowed' : 'Denied'); resetT = setTimeout(answered, 9000, null); }
  };
  const say = (t, me) => { const p = document.createElement('p'); if (me) p.className = 'me'; p.textContent = t; $('.pmsgs', ph).append(p); };
  const chat = (n, focus = true) => {
    const [, acc, , logo, st0] = LIST.find((c) => c[0] === n), st = n === 'new pricing' && $('[data-ask]', ph).hidden ? ($('[data-ok]', ph).hidden ? '' : 'working') : st0;
    $('.pwho', ph).innerHTML = `<b><svg data-logo="${logo}" data-ink="${AC[acc]}"></svg> ${n}</b><small><span class="pdot" style="--c:${DOT[st] || 'var(--p2)'}"></span>${st === 'working' ? 'Working' : st ? 'Needs you' : 'Ready'}</small>`; logos($('.pwho', ph));
    $('.pmsgs', ph).replaceChildren(); TALK[n].forEach((t, i) => say(t, !(i % 2))); $('.pdid', ph).innerHTML = st === 'waiting' ? ASK : st ? DID[n] || '' : ''; logos($('.pdid', ph)); $('.psend span', ph).textContent = st === 'working' ? 'Queue a follow-up…' : 'Message…';
    go('chat'); if (focus) $('[data-back]', ph).focus({ preventScroll: true });
  };
  const SAID = { Continue: 'On it. I will tell you when it is done.', 'Run the tests': 'All tests pass.', 'What changed?': 'I changed only the files for this task. The full list is in the summary.' };
  ph.addEventListener('click', (e) => {
    const b = e.target.closest('button'); if (!b) return; const d = b.dataset;
    if (d.tab) go(d.tab); else if (d.go) chat(d.go); else if ('back' in d) go(from); else if ('yes' in d) answered(true); else if ('no' in d) answered(false);
    else if (d.pl) { ph.dataset.look = d.pl; $$('[data-pl]', ph).forEach((x) => x.setAttribute('aria-pressed', String(x === b))); }
    else if (d.f) { $$('[data-f]', ph).forEach((x) => x.setAttribute('aria-pressed', String(x === b))); $$('.plist .prow', ph).forEach((r) => { r.hidden = !(d.f === 'All' || (d.f === 'Live' ? r.dataset.st : r.dataset.acc === d.f)); }); }
    else if ('q' in d) { const at = $('.pwho', ph).textContent; say(b.textContent, true); b.disabled = true; setTimeout(() => { b.disabled = false; if ($('.pwho', ph).textContent === at) say(SAID[b.textContent]); }, 900); }
  });

  $$('.cmd button').forEach((b) => b.addEventListener('click', async () => {
    try { await navigator.clipboard.writeText($('code', b.parentElement).textContent); b.textContent = 'Copied'; } catch { b.textContent = 'Select it'; }
    setTimeout(() => { b.textContent = 'Copy'; }, 1600);
  }));

  // ---------- the ranch ----------
  const PAL = {
    morning: { far: '#a8d0b4', near: '#86bd7c', ground: '#79b061', tuft: '#5f9549', post: '#7a4c2f', rail: '#a36b43', orb: '#ffcf57', cloud: '#ffffff', dirt: '#e0c795' },
    night: { far: '#141d38', near: '#111a2f', ground: '#13231f', tuft: '#21382f', post: '#4b3a3a', rail: '#6a5148', orb: '#f2efdc', cloud: '', dirt: '#2c2a26' },
    dawn: { far: '#eab09c', near: '#c58f80', ground: '#7f9a5c', tuft: '#5d7f4b', post: '#6b3f2b', rail: '#96603f', orb: '#ff8a4c', cloud: '#fff1e6', dirt: '#dfbd8f' },
  };
  const CAST = [
    ['claude', 'Claude · Work', 'run npm test'], ['openai', 'Codex', 'edit store.ts'], ['claude', 'Claude · Personal', 'push to main'], ['gemini', 'Gemini', 'read docs/'],
    ['copilot', 'Copilot', 'open a pull request'], ['qwen', 'Qwen', 'install zod'], ['amp', 'Amp', 'delete old.css'], ['opencode', 'OpenCode', 'run the migration'],
  ];
  const hash = (n) => { const v = Math.sin(n * 127.1 + 3.7) * 43758.5; return v - Math.floor(v); }; // same field on every visit
  const rnd = (a, b) => a + Math.random() * (b - a);

  $$('.scene').forEach((box) => {
    const kind = box.dataset.scene, P = PAL[kind], cv = $('canvas', box), x = cv.getContext('2d'), say = $('.say', box), gate = $('.gate', box);
    let S = 3, W = 0, H = 0, cx = 0, cy = 0, rx = 0, ry = 0, hor = 0, on = false, raf = 0, last = 0, t = 0, open = false, asker = null, nextAsk = 7000, L = {}, herd = [];
    const GA = .32, GH = .3; // gate: angle on the ring and half its width
    const at = (a, k = 1) => [cx + Math.cos(a) * rx * k, cy + Math.sin(a) * ry * k];
    const layer = (f) => { const c = document.createElement('canvas'); c.width = W; c.height = H; f(c.getContext('2d')); return c; };
    const px = (g, c, X, Y, w = 1, h = 1) => { g.fillStyle = c; g.fillRect(Math.round(X), Math.round(Y), w, h); };
    const disc = (g, c, X, Y, r) => { for (let y = -r; y <= r; y++) { const w = Math.round(Math.sqrt(r * r - y * y)); px(g, c, X - w, Y + y, w * 2 + 1, 1); } };
    const SPR = {};
    const sprite = (id) => SPR[id] ||= (() => { const g = G[id], c = document.createElement('canvas'); c.width = g[0].length * 2; c.height = g.length * 2; const z = c.getContext('2d'); z.fillStyle = INK[id] || '#f4f1e6'; g.forEach((r, y) => [...r].forEach((ch, i) => { if (ch === '#') z.fillRect(i * 2, y * 2, 2, 2); })); return c; })();

    const goal = (o) => o.path.at(-1) || [o.x, o.y];
    const inside = (me) => { // of a few random spots, the one farthest from everyone else
      let best = null, far = -1;
      for (let i = 0; i < 12; i++) { const p = at(rnd(0, 6.28), Math.sqrt(Math.random()) * .78), d = Math.min(...herd.filter((o) => o !== me).map((o) => { const g = goal(o); return Math.hypot(p[0] - g[0], (p[1] - g[1]) * 2.4); }), 1e4); if (d > far) { far = d; best = p; } }
      return best;
    };
    const outside = () => [rnd(W * .06, W * .94), rnd(cy + ry * 1.35, H - 6)];
    const route = (o, to) => { // walk through the gate, never through the fence
      const go = [at(GA, .7), at(GA, 1.35)];
      if (o.in && !to) o.path = [go[0], go[1], outside()];
      else if (!o.in && to) o.path = [...(o.x < cx + rx * .7 ? [[cx + rx * .75, cy + ry * 1.35]] : []), go[1], go[0], inside(o)];
      else o.path = [to ? inside(o) : outside()];
      o.want = to;
    };
    const setup = () => {
      const w = box.clientWidth, h = box.clientHeight; if (!w || !h) return; S = w < 640 ? 2 : 3; W = Math.ceil(w / S); H = Math.ceil(h / S); cv.width = W; cv.height = H;
      hor = Math.round(H * .38); rx = Math.min(W * .4, 150); ry = Math.min(rx * .34, (H - hor) * .36); cx = W / 2; cy = hor + (H - hor) * .46;
      L.bg = layer((g) => {
        if (kind === 'night') for (let i = 0; i < W / 5; i++) px(g, i % 7 ? '#8c98c4' : '#ffffff', hash(i) * W, hash(i + .5) * hor * .8);
        const ox = W * (kind === 'dawn' ? .5 : .8), oy = kind === 'dawn' ? hor - 6 : kind === 'night' ? 11 : hor * .3; disc(g, P.orb, ox, oy, kind === 'dawn' ? 26 : kind === 'night' ? 8 : 11); if (kind === 'night') disc(g, '#0b1122', ox + 4, oy - 2, 7);
        for (let i = 0; i < W; i++) { px(g, P.far, i, Math.round((hor - 13 - Math.sin(i / 47) * 8 - Math.sin(i / 19) * 3) / 2) * 2, 1, H); }
        for (let i = 0; i < W; i++) { px(g, P.near, i, Math.round((hor - 4 - Math.sin(i / 63 + 2) * 5 - Math.sin(i / 23) * 2) / 2) * 2, 1, H); }
        px(g, P.ground, 0, hor + 4, W, H);
        for (let i = 0; i < W * .5; i++) { const X = hash(i) * W, Y = hor + 8 + hash(i + .5) * (H - hor - 10); px(g, P.tuft, X, Y, 1, 2); px(g, P.tuft, X + 2, Y + 1, 1, 1); }
        for (let y = -ry; y <= ry; y++) { const w2 = Math.sqrt(1 - (y / ry) ** 2) * rx * .97; px(g, P.dirt, cx - w2, cy + y, w2 * 2, 1); }
        if (kind === 'night') { const l = g.createRadialGradient(cx, cy - 6, 4, cx, cy - 6, rx); l.addColorStop(0, '#ffb45a66'); l.addColorStop(1, '#ffb45a00'); g.fillStyle = l; g.fillRect(0, hor, W, H); }
      });
      const fence = (g, a0, a1) => { // rails first, then posts
        const n = 26, step = 6.2832 / n;
        for (let i = 0; i < n; i++) { const a = i * step + GA + GH, b = a + step; if (i * step > 6.2832 - GH * 2 - .01) break; const mid = Math.sin((a + b) / 2); if ((mid < 0) !== (a0 < 0)) continue;
          const [X, Y] = at(a), [X2, Y2] = at(b), len = Math.max(1, Math.abs(X2 - X)); if (i * step + step <= 6.2832 - GH * 2 + .2) for (let k = 0; k <= len; k++) { const f = k / len, xx = X + (X2 - X) * f, yy = Y + (Y2 - Y) * f; px(g, P.rail, xx, yy - 10, 1, 2); px(g, P.rail, xx, yy - 5, 1, 2); }
          px(g, P.post, X - 1, Y - 13, 3, 14); }
      };
      L.back = layer((g) => fence(g, -1)); L.front = layer((g) => fence(g, 1));
      if (!herd.length) herd = CAST.slice(0, w < 640 ? 6 : 8).map(([id, n, what], i) => { const o = { id, n, what, x: 0, y: 0, in: true, want: true, path: [], rest: rnd(300, 3000), s: rnd(.017, .024) }; [o.x, o.y] = at(i * 2.4, .3 + (i % 3) * .22); if (kind === 'morning' && !RM && i > 2) { o.in = false; [o.x, o.y] = outside(); route(o, true); o.rest = i * 350; } return o; });
      else herd.forEach((o) => { [o.x, o.y] = o.want ? inside(o) : outside(); o.in = o.want; o.path = []; });
      draw();
    };
    const step = (dt) => {
      t += dt;
      for (const o of herd) {
        if (o === asker) continue; if (o.rest > 0) { o.rest -= dt; continue; }
        if (!o.path.length) { route(o, !open); }
        const [X, Y] = o.path[0], dx = X - o.x, dy = Y - o.y, d = Math.hypot(dx, dy), v = o.s * dt * (o.want !== o.in ? 3.4 : 1);
        if (d <= v) { o.x = X; o.y = Y; o.path.shift(); const e = ((o.x - cx) / rx) ** 2 + ((o.y - cy) / ry) ** 2; o.in = e < 1; if (!o.path.length) o.rest = rnd(1200, 5200); }
        else { o.x += dx / d * v; o.y += dy / d * v; }
      }
      for (const a of herd) for (const b of herd) { if (a === b || !a.in || !b.in || a.path.length > 1 || a === asker) continue; const dx = a.x - b.x, dy = (a.y - b.y) * 2.4, d = Math.hypot(dx, dy) || 1; if (d < 34) { const k = (34 - d) * .05, nx = a.x + dx / d * k, ny = a.y + dy / d * k * .5; if (((nx - cx) / rx) ** 2 + ((ny - cy) / ry) ** 2 < .62) { a.x = nx; a.y = ny; } } }
      if (say && !open && !asker && t > nextAsk && herd.every((o) => o.in)) { asker = herd[Math.floor(Math.random() * herd.length)]; const b = document.createElement('b'); b.textContent = asker.n; $('span', say).replaceChildren(b, ` wants to ${asker.what}`); say.hidden = false; }
    };
    const beast = (o) => {
      const s = sprite(o.id), walk = o !== asker && o.rest <= 0 && o.path.length, f = walk ? Math.floor(t / 130 + o.s * 9e3) % 2 : 0, X = Math.round(o.x - s.width / 2), own = o.id === 'claude', leg = own ? 0 : 4, Y = Math.round(o.y - s.height - leg - f);
      x.globalAlpha = .22; px(x, '#000', o.x - 8, o.y - 1, 16, 3); x.globalAlpha = 1; x.drawImage(s, X, Y);
      if (!own) { const c = INK[o.id] || '#f4f1e6'; px(x, c, o.x - 5, Y + s.height, 2, leg - (f ? 1 : 0)); px(x, c, o.x + 3, Y + s.height, 2, leg + (f ? 1 : 0)); }
      if (o === asker) { px(x, '#fff', o.x - 1, Y - 11, 3, 5); px(x, '#fff', o.x - 1, Y - 4, 3, 2); }
    };
    const draw = () => {
      x.clearRect(0, 0, W, H); x.drawImage(L.bg, 0, 0);
      if (P.cloud) for (let i = 0; i < 3; i++) { const X = ((i * W * .37 + t * .0016 * (1 + i * .3)) % (W + 60)) - 40, Y = 6 + i * hor * .16; px(x, P.cloud, X, Y + 4, 34, 5); px(x, P.cloud, X + 6, Y, 16, 5); px(x, P.cloud, X + 16, Y + 2, 12, 4); }
      const s = [...herd].sort((a, b) => a.y - b.y); x.drawImage(L.back, 0, 0); s.filter((o) => o.in).forEach(beast); x.drawImage(L.front, 0, 0); s.filter((o) => !o.in).forEach(beast);
      if (asker) { const w = say.offsetWidth, X = Math.min(box.clientWidth - w - 12, Math.max(12, asker.x * S - w / 2)), h = say.offsetHeight; say.style.transform = `translate(${Math.round(X)}px, ${Math.round((asker.y - 34) * S - h)}px)`; }
    };
    const loop = (n) => { const gap = Math.min(200, n - last); if (gap >= 32) { last = n; step(gap); draw(); } if (on) raf = requestAnimationFrame(loop); };
    if (say) $('button', say).addEventListener('click', () => { asker.rest = 0; asker = null; say.hidden = true; nextAsk = t + 9000; });
    if (gate) gate.addEventListener('click', () => {
      open = !open; asker = null; say.hidden = true; nextAsk = t + 9000; gate.textContent = open ? 'Round them up' : 'Open the gate'; gate.setAttribute('aria-pressed', String(open));
      herd.forEach((o) => { route(o, !open); o.rest = RM ? 0 : rnd(0, 900); if (RM) { [o.x, o.y] = o.path.at(-1); o.in = !open; o.path = []; } }); if (RM) draw();
    });
    new ResizeObserver(setup).observe(box); setup();
    if (!RM) new IntersectionObserver(([e]) => { on = e.isIntersecting; cancelAnimationFrame(raf); if (on) { last = performance.now(); raf = requestAnimationFrame(loop); } }).observe(box);
  });
})();
