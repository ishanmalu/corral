//! What a terminal shows, as plain text. Programs redraw the same lines over and over (spinners,
//! status bars, the box you type in), so their raw output repeats itself. Replaying it on a small
//! terminal leaves only what you'd see on the Mac. Used for the phone.
use std::collections::VecDeque;

/// Most lines kept above the screen.
const BACK: usize = 3000;

/// A character and one mark on top of it ('\0': none). The second half of a wide one is '\0'.
type Cell = (char, char);

#[derive(Default, Clone)]
struct Row {
    cells: Vec<Cell>,
    /// The line ran on into the next row.
    wrapped: bool,
}

impl Row {
    fn put(&mut self, x: usize, c: Cell) {
        if self.cells.len() <= x {
            self.cells.resize(x + 1, (' ', '\0'));
        }
        self.cells[x] = c;
    }
    fn text(&self) -> String {
        let mut s = String::with_capacity(self.cells.len());
        for (c, mark) in &self.cells {
            if *c != '\0' {
                s.push(*c);
            }
            if *mark != '\0' {
                s.push(*mark);
            }
        }
        s
    }
}

struct Term {
    cols: usize,
    rows: usize,
    grid: Vec<Row>,
    back: VecDeque<Row>,
    x: usize,
    y: usize,
    saved: (usize, usize),
    /// Scroll region: first and last row.
    top: usize,
    bottom: usize,
    /// The normal screen, while a full-screen program shows its own.
    main: Option<(Vec<Row>, usize, usize)>,
}

fn wide(c: char) -> bool {
    matches!(c as u32,
        0x1100..=0x115F | 0x231A..=0x231B | 0x23E9..=0x23EC | 0x23F0 | 0x23F3 | 0x25FD..=0x25FE | 0x2614..=0x2615 | 0x2648..=0x2653
        | 0x267F | 0x2693 | 0x26A1 | 0x26AA..=0x26AB | 0x26BD..=0x26BE | 0x26C4..=0x26C5 | 0x26CE | 0x26D4 | 0x26EA | 0x26F2..=0x26F3
        | 0x26F5 | 0x26FA | 0x26FD | 0x2705 | 0x270A..=0x270B | 0x2728 | 0x274C | 0x274E | 0x2753..=0x2755 | 0x2757 | 0x2795..=0x2797
        | 0x27B0 | 0x27BF | 0x2B1B..=0x2B1C | 0x2B50 | 0x2B55 | 0x2E80..=0x303E | 0x3041..=0xA4CF | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF
        | 0xFE30..=0xFE6F | 0xFF00..=0xFF60 | 0xFFE0..=0xFFE6 | 0x1F300..=0x1F64F | 0x1F680..=0x1F6FF | 0x1F900..=0x1F9FF | 0x20000..=0x3FFFD)
}

/// Sits on the character before it.
fn mark(c: char) -> bool {
    matches!(c as u32, 0x300..=0x36F | 0x200B..=0x200F | 0x2060..=0x2064 | 0x20D0..=0x20FF | 0xFE00..=0xFE0F | 0xE0100..=0xE01EF)
}

impl Term {
    fn new(cols: usize, rows: usize) -> Self {
        let (cols, rows) = (cols.clamp(2, 1000), rows.clamp(2, 1000));
        Term { cols, rows, grid: vec![Row::default(); rows], back: VecDeque::new(), x: 0, y: 0, saved: (0, 0), top: 0, bottom: rows - 1, main: None }
    }

    fn resize(&mut self, cols: usize, rows: usize) {
        let (cols, rows) = (cols.clamp(2, 1000), rows.clamp(2, 1000));
        self.cols = cols;
        // Shorter: blank rows below go first, then the top moves up out of sight.
        while self.grid.len() > rows {
            if self.y + 1 < self.grid.len() {
                self.grid.pop();
            } else {
                let r = self.grid.remove(0);
                self.keep(r);
                self.y -= 1;
            }
        }
        self.grid.resize(rows, Row::default());
        if let Some((g, _, y)) = &mut self.main {
            g.resize(rows, Row::default());
            *y = (*y).min(rows - 1);
        }
        self.rows = rows;
        (self.top, self.bottom) = (0, rows - 1);
        self.x = self.x.min(cols - 1);
    }

