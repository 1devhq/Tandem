export type InlineToken =
  | { type: 'text'; text: string }
  | { type: 'code'; text: string }
  | { type: 'bold'; text: string }
  | { type: 'italic'; text: string };

export type MarkdownBlock =
  | { type: 'heading'; level: 1 | 2 | 3; tokens: InlineToken[] }
  | { type: 'paragraph'; tokens: InlineToken[] }
  | { type: 'code'; lang: string; code: string }
  | { type: 'blockquote'; tokens: InlineToken[] }
  | { type: 'list'; ordered: boolean; items: InlineToken[][] };

const INLINE_RE = /(`[^`\n]+`|\*\*[^*\n]+\*\*|\*[^*\n]+\*)/g;

export function parseInline(text: string): InlineToken[] {
  const tokens: InlineToken[] = [];
  let lastIndex = 0;
  for (const match of text.matchAll(INLINE_RE)) {
    const idx = match.index ?? 0;
    if (idx > lastIndex) {
      tokens.push({ type: 'text', text: text.slice(lastIndex, idx) });
    }
    const raw = match[0];
    if (raw.startsWith('`') && raw.endsWith('`')) {
      tokens.push({ type: 'code', text: raw.slice(1, -1) });
    } else if (raw.startsWith('**') && raw.endsWith('**')) {
      tokens.push({ type: 'bold', text: raw.slice(2, -2) });
    } else if (raw.startsWith('*') && raw.endsWith('*')) {
      tokens.push({ type: 'italic', text: raw.slice(1, -1) });
    } else {
      tokens.push({ type: 'text', text: raw });
    }
    lastIndex = idx + raw.length;
  }
  if (lastIndex < text.length) {
    tokens.push({ type: 'text', text: text.slice(lastIndex) });
  }
  return tokens.length > 0 ? tokens : [{ type: 'text', text }];
}

const FENCE_OPEN_RE = /^(`{3,})(.*)$/;
const HEADING_RE = /^(#{1,3})\s+(.+)$/;
const UNORDERED_LIST_RE = /^\s*[-*]\s+(.+)$/;
const ORDERED_LIST_RE = /^\s*\d+\.\s+(.+)$/;

function matchFenceOpen(line: string): { fenceLen: number; lang: string } | null {
  const m = line.match(FENCE_OPEN_RE);
  if (!m) return null;
  const info = m[2].trim();
  const lang = info.split(/\s+/)[0] || 'text';
  return { fenceLen: m[1].length, lang };
}

function isBlockStart(line: string): boolean {
  return (
    line.trim() === '' ||
    FENCE_OPEN_RE.test(line) ||
    HEADING_RE.test(line) ||
    line.startsWith('>') ||
    UNORDERED_LIST_RE.test(line) ||
    ORDERED_LIST_RE.test(line)
  );
}

export function parseMarkdownBlocks(input: string): MarkdownBlock[] {
  const lines = input.replace(/\r\n/g, '\n').split('\n');
  const blocks: MarkdownBlock[] = [];
  let i = 0;

  while (i < lines.length) {
    const line = lines[i];

    // Fenced code block (3+ backticks, optional info string)
    const fence = matchFenceOpen(line);
    if (fence) {
      const codeLines: string[] = [];
      const closeRe = new RegExp(`^\`{${fence.fenceLen},}\\s*$`);
      i += 1;
      while (i < lines.length && !closeRe.test(lines[i])) {
        codeLines.push(lines[i]);
        i += 1;
      }
      if (i < lines.length) i += 1;
      blocks.push({ type: 'code', lang: fence.lang, code: codeLines.join('\n') });
      continue;
    }

    if (line.trim() === '') {
      i += 1;
      continue;
    }

    // Heading
    const heading = line.match(HEADING_RE);
    if (heading) {
      blocks.push({
        type: 'heading',
        level: heading[1].length as 1 | 2 | 3,
        tokens: parseInline(heading[2]),
      });
      i += 1;
      continue;
    }

    // Blockquote
    if (line.startsWith('>')) {
      const quoteLines: string[] = [];
      while (i < lines.length && lines[i].startsWith('>')) {
        quoteLines.push(lines[i].replace(/^>\s?/, ''));
        i += 1;
      }
      blocks.push({ type: 'blockquote', tokens: parseInline(quoteLines.join('\n')) });
      continue;
    }

    // Unordered or ordered list
    const unorderedMatch = line.match(UNORDERED_LIST_RE);
    const orderedMatch = line.match(ORDERED_LIST_RE);
    if (unorderedMatch || orderedMatch) {
      const ordered = Boolean(orderedMatch);
      const items: InlineToken[][] = [];
      const pattern = ordered ? ORDERED_LIST_RE : UNORDERED_LIST_RE;
      while (i < lines.length) {
        const m = lines[i].match(pattern);
        if (!m) break;
        items.push(parseInline(m[1]));
        i += 1;
      }
      blocks.push({ type: 'list', ordered, items });
      continue;
    }

    // Paragraph (consume consecutive non-special lines; guaranteed forward progress)
    const startIdx = i;
    const paraLines: string[] = [];
    while (i < lines.length && !isBlockStart(lines[i])) {
      paraLines.push(lines[i]);
      i += 1;
    }
    if (i === startIdx) {
      paraLines.push(lines[i]);
      i += 1;
    }
    blocks.push({ type: 'paragraph', tokens: parseInline(paraLines.join('\n')) });
  }

  return blocks;
}

export interface CodeSpan {
  kind: 'plain' | 'keyword' | 'string' | 'comment' | 'number';
  text: string;
}

const CODE_TOKEN_RE =
  /(\/\/[^\n]*|#[^\n]*|"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|`(?:\\.|[^`\\])*`|\b(?:const|let|var|fn|pub|struct|enum|impl|async|await|return|if|else|for|while|match|import|export|from|type|interface|class|def|try|catch|throw|true|false|null|None|Some|Ok|Err)\b|\b\d+(?:\.\d+)?\b)/g;

export function highlightCode(code: string): CodeSpan[] {
  const spans: CodeSpan[] = [];
  let lastIndex = 0;

  for (const match of code.matchAll(CODE_TOKEN_RE)) {
    const idx = match.index ?? 0;
    if (idx > lastIndex) {
      spans.push({ kind: 'plain', text: code.slice(lastIndex, idx) });
    }
    const raw = match[0];
    if (raw.startsWith('//') || raw.startsWith('#')) {
      spans.push({ kind: 'comment', text: raw });
    } else if (raw.startsWith('"') || raw.startsWith("'") || raw.startsWith('`')) {
      spans.push({ kind: 'string', text: raw });
    } else if (/^\d/.test(raw)) {
      spans.push({ kind: 'number', text: raw });
    } else {
      spans.push({ kind: 'keyword', text: raw });
    }
    lastIndex = idx + raw.length;
  }

  if (lastIndex < code.length) {
    spans.push({ kind: 'plain', text: code.slice(lastIndex) });
  }
  return spans;
}
