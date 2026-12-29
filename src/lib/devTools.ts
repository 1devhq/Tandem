export interface DiffStats {
  files: number;
  hunks: number;
  additions: number;
  deletions: number;
}

export interface ErrorLocation {
  raw: string;
  path: string;
  line: number;
  column: number | null;
}

export interface TerminalSearchMatch {
  lineNumber: number;
  text: string;
}

export interface TerminalSearchResult {
  totalMatches: number;
  matches: TerminalSearchMatch[];
  truncated: boolean;
}

const STORAGE_PREFIX = 'tandem.devTools.v1.';
const FAVORITES_KEY = `${STORAGE_PREFIX}favorites`;
const LABELS_KEY = `${STORAGE_PREFIX}terminalLabels`;
const HISTORY_KEY = `${STORAGE_PREFIX}cmdHistory`;
const MAX_HISTORY_ITEMS = 50;
const MAX_SEARCH_MATCHES = 80;
const MAX_ERROR_LOCATIONS = 24;

// eslint-disable-next-line no-control-regex
const ANSI_ESCAPE_RE = /\x1B(?:\[[0-?]*[ -/]*[@-~]|\][^\x07]*(?:\x07|\x1B\\)|[@-Z\\-_])/g;
const ERROR_LOC_RE = /(?<![A-Za-z0-9_])((?:\.{0,2}\/)?[A-Za-z0-9_.\-/]+\.[A-Za-z0-9]{1,8}):(\d{1,6})(?::(\d{1,6}))?/g;

function readJson<T>(key: string, fallback: T): T {
  if (typeof localStorage === 'undefined') return fallback;
  try {
    const raw = localStorage.getItem(key);
    if (!raw) return fallback;
    return JSON.parse(raw) as T;
  } catch {
    return fallback;
  }
}

function writeJson(key: string, value: unknown): void {
  if (typeof localStorage === 'undefined') return;
  try {
    localStorage.setItem(key, JSON.stringify(value));
  } catch {
    // Ignore quota or storage restriction errors safely.
  }
}

export function stripAnsi(input: string): string {
  if (!input) return '';
  return input.replace(ANSI_ESCAPE_RE, '');
}

export function computeDiffStats(diff: string): DiffStats {
  const stats: DiffStats = { files: 0, hunks: 0, additions: 0, deletions: 0 };
  if (!diff) return stats;
  for (const line of diff.split('\n')) {
    if (line.startsWith('diff --git ')) {
      stats.files += 1;
    } else if (line.startsWith('@@')) {
      stats.hunks += 1;
    } else if (line.startsWith('+') && !line.startsWith('+++')) {
      stats.additions += 1;
    } else if (line.startsWith('-') && !line.startsWith('---')) {
      stats.deletions += 1;
    }
  }
  return stats;
}

export function joinWorkspacePath(workspace: string, relPath: string): string {
  const cleanWs = workspace.replace(/\/+$/, '');
  const cleanRel = relPath.replace(/^\/+/, '');
  if (!cleanWs) return cleanRel;
  if (!cleanRel) return cleanWs;
  return `${cleanWs}/${cleanRel}`;
}

export function loadFavoriteFiles(workspace: string): string[] {
  if (!workspace) return [];
  const all = readJson<Record<string, string[]>>(FAVORITES_KEY, {});
  const list = all[workspace];
  return Array.isArray(list) ? list.filter((p) => typeof p === 'string') : [];
}

export function toggleFavoriteFile(workspace: string, relPath: string): string[] {
  if (!workspace || !relPath) return loadFavoriteFiles(workspace);
  const all = readJson<Record<string, string[]>>(FAVORITES_KEY, {});
  const current = new Set(Array.isArray(all[workspace]) ? all[workspace] : []);
  if (current.has(relPath)) {
    current.delete(relPath);
  } else {
    current.add(relPath);
  }
  const next = [...current].sort((a, b) => a.localeCompare(b));
  all[workspace] = next;
  writeJson(FAVORITES_KEY, all);
  return next;
}

