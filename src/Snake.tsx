// Snake, the way it looked on a green Nokia screen. ⌘K › Snake, or the Nokia style's footer.
// Arrows or WASD to steer, space to pause, Esc to close. Best score is kept on this Mac.
import { useEffect, useRef, useState } from "react";
import { onGraphicsReset } from "./graphics";

const W = 24;
const H = 16;
const CELL = 14;
const INK = "#1b2410";
const BEST = "corral.snakeBest";

type P = { x: number; y: number };

export function Snake({ onClose }: { onClose: () => void }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const [score, setScore] = useState(0);
  const [best, setBest] = useState(() => { try { return Number(localStorage.getItem(BEST)) || 0; } catch { return 0; } });
  const [state, setState] = useState<"ready" | "play" | "pause" | "over">("ready");
  const game = useRef({ snake: [{ x: 8, y: 8 }, { x: 7, y: 8 }, { x: 6, y: 8 }] as P[], dir: { x: 1, y: 0 }, next: { x: 1, y: 0 }, food: { x: 15, y: 8 } as P, score: 0 });
  const stateRef = useRef(state);
  stateRef.current = state;

  const reset = () => {
    game.current = { snake: [{ x: 8, y: 8 }, { x: 7, y: 8 }, { x: 6, y: 8 }], dir: { x: 1, y: 0 }, next: { x: 1, y: 0 }, food: spot([{ x: 8, y: 8 }, { x: 7, y: 8 }, { x: 6, y: 8 }]), score: 0 };
    setScore(0);
    setState("play");
  };

  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      // ⌘W, ⌘K and friends keep working; the game only takes plain keys.
      if (e.metaKey || e.ctrlKey || e.altKey) return;
      const g = game.current;
      const k = e.key.toLowerCase();
      const turn = (x: number, y: number) => {
        // No reversing straight into yourself.
        if (g.dir.x !== -x || g.dir.y !== -y) g.next = { x, y };
      };
      if (k === "escape") return void (e.preventDefault(), e.stopImmediatePropagation(), onClose());
      if (k === " " || k === "enter") {
        e.preventDefault();
        e.stopImmediatePropagation();
        const s = stateRef.current;
        if (s === "ready" || s === "over") reset();
        else setState(s === "play" ? "pause" : "play");
        return;
      }
      if (k === "arrowup" || k === "w") turn(0, -1);
      else if (k === "arrowdown" || k === "s") turn(0, 1);
      else if (k === "arrowleft" || k === "a") turn(-1, 0);
      else if (k === "arrowright" || k === "d") turn(1, 0);
      else return;
      e.preventDefault();
      e.stopImmediatePropagation();
      if (stateRef.current === "ready") setState("play");
    };
    window.addEventListener("keydown", key, true);
    return () => window.removeEventListener("keydown", key, true);
  }, [onClose]);

  useEffect(() => onGraphicsReset(() => draw(canvas.current, game.current.snake, game.current.food), canvas.current), []);

  useEffect(() => {
    draw(canvas.current, game.current.snake, game.current.food);
    if (state !== "play") return;
    const speed = 120;
    const t = window.setInterval(() => {
      const g = game.current;
      g.dir = g.next;
      // Walls wrap round, like the later Nokia versions.
      const head = { x: (g.snake[0].x + g.dir.x + W) % W, y: (g.snake[0].y + g.dir.y + H) % H };
      const eats = head.x === g.food.x && head.y === g.food.y;
      // The tail moves out of the way this tick unless the snake grows.
      const body = eats ? g.snake : g.snake.slice(0, -1);
      if (body.some((p) => p.x === head.x && p.y === head.y)) {
        setState("over");
        if (g.score > best) {
          setBest(g.score);
          try { localStorage.setItem(BEST, String(g.score)); } catch { /* ignore */ }
        }
        return;
      }
      g.snake.unshift(head);
      if (eats) {
        g.score += 1;
        setScore(g.score);
        g.food = spot(g.snake);
      } else g.snake.pop();
      draw(canvas.current, g.snake, g.food);
    }, speed);
    return () => window.clearInterval(t);
  }, [state, best]);

  return (
    <div className="scrim" onMouseDown={onClose}>
      <div className="snake" role="dialog" aria-modal aria-label="Snake" onMouseDown={(e) => e.stopPropagation()}>
        <div className="snake-h">
          <span>Snake</span>
          <span>{String(score).padStart(4, "0")}</span>
        </div>
        <canvas ref={canvas} width={W * CELL} height={H * CELL} role="img" aria-label={`Snake board, score ${score}`} />
        <div className="snake-f">
          <span>{state === "ready" ? "Space to start" : state === "pause" ? "Paused · space" : state === "over" ? "Game over · space" : "Arrows to steer"}</span>
          <span>Best {best}</span>
        </div>
      </div>
    </div>
  );
}

function spot(snake: P[]): P {
  const taken = new Set(snake.map((s) => s.y * W + s.x));
  const free: P[] = [];
  for (let y = 0; y < H; y++) for (let x = 0; x < W; x++) if (!taken.has(y * W + x)) free.push({ x, y });
  return free[Math.floor(Math.random() * free.length)] ?? { x: 0, y: 0 };
}

function draw(c: HTMLCanvasElement | null, snake: P[], food: P) {
  const ctx = c?.getContext("2d");
  if (!c || !ctx) return;
  ctx.clearRect(0, 0, c.width, c.height);
  ctx.fillStyle = INK;
  // Each segment is a block with a 1px gap, like LCD pixels.
  for (const p of snake) ctx.fillRect(p.x * CELL + 1, p.y * CELL + 1, CELL - 2, CELL - 2);
  const f = 3;
  ctx.fillRect(food.x * CELL + f, food.y * CELL + 1, CELL - 2 * f, CELL - 2);
  ctx.fillRect(food.x * CELL + 1, food.y * CELL + f, CELL - 2, CELL - 2 * f);
}
