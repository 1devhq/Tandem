import { FitAddon } from '@xterm/addon-fit';
import { Terminal } from '@xterm/xterm';

export interface TerminalSize {
  cols: number;
  rows: number;
}

export interface TerminalInstance {
  open(container: HTMLElement): void;
  write(data: string): void;
  clear(): void;
  focus(): void;
  fit(): TerminalSize | null;
  onData(handler: (data: string) => void): () => void;
  onResize(handler: (size: TerminalSize) => void): () => void;
  dispose(): void;
}

export type TerminalFactory = () => TerminalInstance;

const XTERM_THEME = {
  background: '#0b0e12',
  foreground: '#e6edf3',
  cursor: '#58a6ff',
  cursorAccent: '#0b0e12',
  selectionBackground: '#264f78',
  black: '#1c2128',
  red: '#f85149',
  green: '#3fb950',
  yellow: '#d29922',
  blue: '#58a6ff',
  magenta: '#bc8cff',
  cyan: '#39c5cf',
  white: '#b1bac4',
  brightBlack: '#6e7681',
  brightRed: '#ff7b72',
  brightGreen: '#56d364',
  brightYellow: '#e3b341',
  brightBlue: '#79c0ff',
  brightMagenta: '#d2a8ff',
  brightCyan: '#56d4dd',
  brightWhite: '#f0f6fc',
};

export function createXtermTerminal(): TerminalInstance {
  const terminal = new Terminal({
    cursorBlink: true,
    cursorStyle: 'block',
    scrollback: 5000,
    fontSize: 12.5,
    lineHeight: 1.35,
    fontFamily: "'SF Mono', ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace",
    theme: XTERM_THEME,
    allowProposedApi: false,
  });

  const fitAddon = new FitAddon();
  terminal.loadAddon(fitAddon);

  const disposables: Array<{ dispose(): void }> = [];
  let openedContainer: HTMLElement | null = null;
  let disposed = false;

  return {
    open(container: HTMLElement): void {
      if (disposed) return;
      openedContainer = container;
      terminal.open(container);
    },

    write(data: string): void {
      if (disposed || data.length === 0) return;
      terminal.write(data);
    },

    clear(): void {
      if (disposed) return;
      terminal.reset();
    },

    focus(): void {
      if (disposed) return;
      terminal.focus();
    },

    fit(): TerminalSize | null {
      if (disposed || !openedContainer) return null;
      const rect = openedContainer.getBoundingClientRect();
      if (rect.width < 20 || rect.height < 20) {
        return null;
      }
      try {
        fitAddon.fit();
        const cols = Math.max(2, terminal.cols);
        const rows = Math.max(2, terminal.rows);
        return { cols, rows };
      } catch {
        return null;
      }
    },

    onData(handler: (data: string) => void): () => void {
      if (disposed) return () => {};
      const disposable = terminal.onData(handler);
      disposables.push(disposable);
      return () => disposable.dispose();
    },

    onResize(handler: (size: TerminalSize) => void): () => void {
      if (disposed) return () => {};
      const disposable = terminal.onResize(({ cols, rows }) => {
        if (cols > 0 && rows > 0) {
          handler({ cols, rows });
        }
      });
      disposables.push(disposable);
      return () => disposable.dispose();
    },

    dispose(): void {
      if (disposed) return;
      disposed = true;
      for (const item of disposables.splice(0)) {
        try {
          item.dispose();
        } catch {
          // Ignore disposal errors from partially torn-down xterm instances.
        }
      }
      try {
        fitAddon.dispose();
      } catch {
        // Ignore fitAddon disposal errors.
      }
      terminal.dispose();
      openedContainer = null;
    },
  };
}
