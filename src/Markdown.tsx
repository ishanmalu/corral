// Replies as readable text: code, headings, bold and lists. React escapes everything,
// so model output can never inject markup.
import { Fragment } from "react";

type Leaf = (p: { text: string }) => JSX.Element;
const Plain: Leaf = ({ text }) => <>{text}</>;

function Inline({ text, As }: { text: string; As: Leaf }) {
  return (
    <>
      {text.split(/(`[^`\n]+`|\*\*[^*\n]+\*\*)/).map((s, i) =>
        s.length > 2 && s[0] === "`" && s.endsWith("`") ? <code key={i}><As text={s.slice(1, -1)} /></code>
          : s.length > 4 && s.startsWith("**") && s.endsWith("**") ? <strong key={i}><Inline text={s.slice(2, -2)} As={As} /></strong>
          : <As key={i} text={s} />,
      )}
    </>
  );
}

/** `As` draws the plain words, e.g. with links in them. */
export function Markdown({ text, As = Plain }: { text: string; As?: Leaf }) {
  return (
    <>
      {text.split(/```/).map((p, i) => {
        if (i % 2) {
          const nl = p.indexOf("\n");
          const lang = nl > 0 ? p.slice(0, nl).trim() : "";
          return <pre key={i} className="m-code" data-lang={lang || undefined}><code>{(nl >= 0 ? p.slice(nl + 1) : p).replace(/\n$/, "")}</code></pre>;
        }
        return (
          <span key={i} className="m-text">
            {p.split("\n").map((l, j) => {
              const h = l.match(/^#{1,6}\s+(.+?)\s*#*$/);
              return <Fragment key={j}>{j > 0 && "\n"}{h ? <strong className="m-h"><Inline text={h[1]} As={As} /></strong> : <Inline text={l.replace(/^(\s*)[-*+]\s+/, "$1• ")} As={As} />}</Fragment>;
            })}
          </span>
        );
      })}
    </>
  );
}