    fn keep(&mut self, r: Row) {
        if self.main.is_none() {
            self.back.push_back(r);
            if self.back.len() > BACK {
                self.back.pop_front();
            }
        }
    }

    fn up(&mut self, from: usize, n: usize) {
        for _ in 0..n.min(self.rows) {
            let r = self.grid.remove(from);
            if from == 0 {
                self.keep(r);
            }
            self.grid.insert(self.bottom, Row::default());
        }
    }

    fn down(&mut self, from: usize, n: usize) {
        for _ in 0..n.min(self.rows) {
            self.grid.remove(self.bottom);
            self.grid.insert(from, Row::default());
        }
    }

    fn line_feed(&mut self) {
        if self.y == self.bottom {
            self.up(self.top, 1);
        } else if self.y + 1 < self.rows {
            self.y += 1;
        }
    }

    fn print(&mut self, c: char) {
        if mark(c) {
            // On the last character printed: one cell back, two after a wide one.
            let mut x = self.x.saturating_sub(1);
            let cells = &mut self.grid[self.y].cells;
            if x > 0 && cells.get(x).is_some_and(|k| k.0 == '\0') {
                x -= 1;
            }
            if let Some(k) = cells.get_mut(x) {
                k.1 = c;
            }
            return;
        }
        let w = if wide(c) { 2 } else { 1 };
        if self.x + w > self.cols {
            self.grid[self.y].wrapped = true;
            self.x = 0;
            self.line_feed();
        }
        let row = &mut self.grid[self.y];
        row.put(self.x, (c, '\0'));
        if w == 2 {
            row.put(self.x + 1, ('\0', '\0'));
        }
        self.x += w;
    }

    fn alt(&mut self, on: bool) {
        if on && self.main.is_none() {
            let g = std::mem::replace(&mut self.grid, vec![Row::default(); self.rows]);
            self.main = Some((g, self.x, self.y));
        } else if !on {
            if let Some((g, x, y)) = self.main.take() {
                (self.grid, self.x, self.y) = (g, x, y);
            }
        }
        (self.top, self.bottom) = (0, self.rows - 1);
    }

    fn csi(&mut self, arg: &str, fin: char) {
        if let Some(modes) = arg.strip_prefix('?') {
            if modes.split(';').any(|m| matches!(m, "1049" | "1047" | "47")) && matches!(fin, 'h' | 'l') {
                self.alt(fin == 'h');
            }
            return;
        }
        if arg.starts_with(['>', '<', '=']) || arg.contains([' ', '!', '$', '"', '\'']) {
            return;
        }
        let mut a = arg.split(';').map(|p| p.parse::<usize>().unwrap_or(0));
        let (p, q) = (a.next().unwrap_or(0), a.next().unwrap_or(0));
        let n = p.max(1);
        let (x, y) = (self.x.min(self.cols - 1), self.y);
        let blank = (' ', '\0');
        match fin {
            'A' => self.y = y.saturating_sub(n),
            'B' | 'e' => self.y = y.saturating_add(n).min(self.rows - 1),
            'C' | 'a' => self.x = x.saturating_add(n).min(self.cols - 1),
            'D' => self.x = x.saturating_sub(n),
            'E' => (self.x, self.y) = (0, y.saturating_add(n).min(self.rows - 1)),
            'F' => (self.x, self.y) = (0, y.saturating_sub(n)),
            'G' | '`' => self.x = (n - 1).min(self.cols - 1),
            'd' => self.y = (n - 1).min(self.rows - 1),
            'H' | 'f' => (self.x, self.y) = ((q.max(1) - 1).min(self.cols - 1), (n - 1).min(self.rows - 1)),
            'J' => {
                let clear = match p {
                    0 => {
                        self.grid[y].cells.truncate(x);
                        self.grid[y].wrapped = false;
                        y + 1..self.rows
                    }
                    1 => {
                        self.grid[y].cells.iter_mut().take(x + 1).for_each(|c| *c = blank);
                        0..y
                    }
                    2 => 0..self.rows,
                    3 => {
                        self.back.clear();
                        0..0
                    }
                    _ => 0..0,
                };
                self.grid[clear].fill(Row::default());
            }
            'K' => match p {
                0 => {
                    self.grid[y].cells.truncate(x);
                    self.grid[y].wrapped = false;
                }
                1 => self.grid[y].cells.iter_mut().take(x + 1).for_each(|c| *c = blank),
                _ => self.grid[y] = Row::default(),
            },
            'L' if (self.top..=self.bottom).contains(&y) => self.down(y, n),
            'M' if (self.top..=self.bottom).contains(&y) => {
                for _ in 0..n.min(self.rows) {
                    self.grid.remove(y);
                    self.grid.insert(self.bottom, Row::default());
                }
            }
            'S' => self.up(self.top, n),
            'T' => self.down(self.top, n),
            '@' | 'P' | 'X' => {
                let cells = &mut self.grid[y].cells;
                if x < cells.len() {
                    let n = n.min(self.cols);
                    match fin {
                        '@' => {
                            cells.splice(x..x, std::iter::repeat_n(blank, n));
                            cells.truncate(self.cols);
                        }
                        'P' => drop(cells.drain(x..(x + n).min(cells.len()))),
                        _ => cells.iter_mut().skip(x).take(n).for_each(|c| *c = blank),
                    }
                }
            }
            'r' => {
                let last = if q == 0 { self.rows } else { q.min(self.rows) };
                if n < last {
                    (self.top, self.bottom) = (n - 1, last - 1);
                    (self.x, self.y) = (0, 0);
                }
            }
            's' => self.saved = (self.x, self.y),
            'u' => self.restore(),
            _ => {}
        }
    }

