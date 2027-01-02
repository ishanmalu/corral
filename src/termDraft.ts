/** What the terminal sends by itself (focus, mouse, answers to the program's questions), not something you typed. */
export const isReport = (keys: string) => /^(\x1b\[([IO]|<[\d;]+[Mm]|M[\s\S]{3}|[?>=]?[\d;]*\$?[cnRy])|\x1b\][\s\S]*|\x1bP[\s\S]*)$/.test(keys);

/** Only "you came to this window" or "you left it". Agents read the clipboard on that and put up a banner, so it isn't passed on. */
export const isFocusReport = (keys: string) => keys === "\x1b[I" || keys === "\x1b[O";

/** Whether a terminal may hold unsent words after these keys: Enter, ⌃C and ⌃U empty it, history and typing fill it. */
export function draftAfter(before: boolean, keys: string): boolean {
  if (keys === "\x03" || keys === "\x15") return false;
  if (/^\x1b(\[|O)[AB]$/.test(keys) || keys.startsWith("\x1b[200~")) return true;
  if (keys.startsWith("\x1b")) return before; // arrows, focus reports, replies to the terminal
  return !keys.endsWith("\r");
}

/** A sign or bracket made with ⌥, as on Finnish, German and other keyboards (⌥2 is @). Those are typed; every other ⌥ key stays a command for the agent. */
export const optionSign = (e: { key: string; altKey: boolean; ctrlKey: boolean; metaKey: boolean }) =>
  e.altKey && !e.ctrlKey && !e.metaKey && /^[!-/:-@[-`{-~]$/.test(e.key);

const RULE = /^\s*[╭╰┌└]?[─━]{8}/;
/** Where the words you haven't sent are on the screen: an agent's input box, or the shell line the cursor is on. */
export function promptAt(rows: string[], wrapped: (row: number) => boolean, cursor: number): { row: number; col: number; last: number; box: boolean } | null {
  for (let i = rows.length - 1; i >= 0; i--) {
    const sign = /^\s*[│┃]?\s*[❯›>!]\s/.exec(rows[i])?.[0];
    if (!sign) continue;
    // Claude draws a line above and below its box; Codex leaves an empty row after it.
    const lined = i > 0 && RULE.test(rows[i - 1]);
    if (!lined && !/›\s(?!\d+\. )/.test(rows[i])) continue; // "› 1. Yes" is a choice
    let end = i + 1;
    while (end < rows.length && !(lined ? RULE.test(rows[end]) : !rows[end].trim())) end++;
    return { row: i, col: sign.length, last: end - 1, box: true };
  }
  let row = cursor, last = cursor;
  while (row > 0 && wrapped(row)) row--;
  while (last + 1 < rows.length && wrapped(last + 1)) last++;
  // lean: a prompt whose own text holds one of these signs starts the selection early; deleting still works.
  const sign = /^.*?[%$#❯➜»>]\s/.exec(rows[row] ?? "")?.[0];
  return sign ? { row, col: sign.length, last, box: false } : null;
}

/** The words themselves, with the lines the box only broke to fit put back together. */
export function promptText(rows: string[], p: { row: number; col: number; last: number; box: boolean }, cols: number): string {
  let text = rows[p.row].slice(p.col);
  for (let i = p.row + 1; i <= p.last; i++) {
    const next = p.box ? rows[i].replace(/^ {1,2}/, "") : rows[i];
    const broke = rows[i - 1].length + 1 + (/^\S*/.exec(next)?.[0].length ?? 0) > cols - 3;
    text += (!p.box ? "" : broke && next ? " " : "\n") + next;
  }
  return text;
}
