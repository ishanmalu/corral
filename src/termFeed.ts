// Puts a chat's output on screen exactly once and in order. Output is numbered by
// byte within one run of the program; every start of a program is a new run. That
// covers chats restarted elsewhere (the phone, a move to another account), pieces
// that went missing, and the last words of a program that was already replaced.
export interface Snapshot { run: number; end: number; data: Uint8Array }
export interface Screen {
  write: (data: Uint8Array) => void;
  /** Wipe it: the whole kept output follows. */
  clear: () => void;
  /** A new program starts here; `again` when an earlier one's output is above. */
  fresh: (again: boolean) => void;
  /** The kept output has just been drawn. */
  caughtUp: () => void;
}
type Piece = [run: number, offset: number, data: Uint8Array];

export class Feed {
  run = 0;
  end = 0;
  /** What's on screen matches run and end, so new output can follow it. */
  ready = false;
  private waiting: Piece[] = [];
  private busy: Promise<void> | null = null;

  constructor(private screen: Screen, private fetch: () => Promise<Snapshot>) {}

  push(run: number, offset: number, data: Uint8Array) {
    if (!this.ready) {
      this.waiting.push([run, offset, data]);
      this.catchUp();
      return;
    }
    if (run === this.run && offset > this.end) {
      // Something in between never arrived: draw it all again from what Corral kept.
      this.ready = false;
      this.waiting = [[run, offset, data]];
      this.catchUp();
      return;
    }
    this.put(run, offset, data);
  }

  /** Draws the kept output, then what came in meanwhile. Safe to call at any time. */
  catchUp(): Promise<void> {
    if (this.ready) return Promise.resolve();
    this.busy ??= this.load().finally(() => (this.busy = null));
    return this.busy;
  }

  /** Nothing was kept and a program is about to start: its output can go straight on. */
  begin() {
    if (!this.busy) this.ready = true;
  }

  private async load() {
    let kept: Snapshot | null = null;
    for (let i = 0; !kept && i < 3; i++) {
      kept = await this.fetch().catch(() => null);
      if (!kept) await new Promise((r) => setTimeout(r, 200 * (i + 1)));
    }
    // Run 0: the program has ended and nothing is kept. Leave what's on screen.
    if (kept?.run) {
      this.screen.clear();
      this.screen.write(kept.data);
      this.run = kept.run;
      this.end = kept.end;
      this.screen.caughtUp();
    }
    this.ready = true;
    const late = this.waiting;
    this.waiting = [];
    for (const p of late) this.put(...p);
  }

  private put(run: number, offset: number, data: Uint8Array) {
    if (run < this.run) return;
    if (run > this.run) {
      this.screen.fresh(this.end > 0);
      this.run = run;
      this.end = 0;
    }
    const stop = offset + data.length;
    if (stop <= this.end) return;
    const skip = Math.max(0, this.end - offset);
    this.screen.write(skip ? data.subarray(skip) : data);
    this.end = stop;
  }
}
