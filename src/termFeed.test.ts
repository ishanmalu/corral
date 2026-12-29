import { describe, expect, test } from "bun:test";
import { Feed, type Snapshot } from "./termFeed";

const bytes = (s: string) => new TextEncoder().encode(s);
/** A pretend screen, and a pretend Corral that keeps one program's output. */
function setup() {
  const s = { text: "", fresh: [] as boolean[], caught: 0, asked: 0 };
  const kept = { run: 0, text: "" };
  let hold: Promise<void> | null = null;
  let fail = 0;
  const feed = new Feed(
    { write: (d) => (s.text += new TextDecoder().decode(d)), clear: () => (s.text = ""), fresh: (again) => { s.fresh.push(again); if (again) s.text += "|"; }, caughtUp: () => s.caught++ },
    async (): Promise<Snapshot> => {
      s.asked++;
      const now = { run: kept.run, end: kept.text.length, data: bytes(kept.text) };
      if (hold) await hold;
      if (fail-- > 0) throw new Error("no");
      return now;
    },
  );
  const start = () => { kept.run++; kept.text = ""; };
  /** The program prints; `lost` means the window never hears of it. */
  const print = (t: string, lost = false) => { const at = kept.text.length; kept.text += t; if (!lost) feed.push(kept.run, at, bytes(t)); };
  const pause = () => { let go = () => {}; hold = new Promise((r) => (go = r)); return () => { hold = null; go(); }; };
  const settle = async () => { for (let i = 0; i < 10; i++) await Promise.resolve(); await feed.catchUp(); };
  return { s, kept, feed, start, print, pause, settle, failing: (n: number) => (fail = n) };
}

describe("terminal feed", () => {
  test("a chat started here", async () => {
    const t = setup();
    t.feed.begin();
    t.start();
    t.print("hello ");
    t.print("world");
    expect(t.s.text).toBe("hello world");
    expect(t.s.fresh).toEqual([false]);
  });

  test("a chat restarted elsewhere shows its new output", async () => {
    const t = setup();
    t.feed.begin();
    t.start();
    t.print("a long first run");
    t.start();
    t.print("new");
    expect(t.s.text).toBe("a long first run|new");
  });

  test("last words of a replaced program are left out", () => {
    const t = setup();
    t.feed.begin();
    t.start();
    t.print("old");
    t.start();
    t.print("new");
    t.feed.push(1, 3, bytes(" bye"));
    t.print("er");
    expect(t.s.text).toBe("old|newer");
  });

  test("a stopped chat on screen, started from the phone", async () => {
    const t = setup();
    t.start();
    t.print("hi");
    t.print(" there");
    await t.settle();
    expect(t.s.text).toBe("hi there");
    expect(t.s.caught).toBe(1);
  });

  test("a missing piece is fetched again", async () => {
    const t = setup();
    t.feed.begin();
    t.start();
    t.print("one ");
    t.print("two ", true);
    t.print("three");
    await t.settle();
    expect(t.s.text).toBe("one two three");
    t.print("!");
    expect(t.s.text).toBe("one two three!");
  });

  test("output during catch-up comes once, and asking twice fetches once", async () => {
    const t = setup();
    t.start();
    t.kept.text = "before ";
    const go = t.pause();
    const a = t.feed.catchUp(), b = t.feed.catchUp();
    t.print("during ");
    go();
    await Promise.all([a, b]);
    t.print("after");
    expect(t.s.text).toBe("before during after");
    expect(t.s.asked).toBe(1);
  });

  test("restarted in the middle of catching up", async () => {
    const t = setup();
    t.start();
    t.kept.text = "first run, quite long";
    const go = t.pause();
    const done = t.feed.catchUp();
    t.start();
    t.feed.begin();
    t.print("second");
    go();
    await done;
    t.print(" goes on");
    expect(t.s.text).toBe("first run, quite long|second goes on");
  });

  test("the program ended before it could be fetched: keep what's there", async () => {
    const t = setup();
    t.feed.begin();
    t.start();
    t.print("one ");
    const run = t.kept.run;
    t.kept.run = 0;
    t.feed.push(run, 9, bytes("end"));
    await t.settle();
    expect(t.s.text).toBe("one end");
  });

  test("a failed fetch is tried again", async () => {
    const t = setup();
    t.start();
    t.kept.text = "ok";
    t.failing(1);
    await t.feed.catchUp();
    expect(t.s.text).toBe("ok");
  });
});