    fn restore(&mut self) {
        (self.x, self.y) = (self.saved.0.min(self.cols - 1), self.saved.1.min(self.rows - 1));
    }

    fn feed(&mut self, s: &str) {
        let mut it = s.chars().peekable();
        while let Some(c) = it.next() {
            match c {
                '\u{1b}' => match it.next() {
                    Some('[') => {
                        let mut arg = String::new();
                        for d in it.by_ref() {
                            if ('@'..='~').contains(&d) {
                                self.csi(&arg, d);
                                break;
                            }
                            arg.push(d);
                        }
                    }
                    // Titles, links, pictures: up to their end mark.
                    Some(']' | 'P' | '_' | '^' | 'X') => {
                        while let Some(d) = it.next() {
                            if d == '\u{7}' || (d == '\u{1b}' && it.next_if_eq(&'\\').is_some()) {
                                break;
                            }
                        }
                    }
                    Some('(' | ')' | '*' | '+' | '#' | ' ' | '%') => drop(it.next()),
                    Some('7') => self.saved = (self.x, self.y),
                    Some('8') => self.restore(),
                    Some('D') => self.line_feed(),
                    Some('E') => {
                        self.x = 0;
                        self.line_feed();
                    }
                    Some('M') if self.y == self.top => self.down(self.top, 1),
                    Some('M') => self.y = self.y.saturating_sub(1),
                    Some('c') => *self = Term { back: std::mem::take(&mut self.back), ..Term::new(self.cols, self.rows) },
                    _ => {}
                },
                '\n' | '\u{b}' | '\u{c}' => self.line_feed(),
                '\r' => self.x = 0,
                '\u{8}' => self.x = self.x.min(self.cols - 1).saturating_sub(1),
                '\t' => self.x = ((self.x / 8 + 1) * 8).min(self.cols - 1),
                c if c.is_control() => {}
                c => self.print(c),
            }
        }
    }

    /// Everything above the screen and on it, with lines that ran on joined again.
    fn lines(&self) -> Vec<String> {
        let mut out: Vec<String> = vec![];
        let mut on = false;
        for r in self.back.iter().chain(&self.grid) {
            match out.last_mut() {
                Some(l) if on => l.push_str(&r.text()),
                _ => out.push(r.text()),
            }
            on = r.wrapped;
        }
        out
    }
}

/// Output with where it starts and the terminal's sizes over time, (from byte, columns, rows).
pub struct Output {
    pub data: Vec<u8>,
    pub start: u64,
    pub sizes: Vec<(u64, u16, u16)>,
}

