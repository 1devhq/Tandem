export interface ChatMeta {
  folder?: string;
  tags: string[];
}

export interface PromptTemplate {
  id: string;
  name: string;
  body: string;
}

export interface SlashCommand {
  command: string;
  label: string;
  description: string;
}

export const SLASH_COMMANDS: SlashCommand[] = [
  { command: '/preview', label: 'Preview context', description: 'Preview exact prompt & token estimate before sending' },
  { command: '/compact', label: 'Toggle compact mode', description: 'Switch between compact (8 msgs / 16 KiB) and standard context' },
  { command: '/export', label: 'Export Markdown', description: 'Copy the current conversation as Markdown' },
  { command: '/clear', label: 'Clear composer', description: 'Clear the current draft text' },
  { command: '/template', label: 'Insert template', description: 'Insert a saved prompt template' },
];

export const DEFAULT_PROMPT_TEMPLATES: PromptTemplate[] = [
  {
    id: 'review-diff',
    name: 'Review changes',
    body: 'Review the current changes for bugs, security risks, and edge cases. Keep feedback concise and cite exact files.',
  },
  {
    id: 'summarize',
    name: 'Summarize thread',
    body: 'Summarize the key decisions, open questions, and next concrete steps from this conversation.',
  },
  {
    id: 'debug-root',
    name: 'Root-cause debug',
    body: 'Diagnose the root cause before proposing a fix. List hypotheses, evidence, and the smallest safe change.',
  },
];

const CHAT_META_KEY = 'tandem.renaissance.chatMeta.v1';
const TEMPLATES_KEY = 'tandem.renaissance.promptTemplates.v1';
const PROMPT_HISTORY_KEY = 'tandem.renaissance.promptHistory.v1';
const MAX_PROMPT_HISTORY = 50;

function readStorage(key: string): string | null {
  try {
    return typeof localStorage !== 'undefined' ? localStorage.getItem(key) : null;
  } catch {
    return null;
  }
}

function writeStorage(key: string, value: string): void {
  try {
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem(key, value);
    }
  } catch {
    // Ignore storage quota or private-mode failures.
  }
}

export function loadAllChatMeta(): Record<string, ChatMeta> {
  const raw = readStorage(CHAT_META_KEY);
  if (!raw) return {};
  try {
    const parsed = JSON.parse(raw);
    if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) return {};
    const out: Record<string, ChatMeta> = {};
    for (const [id, value] of Object.entries(parsed)) {
      if (!value || typeof value !== 'object') continue;
      const obj = value as { folder?: unknown; tags?: unknown };
      const folder = typeof obj.folder === 'string' && obj.folder.trim() ? obj.folder.trim() : undefined;
      const tags = Array.isArray(obj.tags)
        ? Array.from(new Set(obj.tags.filter((t): t is string => typeof t === 'string' && t.trim().length > 0).map((t) => t.trim().toLowerCase())))
        : [];
      out[id] = { folder, tags };
    }
    return out;
  } catch {
    return {};
  }
}

export function saveAllChatMeta(meta: Record<string, ChatMeta>): void {
  writeStorage(CHAT_META_KEY, JSON.stringify(meta));
}

export function normalizeTag(raw: string): string {
  return raw.trim().toLowerCase().replace(/^#+/, '').replace(/\s+/g, '-');
}

export function loadPromptTemplates(): PromptTemplate[] {
  const raw = readStorage(TEMPLATES_KEY);
  if (!raw) return [...DEFAULT_PROMPT_TEMPLATES];
  try {
    const parsed = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [...DEFAULT_PROMPT_TEMPLATES];
    const valid = parsed.filter(
      (item): item is PromptTemplate =>
        item &&
        typeof item === 'object' &&
        typeof item.id === 'string' &&
        typeof item.name === 'string' &&
        typeof item.body === 'string'
    );
    return valid.length > 0 ? valid : [...DEFAULT_PROMPT_TEMPLATES];
  } catch {
    return [...DEFAULT_PROMPT_TEMPLATES];
  }
}

export function savePromptTemplates(templates: PromptTemplate[]): void {
  writeStorage(TEMPLATES_KEY, JSON.stringify(templates));
}

export function loadPromptHistory(): string[] {
  const raw = readStorage(PROMPT_HISTORY_KEY);
  if (!raw) return [];
  try {
    const parsed = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    return parsed.filter((s): s is string => typeof s === 'string' && s.trim().length > 0).slice(0, MAX_PROMPT_HISTORY);
  } catch {
    return [];
  }
}

export function pushPromptHistory(history: string[], prompt: string): string[] {
  const trimmed = prompt.trim();
  if (!trimmed) return history;
  const deduped = [trimmed, ...history.filter((h) => h !== trimmed)].slice(0, MAX_PROMPT_HISTORY);
  writeStorage(PROMPT_HISTORY_KEY, JSON.stringify(deduped));
  return deduped;
}

export function stripMarkdownToPlainText(md: string): string {
  return md
    .replace(/```[\s\S]*?```/g, (block) => block.replace(/^```[^\n]*\n?/, '').replace(/```$/, '').trim())
    .replace(/`([^`]+)`/g, '$1')
    .replace(/!\[([^\]]*)\]\([^)]+\)/g, '$1')
    .replace(/\[([^\]]+)\]\([^)]+\)/g, '$1')
    .replace(/^#{1,6}\s+/gm, '')
    .replace(/^\s*[-*+]\s+/gm, '• ')
    .replace(/(\*\*|__)(.*?)\1/g, '$2')
    .replace(/(\*|_)(.*?)\1/g, '$2')
    .replace(/^>\s?/gm, '')
    .trim();
}
