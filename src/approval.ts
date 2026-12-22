/** Nothing a person could judge: empty, spaces, or an empty value written out. */
export const blank = (s: unknown): boolean => typeof s !== "string" || /^\s*(null|undefined|\{\s*\}|\[\s*\])?\s*$/i.test(s);

/** What a tool call would do, in words. "" when it doesn't say: then nothing may offer Allow. */
export function askText(input: unknown, description?: unknown): string {
  const i = (input && typeof input === "object" ? input : {}) as Record<string, unknown>;
  const said = [i.command, i.file_path, i.path, i.pattern, i.url, i.query, i.description, description].find((x) => !blank(x));
  if (said) return String(said);
  const rest = Object.fromEntries(Object.entries(i).filter(([, v]) => v != null && v !== "" && !(typeof v === "string" && blank(v))));
  return Object.keys(rest).length ? JSON.stringify(rest) : "";
}