/// The lines a terminal would show after this output.
pub fn replay(o: &Output) -> Vec<String> {
    let at = |off: u64| (off.saturating_sub(o.start) as usize).min(o.data.len());
    // The newest size already in force at the start, then every later one.
    let first = o.sizes.iter().rposition(|s| s.0 <= o.start).unwrap_or(0);
    let mut sizes = o.sizes[first.min(o.sizes.len())..].iter().peekable();
    let (c, r) = sizes.next().map_or((80, 24), |s| (s.1, s.2));
    let mut t = Term::new(c as usize, r as usize);
    // The oldest output is dropped mid-line: start at the next one.
    let mut from = if o.start > 0 { o.data.iter().position(|b| *b == b'\n').map_or(0, |i| i + 1) } else { 0 };
    for s in sizes {
        let to = at(s.0);
        if to > from {
            t.feed(&String::from_utf8_lossy(&o.data[from..to]));
            from = to;
        }
        t.resize(s.1 as usize, s.2 as usize);
    }
    t.feed(&String::from_utf8_lossy(&o.data[from..]));
    t.lines()
}

/// Frames, logos drawn with blocks or dots, and dotted spinners.
fn drawing(c: char) -> bool {
    matches!(c, '\u{2500}'..='\u{259f}' | '\u{2800}'..='\u{28ff}')
}

/// Part of an agent's own interface, not something it said: spinners, key hints, the empty input box.
fn interface(l: &str) -> bool {
    let t = l.trim();
    let low = t.to_lowercase();
    const HINTS: [&str; 20] = [
        "esc to interrupt", "esc to cancel", "for shortcuts", "shift+tab", "ctrl+o to", "ctrl+r to", "ctrl+t to", "ctrl+c to", "ctrl+b to", "enter to confirm", "enter to select",
        "bypass permissions on", "accept edits on", "plan mode on", "auto mode on", "context left until", "% context left", "to navigate", "ask codex to do anything", "press enter to continue",
    ];
    if t.chars().count() < 160 && HINTS.iter().any(|h| low.contains(h)) {
        return true;
    }
    if matches!(t, ">" | "❯" | "›") || ["> Try \"", "❯ Try \"", "› Try \""].iter().any(|p| t.starts_with(p)) {
        return true;
    }
    // "✻ Thinking… (12s · 340 tokens)", "✻ Baked for 32s".
    let mut c = t.chars();
    if c.next().is_some_and(|f| "✻✽✶✳✢✺✹·∗*•".contains(f)) {
        let rest = c.as_str().trim();
        let word = rest.split_whitespace().next().unwrap_or("");
        let took = rest.strip_prefix(word).is_some_and(|r| r.trim_start().strip_prefix("for ").is_some_and(|d| d.starts_with(|x: char| x.is_ascii_digit()) && d.len() < 24));
        return (rest.ends_with('…') || rest.contains("… (")) && rest.chars().count() < 160 || (took && !t.starts_with(['*', '•']));
    }
    false
}

/// A tool call, as Claude ("⏺ Bash(ls)"), Codex ("• Ran ls") or Copilot ("● Read file") shows it.
fn tool(l: &str) -> bool {
    let t = l.trim();
    if t.starts_with('⎿') {
        return true;
    }
    let Some(rest) = t.strip_prefix(['⏺', '•', '●']).map(str::trim) else { return false };
    if let Some((name, _)) = rest.split_once('(') {
        if name.starts_with(char::is_uppercase) && name.split_whitespace().count() <= 3 && name.chars().all(|c| c.is_alphanumeric() || "_-: ".contains(c)) && !name.ends_with(' ') && rest.ends_with([')', '…']) {
            return true;
        }
    }
    const DID: [&str; 14] = ["Ran", "Running", "Explored", "Exploring", "Read", "Reading", "Edited", "Added", "Deleted", "Listed", "Searched", "Called", "Calling", "Updated Plan"];
    // "Added a test." is something it said; "Added src/a.rs (+3 -0)" is a tool.
    let does = |w: &str| rest.strip_prefix(w).is_some_and(|r| r.is_empty() || r.starts_with(' '));
    match DID.iter().find(|w| does(w)) {
        Some(&("Ran" | "Running" | "Explored" | "Exploring" | "Called" | "Calling" | "Updated Plan")) => !rest.ends_with('.'),
        Some(w) => rest[w.len()..].split_whitespace().next().is_none_or(|x| x.contains(['/', '.', '*', '"'])) && !rest.ends_with('.'),
        None => false,
    }
}

