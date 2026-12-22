/** Whether a terminal may hold unsent words after these keys: Enter, ⌃C and ⌃U empty it, history and typing fill it. */
export function draftAfter(before: boolean, keys: string): boolean {
  if (keys === "\x03" || keys === "\x15") return false;
  if (/^\x1b(\[|O)[AB]$/.test(keys) || keys.startsWith("\x1b[200~")) return true;
  if (keys.startsWith("\x1b")) return before; // arrows, focus reports, replies to the terminal
  return !keys.endsWith("\r");
}
