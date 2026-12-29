import { beforeEach, describe, expect, it, vi } from 'vitest';
import {
  DEFAULT_PROMPT_TEMPLATES,
  loadAllChatMeta,
  loadPromptHistory,
  loadPromptTemplates,
  normalizeTag,
  pushPromptHistory,
  saveAllChatMeta,
  savePromptTemplates,
  stripMarkdownToPlainText,
} from './conversationMeta';

function createMemoryStorage(): Storage {
  const map = new Map<string, string>();
  return {
    get length() {
      return map.size;
    },
    clear: () => map.clear(),
    getItem: (key: string) => map.get(key) ?? null,
    key: (index: number) => Array.from(map.keys())[index] ?? null,
    removeItem: (key: string) => {
      map.delete(key);
    },
    setItem: (key: string, value: string) => {
      map.set(key, String(value));
    },
  };
}

describe('conversationMeta', () => {
  beforeEach(() => {
    vi.stubGlobal('localStorage', createMemoryStorage());
  });

  it('normalizes tags consistently', () => {
    expect(normalizeTag('  #Bug Fix  ')).toBe('bug-fix');
    expect(normalizeTag('Auth')).toBe('auth');
    expect(normalizeTag('')).toBe('');
  });

  it('saves and loads sanitized chat folder and tag metadata', () => {
    saveAllChatMeta({
      c1: { folder: 'Backend', tags: ['API', 'api', ' perf '] },
    });
    const loaded = loadAllChatMeta();
    expect(loaded.c1).toEqual({ folder: 'Backend', tags: ['api', 'perf'] });
  });

  it('loads default prompt templates and persists custom ones', () => {
    expect(loadPromptTemplates().length).toBe(DEFAULT_PROMPT_TEMPLATES.length);
    const custom = [{ id: 't1', name: 'Test', body: 'Hello world' }];
    savePromptTemplates(custom);
    expect(loadPromptTemplates()).toEqual(custom);
  });

  it('deduplicates and bounds prompt history', () => {
    let history = loadPromptHistory();
    history = pushPromptHistory(history, 'first prompt');
    history = pushPromptHistory(history, 'second prompt');
    history = pushPromptHistory(history, 'first prompt');
    expect(history).toEqual(['first prompt', 'second prompt']);
    expect(loadPromptHistory()).toEqual(['first prompt', 'second prompt']);
  });

  it('strips markdown formatting to plain text', () => {
    const md = '# Title\n\nUse **bold** and `code` with [link](https://example.com).\n- Item one';
    expect(stripMarkdownToPlainText(md)).toBe(
      'Title\n\nUse bold and code with link.\n• Item one'
    );
  });
});