/// Screen lines to read on a phone: no frames, no repeats, one blank line at most.
/// `agent`: a coding agent drew them, so its interface goes too (a plain shell keeps everything).
pub fn readable(lines: &[String], agent: bool) -> String {
    let mut out: Vec<String> = vec![];
    // "Downloading 40%" and "Downloading 41%" are one line that moved on.
    let still = |s: &str| s.contains('%').then(|| s.chars().filter(|c| !c.is_ascii_digit() && *c != ' ').collect::<String>());
    let mut skip = false;
    for line in lines {
        // A line inside a box: the frame and its padding go.
        let bar = ['│', '┃'];
        let t = line.trim();
        let line = match t.strip_prefix(bar).and_then(|x| x.strip_suffix(bar)) {
            Some(x) if agent => x.strip_prefix(' ').unwrap_or(x),
            _ => line.as_str(),
        };
        let l: String = line.chars().map(|c| if drawing(c) || c == '\u{a0}' { ' ' } else { c }).collect();
        // A tool call goes with the indented output under it.
        if agent && (tool(line) || (skip && l.starts_with("  ") && !l.trim().is_empty())) {
            skip = true;
            continue;
        }
        skip = false;
        if agent && interface(&l) {
            continue;
        }
        let body = l.trim();
        if body.is_empty() {
            if out.last().is_some_and(|x| !x.is_empty()) {
                out.push(String::new());
            }
            continue;
        }
        let body = if agent { body.trim_start_matches(['⏺', '●']).trim_start() } else { body };
        // Indentation stays (code, trees); wide gaps between columns shrink.
        let mut s = " ".repeat((l.len() - l.trim_start().len()).min(12));
        let mut gap = 0;
        for c in body.chars() {
            gap = if c == ' ' { gap + 1 } else { 0 };
            if gap <= 2 {
                s.push(c);
            }
        }
        match out.last_mut() {
            Some(p) if *p == s => {}
            Some(p) if still(p).is_some() && still(p) == still(&s) => *p = s,
            _ => out.push(s),
        }
    }
    while out.last().is_some_and(|x| x.is_empty()) {
        out.pop();
    }
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(s: &str, cols: u16, rows: u16) -> Vec<String> {
        let mut l = replay(&Output { data: s.as_bytes().to_vec(), start: 0, sizes: vec![(0, cols, rows)] });
        while l.last().is_some_and(|x| x.is_empty()) {
            l.pop();
        }
        l
    }

    #[test]
    fn redraws_leave_one_copy() {
        // A spinner on one line, then the same three lines drawn again and again (how Claude Code draws).
        let mut s = String::from("start\r\n");
        for i in 0..50 {
            s += &format!("\r✻ Thinking… ({i}s)");
        }
        s += "\r\x1b[KDone.\r\n";
        for i in 0..20 {
            s += &format!("count {i}\r\n> typed\r\nfooter\r\n\x1b[3A\x1b[J");
        }
        s += "The end\r\n";
        assert_eq!(show(&s, 80, 10), ["start", "Done.", "The end"]);
    }

    #[test]
    fn scrolls_wraps_and_edits() {
        assert_eq!(show("a\r\nb\r\nc\r\nd\r\ne", 10, 3), ["a", "b", "c", "d", "e"], "what scrolled off is kept");
        assert_eq!(show("abcdefghijkl\r\nx", 5, 4), ["abcdefghijkl", "x"], "wrapped lines join again");
        assert_eq!(show("echx\x08\x1b[Ko\t|", 40, 4), ["echo    |"]);
        assert_eq!(show("one\r\ntwo\r\nthree\x1b[2;1H\x1b[M", 20, 4), ["one", "three"]);
        assert_eq!(show("abc\x1b[1;2H\x1b[P\x1b[1;1H\x1b[@", 20, 4), [" ac"]);
        assert_eq!(show("日本 ok\r\ncafe\u{301}", 20, 4), ["日本 ok", "cafe\u{301}"]);
        assert_eq!(show("old\r\n\x1b[2J\x1b[3J\x1b[Hnew", 20, 2), ["new"], "a full clear drops the lines above too");
        assert_eq!(show("shell\r\n\x1b[?1049hfull screen\x1b[?1049lback", 20, 4), ["shell", "back"]);
        // History written above a fixed bottom part (how Codex draws).
        assert_eq!(show("\x1b[4;1Hinput\x1b[1;3r\x1b[3;1H\r\none\r\ntwo\r\nthree\r\nfour\x1b[r", 20, 4).iter().filter(|l| !l.is_empty()).cloned().collect::<Vec<_>>(), ["one", "two", "three", "four", "input"]);
    }

    #[test]
    fn survives_odd_input() {
        for s in ["\x1b", "\x1b[", "\x1b[99999999999;0H", "\x1b[0;0r\x1b[999S\x1b[999T\x1b[999L\x1b[999M", "\x1b]0;title", "\u{301}", "\x1b[5;2r\x1b[A\x1bM\x1bM", "\x1b[?1049h\x1b[?1049h\x1b[?1049l\x1b[?1049l", "\x1b[9999@\x1b[18446744073709551615C日"] {
            show(s, 2, 2);
            show(&format!("ab{s}cd\r\n{s}"), 3, 3);
        }
        let o = Output { data: "half\r\nwhole one\r\nnext".into(), start: 500, sizes: vec![(0, 80, 24), (510, 3, 2), (512, 120, 40), (9999, 5, 5)] };
        assert!(replay(&o).concat().contains("next") && !replay(&o).concat().contains("half"));
        assert_eq!(replay(&Output { data: b"x".to_vec(), start: 0, sizes: vec![] })[0], "x");
    }

    /// Any recording: SCREEN=file [COLS=100 ROWS=30] cargo test -p corral-core recording -- --ignored --nocapture
    #[test]
    #[ignore]
    fn recording() {
        let n = |k: &str, d| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
        let Ok(f) = std::env::var("SCREEN") else { return };
        let o = Output { data: std::fs::read(f).unwrap(), start: 0, sizes: vec![(0, n("COLS", 100), n("ROWS", 30))] };
        let t = std::time::Instant::now();
        let l = replay(&o);
        println!("{} bytes in {:?}\n{}", o.data.len(), t.elapsed(), readable(&l, std::env::var("SHELL_CHAT").is_err()));
    }

    #[test]
    fn interface_is_left_out() {
        let l: Vec<String> = ["╭────╮", "│ Hello │", "╰────╯", "⏺ I'll look at it.", "⏺ Bash(ls -la)", "  ⎿  12 lines", "✻ Pondering… (12s · ↑ 340 tokens · esc to interrupt)", "✻ Baked for 32s", "", "", "❯", "  ? for shortcuts", "* a real point", "* call me (soon)", "  indented code"].map(String::from).to_vec();
        assert_eq!(readable(&l, true), "Hello\n\nI'll look at it.\n\n* a real point\n* call me (soon)\n  indented code");
        let cx: Vec<String> = ["› Fix it", "", "• I'll split the file.", "  It's long.", "", "• Ran cargo test", "  └ running 18 tests", "    ok", "", "• Explored", "  └ Read a.rs", "• Edited src/a.rs (+3 -0)", "    1 + new line", "", "• Added a test for it.", "• Read the notes first", "  and then go on"].map(String::from).to_vec();
        assert_eq!(readable(&cx, true), "› Fix it\n\n• I'll split the file.\n  It's long.\n\n• Added a test for it.\n• Read the notes first\n  and then go on");
        let sh: Vec<String> = ["$ make", "Fetching  10%", "Fetching  55%", "Fetching 100%", "ok", "ok", "press ? for shortcuts"].map(String::from).to_vec();
        assert_eq!(readable(&sh, false), "$ make\nFetching 100%\nok\npress ? for shortcuts");
    }
}