export function loadTerminalLabels(): Record<string, string> {
  const map = readJson<Record<string, string>>(LABELS_KEY, {});
  return typeof map === 'object' && map !== null ? map : {};
}

export function saveTerminalLabel(agent: string, label: string): void {
  const map = loadTerminalLabels();
  const trimmed = label.trim().slice(0, 48);
  if (trimmed) {
    map[agent] = trimmed;
  } else {
    delete map[agent];
  }
  writeJson(LABELS_KEY, map);
}

export function loadCommandHistory(workspace: string): string[] {
  if (!workspace) return [];
  const all = readJson<Record<string, string[]>>(HISTORY_KEY, {});
  const list = all[workspace];
  return Array.isArray(list) ? list.filter((c) => typeof c === 'string').slice(0, MAX_HISTORY_ITEMS) : [];
}

export function pushCommandHistory(workspace: string, command: string): string[] {
  const trimmed = command.trim();
  if (!workspace || !trimmed) return loadCommandHistory(workspace);
  const all = readJson<Record<string, string[]>>(HISTORY_KEY, {});
  const prev = Array.isArray(all[workspace]) ? all[workspace] : [];
  const next = [trimmed, ...prev.filter((item) => item !== trimmed)].slice(0, MAX_HISTORY_ITEMS);
  all[workspace] = next;
  writeJson(HISTORY_KEY, all);
  return next;
}

export function searchTerminalOutput(rawOutput: string, query: string): TerminalSearchResult {
  const needle = query.trim().toLowerCase();
  if (!needle || !rawOutput) {
    return { totalMatches: 0, matches: [], truncated: false };
  }
  const clean = stripAnsi(rawOutput);
  const lines = clean.split(/\r?\n/);
  const matches: TerminalSearchMatch[] = [];
  let totalMatches = 0;

  for (let i = 0; i < lines.length; i += 1) {
    const line = lines[i];
    if (line.toLowerCase().includes(needle)) {
      totalMatches += 1;
      if (matches.length < MAX_SEARCH_MATCHES) {
        matches.push({ lineNumber: i + 1, text: line });
      }
    }
  }

  return {
    totalMatches,
    matches,
    truncated: totalMatches > matches.length,
  };
}

export function parseErrorLocations(rawOutput: string): ErrorLocation[] {
  if (!rawOutput) return [];
  const clean = stripAnsi(rawOutput);
  const seen = new Set<string>();
  const locations: ErrorLocation[] = [];

  for (const match of clean.matchAll(ERROR_LOC_RE)) {
    const path = match[1];
    // Skip URLs or common timestamp-like strings
    if (path.startsWith('http') || path.startsWith('//') || path.includes('://')) continue;
    const prevChar = match.index && match.index > 0 ? clean[match.index - 1] : '';
    if (prevChar === ':') continue;
    const line = Number.parseInt(match[2], 10);
    const column = match[3] ? Number.parseInt(match[3], 10) : null;
    if (!Number.isFinite(line) || line <= 0) continue;
    const raw = column ? `${path}:${line}:${column}` : `${path}:${line}`;
    if (seen.has(raw)) continue;
    seen.add(raw);
    locations.push({ raw, path, line, column });
    if (locations.length >= MAX_ERROR_LOCATIONS) break;
  }

  return locations;
}

export function formatDurationCompact(ms: number): string {
  if (!Number.isFinite(ms) || ms < 0) return '—';
  if (ms < 1000) return `${Math.round(ms)}ms`;
  const sec = ms / 1000;
  if (sec < 60) return `${sec.toFixed(sec < 10 ? 1 : 0)}s`;
  const min = Math.floor(sec / 60);
  const rem = Math.round(sec % 60);
  return `${min}m ${rem}s`;
}
