import { Component, type ReactNode } from "react";

/** Keeps one broken page from blanking the whole app (and its running terminals). */
export class Guard extends Component<{ name: string; onClose?: () => void; children: ReactNode }, { err: string | null }> {
  state = { err: null as string | null };

  static getDerivedStateFromError(e: unknown) {
    return { err: e instanceof Error ? e.message : String(e) };
  }

  componentDidCatch(e: unknown) {
    console.error(`[${this.props.name}]`, e);
  }

  render() {
    if (!this.state.err) return this.props.children;
    return (
      <div className="guard" role="alertdialog" aria-label={`${this.props.name} hit an error`}>
        <b>{this.props.name} hit an error</b>
        <p className="dim">Your chats and terminals are fine. {this.props.onClose ? "Close this and open it again." : "Try again, or restart Corral if it keeps happening."}</p>
        <code>{this.state.err}</code>
        <button className="btn primary" autoFocus onClick={() => (this.props.onClose ? this.props.onClose() : this.setState({ err: null }))}>{this.props.onClose ? "Close" : "Try again"}</button>
      </div>
    );
  }
}
