<script lang="ts">
  import TvpCard from './TvpCard.svelte';
  import { highlightCode, parseMarkdownBlocks, type InlineToken } from '../lib/markdown';

  let { text }: { text: string } = $props();

  let copiedBlock = $state<number | null>(null);
  const blocks = $derived(
    parseMarkdownBlocks(text).map((block) =>
      block.type === 'code'
        ? { ...block, tvp: tryParseTvp(block.lang, block.code) }
        : block
    )
  );

  function tryParseTvp(
    lang: string,
    code: string
  ): { kind: string; title: string; color?: string; author?: string; payload: Record<string, unknown> } | null {
    if (lang.toLowerCase() !== 'tvp') return null;
    try {
      const parsed = JSON.parse(code) as Record<string, unknown>;
      if (typeof parsed !== 'object' || parsed === null || typeof parsed.kind !== 'string') {
        return null;
      }
      return {
        kind: parsed.kind,
        title: typeof parsed.title === 'string' ? parsed.title : 'Inline TVP Visual',
        color: typeof parsed.color === 'string' ? parsed.color : undefined,
        author: typeof parsed.author === 'string' ? parsed.author : 'tvp',
        payload: parsed,
      };
    } catch {
      return null;
    }
  }

  async function copyCode(code: string, idx: number): Promise<void> {
    try {
      if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(code);
        copiedBlock = idx;
        setTimeout(() => {
          if (copiedBlock === idx) copiedBlock = null;
        }, 1400);
      }
    } catch {
      // Ignore clipboard failures.
    }
  }
</script>

{#snippet renderInline(tokens: InlineToken[])}
  {#each tokens as tok, i (i)}
    {#if tok.type === 'code'}
      <code class="inline-code mono">{tok.text}</code>
    {:else if tok.type === 'bold'}
      <strong>{tok.text}</strong>
    {:else if tok.type === 'italic'}
      <em>{tok.text}</em>
    {:else}
      {tok.text}
    {/if}
  {/each}
{/snippet}

<div class="md-root">
  {#each blocks as block, idx (idx)}
    {#if block.type === 'heading'}
      {#if block.level === 1}
        <h3 class="md-h1">{@render renderInline(block.tokens)}</h3>
      {:else if block.level === 2}
        <h4 class="md-h2">{@render renderInline(block.tokens)}</h4>
      {:else}
        <h5 class="md-h3">{@render renderInline(block.tokens)}</h5>
      {/if}
    {:else if block.type === 'paragraph'}
      <p class="md-p">{@render renderInline(block.tokens)}</p>
    {:else if block.type === 'blockquote'}
      <blockquote class="md-quote">{@render renderInline(block.tokens)}</blockquote>
    {:else if block.type === 'list'}
      {#if block.ordered}
        <ol class="md-list">
          {#each block.items as item, itemIdx (itemIdx)}
            <li>{@render renderInline(item)}</li>
          {/each}
        </ol>
      {:else}
        <ul class="md-list">
          {#each block.items as item, itemIdx (itemIdx)}
            <li>{@render renderInline(item)}</li>
          {/each}
        </ul>
      {/if}
    {:else if block.type === 'code'}
      {#if block.tvp}
        <TvpCard
          kind={block.tvp.kind}
          title={block.tvp.title}
          author={block.tvp.author}
          color={block.tvp.color}
          payload={block.tvp.payload}
          compact={true}
        />
      {:else}
        <div class="code-block">
          <div class="code-bar">
            <span class="mono code-lang">{block.lang}</span>
            <button
              type="button"
              class="btn btn-ghost btn-xs"
              onclick={() => copyCode(block.code, idx)}
            >
              {copiedBlock === idx ? 'Copied' : 'Copy'}
            </button>
          </div>
          <pre class="code-pre mono"><code>{#each highlightCode(block.code) as span, sIdx (sIdx)}{#if span.kind === 'plain'}{span.text}{:else}<span class="tok-{span.kind}">{span.text}</span>{/if}{/each}</code></pre>
        </div>
      {/if}
    {/if}
  {/each}
</div>

<style>
  .md-root {
    display: flex;
    flex-direction: column;
    gap: 6px;
    font-size: 13px;
    line-height: 1.5;
    color: var(--text-primary);
    word-break: break-word;
  }

  .md-p {
    margin: 0;
    white-space: pre-wrap;
  }

  .md-h1,
  .md-h2,
  .md-h3 {
    margin: 2px 0;
    font-weight: 650;
  }

  .md-h1 {
    font-size: 14.5px;
  }

  .md-h2 {
    font-size: 13.5px;
  }

  .md-h3 {
    font-size: 13px;
  }

  .md-quote {
    margin: 0;
    padding: 4px 10px;
    border-left: 2px solid var(--border-strong);
    color: var(--text-secondary);
    white-space: pre-wrap;
  }

  .md-list {
    margin: 0;
    padding-left: 20px;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .inline-code {
    padding: 1px 4px;
    border-radius: 3px;
    background: var(--bg-canvas);
    border: 1px solid var(--border);
    font-size: 12px;
  }

  .code-block {
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-sm);
    background: var(--bg-elevated);
    overflow: hidden;
  }

  .code-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 3px 8px;
    background: var(--bg-elevated);
    border-bottom: 1px solid var(--border);
  }

  .code-lang {
    font-size: 10.5px;
    color: var(--text-muted);
  }

  .code-pre {
    margin: 0;
    padding: 8px 10px;
    font-size: 12px;
    line-height: 1.45;
    overflow-x: auto;
  }

  .tok-keyword {
    color: #ff7b72;
  }

  .tok-string {
    color: var(--codex-fg);
  }

  .tok-comment {
    color: #7d8590;
  }

  .tok-number {
    color: #79c0ff;
  }
</style>
