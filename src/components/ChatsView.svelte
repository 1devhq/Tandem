<script lang="ts">
  import { tick } from 'svelte';
  import MessageCard from './MessageCard.svelte';
  import {
    loadAllChatMeta,
    loadPromptHistory,
    loadPromptTemplates,
    normalizeTag,
    pushPromptHistory,
    saveAllChatMeta,
    savePromptTemplates,
    SLASH_COMMANDS,
    stripMarkdownToPlainText,
    type ChatMeta,
    type PromptTemplate,
    type SlashCommand,
  } from '../lib/conversationMeta';
  import type { TandemStore } from '../lib/store.svelte';
  import type { Agent, Chat, Participant, Turn } from '../lib/types';

  let { store }: { store: TandemStore } = $props();

  let timelineEl = $state<HTMLDivElement | null>(null);
  let composerEl = $state<HTMLTextAreaElement | null>(null);
  let newPinText = $state('');
  let titleDraft = $state('');
  let instructionsDraft = $state('');
  let copiedTurnId = $state<string | null>(null);
  let exportedNotice = $state(false);
  let bulkNotice = $state<string | null>(null);
  let highlightedTurnId = $state<string | null>(null);
  let userScrolledUp = $state(false);
  let lastObservedChatId = $state<string | null>(null);
  let lastObservedCount = $state(0);
  let mentionIndex = $state(0);
  let slashIndex = $state(0);

  // Phase 2: local-first metadata, multi-select, templates, prompt history, timeline controls
  let chatMetaMap = $state<Record<string, ChatMeta>>(loadAllChatMeta());
  let activeFolderFilter = $state<string>('__all__');
  let activeTagFilter = $state<string>('__all__');
  let folderDraft = $state('');
  let tagDraft = $state('');

  let selectMode = $state(false);
  let selectedTurnIds = $state<string[]>([]);
  let pauseRender = $state(false);
  let focusMode = $state(false);
  let visibleTurnLimit = $state(80);

  let templates = $state<PromptTemplate[]>(loadPromptTemplates());
  let templatesOpen = $state(false);
  let controlsPopoverOpen = $state(false);
  let modelsPopoverOpen = $state(false);
  let moreMenuOpen = $state(false);
  let newTemplateName = $state('');
  let newTemplateBody = $state('');

  let promptHistory = $state<string[]>(loadPromptHistory());
  let historyCursor = $state<number>(-1);
  let historyDraftStash = $state<string>('');

  // Back / forward navigation history across chats in this session
  let navHistory = $state<string[]>([]);
  let navIndex = $state(-1);
  let navigatingHistory = $state(false);

  const canGoBack = $derived(navIndex > 0);
  const canGoForward = $derived(navIndex >= 0 && navIndex < navHistory.length - 1);

  const chat = $derived(store.activeChat);
  const activeMeta = $derived<ChatMeta>(chat ? (chatMetaMap[chat.id] ?? { tags: [] }) : { tags: [] });
  const tokenStats = $derived(chat ? store.chatTokenStats(chat) : null);
  const chatFollowUps = $derived(chat ? (store.queuedFollowUps[chat.id] ?? []) : []);

  const availableFolders = $derived.by(() => {
    const set = new Set<string>();
    for (const c of store.visibleChats) {
      const f = chatMetaMap[c.id]?.folder;
      if (f) set.add(f);
    }
    return Array.from(set).sort((a, b) => a.localeCompare(b));
  });

  const availableTags = $derived.by(() => {
    const set = new Set<string>();
    for (const c of store.visibleChats) {
      for (const t of chatMetaMap[c.id]?.tags ?? []) set.add(t);
    }
    return Array.from(set).sort((a, b) => a.localeCompare(b));
  });

  const filteredChats = $derived.by(() => {
    return store.visibleChats.filter((item) => {
      const meta = chatMetaMap[item.id];
      if (activeFolderFilter !== '__all__') {
        if (activeFolderFilter === '__none__' ? Boolean(meta?.folder) : meta?.folder !== activeFolderFilter) {
          return false;
        }
      }
      if (activeTagFilter !== '__all__' && !(meta?.tags ?? []).includes(activeTagFilter)) {
        return false;
      }
      return true;
    });
  });

  const chatParticipantIds = $derived.by(() => {
    if (!chat) return [];
    const ids = new Set<string>(chat.participants);
    for (const t of chat.draftTargets) ids.add(t);
    if (ids.size === 0) {
      for (const p of store.providers) ids.add(p.id);
    }
    return Array.from(ids);
  });

  // Keep historical participants in the context pane, but only offer usable
  // providers in the composer. Retain selected offline targets to preserve drafts.
  const composerParticipantIds = $derived.by(() => {
    if (!chat) return [];
    const ids = new Set(chatParticipantIds);
    for (const p of store.providers) {
      if (p.available && !p.local) ids.add(p.id);
    }
    return [...ids].filter((id) => store.providerMap[id]?.available === true || chat?.draftTargets.includes(id));
  });

  const addableProviders = $derived.by(() => {
    if (!chat) return [];
    return store.providers.filter((p) => p.available && !chat.participants.includes(p.id));
  });

  const hasBusyTurns = $derived(
    chat ? chat.messages.some((m) => m.status === 'queued' || m.status === 'generating') : false
  );

  // Track active live stream fingerprint so timeline stays pinned to bottom while streaming (unless scrolled up).
  const activeStreamPulse = $derived.by(() => {
    if (!chat) return 0;
    let total = 0;
    for (const m of chat.messages) {
      const live = store.getLiveStream(m);
      if (live) {
        total += live.lastSeq;
      }
    }
    return total;
  });

  const turnViews = $derived.by(() => {
    if (!chat) return [];
    const total = chat.messages.length;
    const startIdx = Math.max(0, total - visibleTurnLimit);
    return chat.messages.slice(startIdx).map((turn) => {
      const live = pauseRender ? undefined : store.getLiveStream(turn);
      const isPending = turn.status === 'queued' || turn.status === 'generating';
      const displayModel = turn.model ?? live?.model ?? null;
      const displayThinking = live ? live.thinking || turn.thinking || '' : turn.thinking || '';
      const displayActivities = live
        ? live.activities.length > 0
          ? live.activities
          : (turn.activities ?? [])
        : (turn.activities ?? []);
      const displayBody = live ? live.body || turn.body : turn.body;
      const hasLiveProgress =
        displayBody.length > 0 ||
        displayThinking.trim().length > 0 ||
        displayActivities.length > 0;
      return {
        turn,
        live,
        isPending,
        displayModel,
        displayThinking,
        displayActivities,
        displayBody,
        hasLiveProgress,
      };
    });
  });

  const hiddenTurnCount = $derived(chat ? Math.max(0, chat.messages.length - visibleTurnLimit) : 0);

  const activeSlashQuery = $derived.by(() => {
    if (!chat) return null;
    if (!chat.draft.startsWith('/')) return null;
    const m = chat.draft.match(/^\/([^\s]*)$/);
    return m ? m[1].toLowerCase() : null;
  });

  const slashSuggestions = $derived.by((): SlashCommand[] => {
    if (activeSlashQuery === null) return [];
    return SLASH_COMMANDS.filter(
      (c) =>
        activeSlashQuery === '' ||
        c.command.slice(1).includes(activeSlashQuery) ||
        c.label.toLowerCase().includes(activeSlashQuery)
    );
  });

  const quotedTurn = $derived.by(() => {
    if (!chat || !chat.draftParentId) return null;
    return chat.messages.find((m) => m.id === chat.draftParentId) ?? null;
  });

  // @mention autocomplete detection on trailing token
  const activeMentionQuery = $derived.by(() => {
    if (!chat) return null;
    const m = chat.draft.match(/(?:^|\s)@([^\s@]*)$/);
    return m ? m[1].toLowerCase() : null;
  });

  const mentionSuggestions = $derived.by((): Participant[] => {
    if (activeMentionQuery === null || !chat) return [];
    return store.providers.filter((p) => {
      if (!p.available || (chat.localOnly && !p.local)) return false;
      if (activeMentionQuery === '') return true;
      return (
        p.name.toLowerCase().includes(activeMentionQuery) ||
        p.id.toLowerCase().includes(activeMentionQuery) ||
        (p.model?.toLowerCase().includes(activeMentionQuery) ?? false)
      );
    });
  });

  function findTurn(currentChat: Chat, id: string | null): Turn | null {
    if (!id) return null;
    return currentChat.messages.find((m) => m.id === id) ?? null;
  }

  function otherTargetsForTurn(currentChat: Chat, turn: Turn): string[] {
    return chatParticipantIds.filter((pid) => {
      if (pid === turn.author) return false;
      if (currentChat.localOnly && !store.isParticipantLocal(pid)) return false;
      return true;
    });
  }

  function isTargetSelected(currentChat: Chat, pid: string): boolean {
    return currentChat.draftTargets.includes(pid);
  }

  function isBookmarked(currentChat: Chat, turnId: string): boolean {
    return currentChat.bookmarks.includes(turnId);
  }

  // Sync editable header/context inputs & restore scroll position when switching chats.
  $effect(() => {
    const active = chat;
    const id = active?.id ?? null;
    const count = active?.messages.length ?? 0;

    if (id !== lastObservedChatId) {
      lastObservedChatId = id;
      lastObservedCount = count;
      titleDraft = active?.title ?? '';
      instructionsDraft = active?.instructions ?? '';
      folderDraft = id ? (chatMetaMap[id]?.folder ?? '') : '';
      selectedTurnIds = [];
      selectMode = false;
      visibleTurnLimit = 80;
      userScrolledUp = false;
      historyCursor = -1;
      if (id && !navigatingHistory) {
        const trimmed = navHistory.slice(0, navIndex + 1);
        if (trimmed[trimmed.length - 1] !== id) {
          navHistory = [...trimmed, id].slice(-25);
          navIndex = navHistory.length - 1;
        }
      }
      navigatingHistory = false;
      const savedScroll = active?.scrollTop ?? 0;
      void tick().then(() => {
        autoResizeComposer();
        if (!timelineEl) return;
        if (savedScroll > 0) {
          timelineEl.scrollTop = savedScroll;
        } else {
          timelineEl.scrollTop = timelineEl.scrollHeight;
        }
      });
      return;
    }

    if (active && count > lastObservedCount) {
      lastObservedCount = count;
      if (!userScrolledUp) {
        void tick().then(() => {
          if (timelineEl) timelineEl.scrollTop = timelineEl.scrollHeight;
        });
      }
    } else {
      lastObservedCount = count;
    }
  });

  $effect(() => {
    const pulse = activeStreamPulse;
    if (pulse > 0 && !pauseRender && !userScrolledUp && timelineEl) {
      void tick().then(() => {
        if (timelineEl && !userScrolledUp) {
          timelineEl.scrollTop = timelineEl.scrollHeight;
        }
      });
    }
  });

  function handleTimelineScroll(): void {
    if (!timelineEl || !chat) return;
    const distFromBottom =
      timelineEl.scrollHeight - timelineEl.scrollTop - timelineEl.clientHeight;
    userScrolledUp = distFromBottom > 48;
  }

  function jumpToLatest(): void {
    if (!timelineEl) return;
    timelineEl.scrollTop = timelineEl.scrollHeight;
    userScrolledUp = false;
  }

  function jumpToTurn(turnId: string): void {
    const el = document.querySelector(`[data-testid="turn-${CSS.escape(turnId)}"]`);
    if (el instanceof HTMLElement) {
      el.scrollIntoView({ behavior: 'smooth', block: 'center' });
      highlightedTurnId = turnId;
      setTimeout(() => {
        if (highlightedTurnId === turnId) highlightedTurnId = null;
      }, 1500);
    }
  }

  function applyMention(participant: Participant): void {
    if (!chat) return;
    const replaced = chat.draft.replace(/(?:^|\s)@([^\s@]*)$/, (full) => {
      const prefix = full.startsWith(' ') || full.startsWith('\n') ? full[0] : '';
      return `${prefix}@${participant.name} `;
    });
    store.setChatDraft(chat.id, replaced);
    store.addParticipantToChat(chat.id, participant.id);
    if (!chat.draftTargets.includes(participant.id)) {
      store.setChatTargets(chat.id, [...chat.draftTargets, participant.id]);
    }
    mentionIndex = 0;
    composerEl?.focus();
  }

  function autoResizeComposer(): void {
    if (!composerEl) return;
    composerEl.style.height = 'auto';
    const next = Math.min(180, Math.max(36, composerEl.scrollHeight));
    composerEl.style.height = `${next}px`;
  }

  function flashBulkNotice(msg: string): void {
    bulkNotice = msg;
    setTimeout(() => {
      if (bulkNotice === msg) bulkNotice = null;
    }, 1800);
  }

  function updateChatMeta(chatId: string, updater: (prev: ChatMeta) => ChatMeta): void {
    const prev = chatMetaMap[chatId] ?? { tags: [] };
    const next = { ...chatMetaMap, [chatId]: updater(prev) };
    chatMetaMap = next;
    saveAllChatMeta(next);
  }

  function commitFolder(): void {
    if (!chat) return;
    const trimmed = folderDraft.trim();
    updateChatMeta(chat.id, (prev) => ({ ...prev, folder: trimmed || undefined }));
  }

  function addTagToActiveChat(event: Event): void {
    event.preventDefault();
    if (!chat) return;
    const tag = normalizeTag(tagDraft);
    if (!tag) return;
    updateChatMeta(chat.id, (prev) => ({
      ...prev,
      tags: prev.tags.includes(tag) ? prev.tags : [...prev.tags, tag],
    }));
    tagDraft = '';
  }

  function removeTagFromActiveChat(tag: string): void {
    if (!chat) return;
    updateChatMeta(chat.id, (prev) => ({
      ...prev,
      tags: prev.tags.filter((t) => t !== tag),
    }));
  }

  function navigateHistory(delta: number): void {
    const nextIdx = navIndex + delta;
    if (nextIdx < 0 || nextIdx >= navHistory.length) return;
    const targetId = navHistory[nextIdx];
    if (!store.chats.some((c) => c.id === targetId)) return;
    navigatingHistory = true;
    navIndex = nextIdx;
    store.selectChat(targetId);
  }

  function toggleSelectTurn(turnId: string): void {
    if (selectedTurnIds.includes(turnId)) {
      selectedTurnIds = selectedTurnIds.filter((id) => id !== turnId);
    } else {
      selectedTurnIds = [...selectedTurnIds, turnId];
    }
  }

  function getSelectedTurns(): Turn[] {
    if (!chat || selectedTurnIds.length === 0) return [];
    const set = new Set(selectedTurnIds);
    return chat.messages.filter((m) => set.has(m.id));
  }

  async function copySelectedMarkdown(): Promise<void> {
    const turns = getSelectedTurns();
    if (turns.length === 0) return;
    const text = turns
      .map((t) => `### ${store.getParticipantLabel(t.author)} (${t.createdAt})\n\n${t.body}`)
      .join('\n\n---\n\n');
    try {
      await navigator.clipboard?.writeText(text);
      flashBulkNotice(`Copied ${turns.length} as Markdown`);
    } catch {
      // Ignore clipboard failures.
    }
  }

  async function copySelectedPlain(): Promise<void> {
    const turns = getSelectedTurns();
    if (turns.length === 0) return;
    const text = turns
      .map((t) => `${store.getParticipantLabel(t.author)}:\n${stripMarkdownToPlainText(t.body)}`)
      .join('\n\n');
    try {
      await navigator.clipboard?.writeText(text);
      flashBulkNotice(`Copied ${turns.length} as plain text`);
    } catch {
      // Ignore clipboard failures.
    }
  }

  async function exportSelectedJson(): Promise<void> {
    const turns = getSelectedTurns();
    if (turns.length === 0) return;
    const json = JSON.stringify(turns, null, 2);
    try {
      await navigator.clipboard?.writeText(json);
      flashBulkNotice(`Copied ${turns.length} as JSON`);
    } catch {
      // Ignore clipboard failures.
    }
  }

  function applySlashCommand(cmd: SlashCommand): void {
    if (!chat) return;
    slashIndex = 0;
    if (cmd.command === '/preview') {
      store.setChatDraft(chat.id, '');
      void store.previewActiveChatContext();
    } else if (cmd.command === '/compact') {
      store.setChatDraft(chat.id, '');
      store.setChatContextMode(chat.id, chat.contextMode === 'compact' ? 'standard' : 'compact');
    } else if (cmd.command === '/export') {
      store.setChatDraft(chat.id, '');
      void exportCurrentChat();
    } else if (cmd.command === '/clear') {
      store.setChatDraft(chat.id, '');
    } else if (cmd.command === '/template') {
      store.setChatDraft(chat.id, '');
      templatesOpen = true;
    }
    void tick().then(() => {
      autoResizeComposer();
      composerEl?.focus();
    });
  }

  function insertTemplate(tpl: PromptTemplate): void {
    if (!chat) return;
    const prefix = chat.draft.trim().length > 0 ? `${chat.draft.trimEnd()}\n\n` : '';
    store.setChatDraft(chat.id, `${prefix}${tpl.body}`);
    templatesOpen = false;
    void tick().then(() => {
      autoResizeComposer();
      composerEl?.focus();
    });
  }

  function addTemplate(event: Event): void {
    event.preventDefault();
    const name = newTemplateName.trim();
    const body = newTemplateBody.trim();
    if (!name || !body) return;
    const next = [...templates, { id: `tpl-${Date.now()}`, name, body }];
    templates = next;
    savePromptTemplates(next);
    newTemplateName = '';
    newTemplateBody = '';
  }

  function removeTemplate(id: string): void {
    const next = templates.filter((t) => t.id !== id);
    templates = next;
    savePromptTemplates(next);
  }

  function sendCurrentChat(): void {
    if (!chat) return;
    if (chat.draft.trim().length > 0) {
      promptHistory = pushPromptHistory(promptHistory, chat.draft);
      historyCursor = -1;
      historyDraftStash = '';
    }
    void store.requestSendChat(chat.id);
    void tick().then(() => autoResizeComposer());
  }

  function handleComposerKeydown(event: KeyboardEvent): void {
    if (!chat) return;
    if (event.isComposing) return;

    if (slashSuggestions.length > 0) {
      if (event.key === 'ArrowDown') {
        event.preventDefault();
        slashIndex = (slashIndex + 1) % slashSuggestions.length;
        return;
      }
      if (event.key === 'ArrowUp') {
        event.preventDefault();
        slashIndex = (slashIndex - 1 + slashSuggestions.length) % slashSuggestions.length;
        return;
      }
      if (event.key === 'Tab' || (event.key === 'Enter' && !event.shiftKey)) {
        event.preventDefault();
        const chosen = slashSuggestions[slashIndex] ?? slashSuggestions[0];
        if (chosen) applySlashCommand(chosen);
        return;
      }
    }

    if (mentionSuggestions.length > 0) {
      if (event.key === 'ArrowDown') {
        event.preventDefault();
        mentionIndex = (mentionIndex + 1) % mentionSuggestions.length;
        return;
      }
      if (event.key === 'ArrowUp') {
        event.preventDefault();
        mentionIndex = (mentionIndex - 1 + mentionSuggestions.length) % mentionSuggestions.length;
        return;
      }
      if (event.key === 'Tab' || (event.key === 'Enter' && !event.shiftKey)) {
        event.preventDefault();
        const chosen = mentionSuggestions[mentionIndex] ?? mentionSuggestions[0];
        if (chosen) applyMention(chosen);
        return;
      }
    }

    // Prompt history browsing on single-line or empty composer
    if (event.key === 'ArrowUp' && !event.shiftKey && !event.metaKey && !event.ctrlKey) {
      if (composerEl && composerEl.selectionStart === 0 && composerEl.selectionEnd === 0 && promptHistory.length > 0) {
        event.preventDefault();
        if (historyCursor === -1) historyDraftStash = chat.draft;
        const next = Math.min(promptHistory.length - 1, historyCursor + 1);
        historyCursor = next;
        store.setChatDraft(chat.id, promptHistory[next]);
        void tick().then(() => autoResizeComposer());
        return;
      }
    }
    if (event.key === 'ArrowDown' && historyCursor >= 0 && !event.shiftKey) {
      event.preventDefault();
      const next = historyCursor - 1;
      historyCursor = next;
      store.setChatDraft(chat.id, next === -1 ? historyDraftStash : promptHistory[next]);
      void tick().then(() => autoResizeComposer());
      return;
    }

    if (event.key === 'Enter' && !event.shiftKey) {
      event.preventDefault();
      sendCurrentChat();
    }
  }

  async function copyTurnBody(turn: Turn): Promise<void> {
    try {
      if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(turn.body);
        copiedTurnId = turn.id;
        setTimeout(() => {
          if (copiedTurnId === turn.id) copiedTurnId = null;
        }, 1400);
      }
    } catch {
      // Ignore clipboard failures.
    }
  }

  async function copyTurnPlain(turn: Turn): Promise<void> {
    try {
      if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(stripMarkdownToPlainText(turn.body));
        copiedTurnId = turn.id;
        setTimeout(() => {
          if (copiedTurnId === turn.id) copiedTurnId = null;
        }, 1400);
      }
    } catch {
      // Ignore clipboard failures.
    }
  }

  async function exportCurrentChat(): Promise<void> {
    if (!chat) return;
    const md = store.exportChatMarkdown(chat);
    try {
      if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(md);
      }
      exportedNotice = true;
      setTimeout(() => {
        exportedNotice = false;
      }, 1800);
    } catch {
      // Ignore clipboard failures.
    }
  }

  function commitTitle(): void {
    if (!chat) return;
    const trimmed = titleDraft.trim();
    if (trimmed && trimmed !== chat.title) {
      void store.patchChat(chat.id, { title: trimmed });
    } else {
      titleDraft = chat.title;
    }
  }

  function commitInstructions(): void {
    if (!chat) return;
    if (instructionsDraft !== chat.instructions) {
      void store.patchChat(chat.id, { instructions: instructionsDraft });
    }
  }

  function handleAddPin(event: Event): void {
    event.preventDefault();
    if (!chat || !newPinText.trim()) return;
    store.addPin(chat.id, newPinText);
    newPinText = '';
  }

  function handoffTurnToAgent(chatId: string, turn: Turn, target: Agent): void {
    store.openTurnHandoffToTerminal(chatId, turn, target);
  }
</script>

<section class="chats-shell" aria-label="Project conversations">
  <!-- Project-scoped thread sidebar -->
  {#if !focusMode}
  <aside class="thread-rail" aria-label="Conversations list">
    <div class="rail-workspace">
      <div class="rail-ws-label">Project</div>
      <div class="rail-ws-row">
        <span class="ws-path mono" title={store.workspace ?? 'No project selected'}>
          {store.workspace ?? 'None selected'}
        </span>
        <button
          type="button"
          class="btn btn-xs"
          onclick={() => store.selectWorkspace()}
          disabled={store.selectingWorkspace || store.hasLiveSessions}
          title={store.hasLiveSessions
            ? 'Stop live terminals before switching projects'
            : 'Choose project directory'}
        >
          {store.workspace ? 'Switch' : 'Select…'}
        </button>
      </div>
    </div>

    <div class="rail-controls">
      <button
        type="button"
        class="btn btn-primary btn-xs new-chat-btn"
        data-testid="chat-new-btn"
        onclick={() => store.createChat('New conversation')}
        disabled={!store.workspace}
      >
        + New Chat
      </button>
      <button
        type="button"
        class={['btn', 'btn-xs', { 'btn-primary': store.showArchivedChats }]}
        onclick={() => (store.showArchivedChats = !store.showArchivedChats)}
      >
        {store.showArchivedChats ? 'Active' : 'Archived'}
      </button>
    </div>

    <div class="rail-search-wrap">
      <input
        type="search"
        class="rail-search"
        data-testid="chat-search-input"
        placeholder="Search chats…"
        bind:value={store.chatSearch}
      />
      {#if availableFolders.length > 0 || availableTags.length > 0}
        <div class="rail-filters">
          {#if availableFolders.length > 0}
            <select
              class="rail-filter-select"
              aria-label="Filter by folder"
              bind:value={activeFolderFilter}
            >
              <option value="__all__">All folders</option>
              <option value="__none__">Unfiled</option>
              {#each availableFolders as folder (folder)}
                <option value={folder}>{folder}</option>
              {/each}
            </select>
          {/if}
          {#if availableTags.length > 0}
            <select
              class="rail-filter-select"
              aria-label="Filter by tag"
              bind:value={activeTagFilter}
            >
              <option value="__all__">All tags</option>
              {#each availableTags as tag (tag)}
                <option value={tag}>#{tag}</option>
              {/each}
            </select>
          {/if}
        </div>
      {/if}
    </div>

    <div class="chat-list" data-testid="chat-list">
      {#if !store.workspace}
        <div class="rail-empty">Select a local project to load or start chats.</div>
      {:else if store.loadingChats && store.chats.length === 0}
        <div class="rail-empty">Loading chats…</div>
      {:else if filteredChats.length === 0}
        <div class="rail-empty">
          {store.showArchivedChats ? 'No archived chats.' : 'No matching chats in this project.'}
        </div>
      {:else}
        {#each filteredChats as item (item.id)}
          <div
            class={['chat-list-row', { selected: store.activeChatId === item.id }]}
            data-testid="chat-item-{item.id}"
          >
            <button
              type="button"
              class="chat-select-btn"
              onclick={() => store.selectChat(item.id)}
            >
              <div class="chat-row-top">
                <span class="chat-row-title">{item.title}</span>
                {#if store.getUnreadCount(item) > 0}
                  <span class="unread-pill mono">{store.getUnreadCount(item)}</span>
                {/if}
              </div>
              <div class="chat-row-meta">
                {#if item.pinned}
                  <span class="meta-tag mono">pin</span>
                {/if}
                {#if item.localOnly}
                  <span class="meta-tag meta-local mono">local</span>
                {/if}
                {#if chatMetaMap[item.id]?.folder}
                  <span class="meta-tag mono">{chatMetaMap[item.id].folder}</span>
                {/if}
                {#each chatMetaMap[item.id]?.tags.slice(0, 2) ?? [] as tag (tag)}
                  <span class="meta-tag mono">#{tag}</span>
                {/each}
                <span class="meta-count mono">{item.messages.length} msgs</span>
              </div>
            </button>
            <div class="chat-row-actions">
              <button
                type="button"
                class="btn btn-ghost btn-xs"
                title={item.pinned ? 'Unpin chat' : 'Pin chat'}
                onclick={() => store.patchChat(item.id, { pinned: !item.pinned })}
              >
                {item.pinned ? 'Unpin' : 'Pin'}
              </button>
              <button
                type="button"
                class="btn btn-ghost btn-xs"
                title={item.archived ? 'Restore chat' : 'Archive chat'}
                onclick={() => store.patchChat(item.id, { archived: !item.archived })}
              >
                {item.archived ? 'Restore' : 'Archive'}
              </button>
            </div>
          </div>
        {/each}
      {/if}
    </div>
  </aside>
  {/if}

  <!-- Main conversation column -->
  <div class="thread-main">
    {#if store.chatsError}
      <div class="alert-slot">
        <div class="alert alert-error" role="alert">
          <span>Failed to load chats: {store.chatsError}</span>
          <button type="button" class="btn btn-xs" onclick={() => store.refreshChats()}>
            Retry
          </button>
        </div>
      </div>
    {/if}

    {#if store.chatActionError}
      <div class="alert-slot">
        <div class="alert alert-error" role="alert" data-testid="chat-action-error">
          <span>{store.chatActionError}</span>
          <button
            type="button"
            class="btn btn-ghost btn-xs"
            onclick={() => store.dismissError('chatAction')}
          >
            Dismiss
          </button>
        </div>
      </div>
    {/if}

    {#if !store.workspace}
      <div class="empty-hero">
        <h2>Open a Project to Start Working</h2>
        <p>
          Select a local project directory to create project-scoped conversations with Codex,
          Gemini, and local Ollama models, or open <strong>Terminals</strong> to run interactive
          coding sessions directly.
        </p>
        <div class="hero-actions">
          <button
            type="button"
            class="btn btn-primary"
            onclick={() => store.selectWorkspace()}
            disabled={store.selectingWorkspace}
          >
            Select Project Directory…
          </button>
          <button
            type="button"
            class="btn"
            onclick={() => (store.activeView = 'terminals')}
          >
            Open Terminals
          </button>
          <button type="button" class="btn" onclick={() => (store.activeView = 'models')}>
            Local Models
          </button>
        </div>
      </div>
    {:else if !chat}
      <div class="empty-hero">
        <h2>No conversation selected</h2>
        <p>
          Start a conversation in <code class="mono">{store.workspace}</code> or launch live CLI
          sessions in <strong>Terminals</strong>.
        </p>
        <div class="hero-actions">
          <button
            type="button"
            class="btn btn-primary"
            onclick={() => store.createChat('New conversation')}
          >
            + New Chat
          </button>
          <button type="button" class="btn" onclick={() => (store.activeView = 'terminals')}>
            Open Terminals
          </button>
        </div>
      </div>
    {:else}
      <!-- Active chat header (single clean row, zero overlap) -->
      <header class="thread-header">
        <div class="header-left">
          <div class="nav-arrows" role="group" aria-label="Conversation history navigation">
            <button
              type="button"
              class="btn btn-ghost btn-xs icon-btn"
              disabled={!canGoBack}
              title="Back to previous conversation"
              onclick={() => navigateHistory(-1)}
            >
              ←
            </button>
            <button
              type="button"
              class="btn btn-ghost btn-xs icon-btn"
              disabled={!canGoForward}
              title="Forward to next conversation"
              onclick={() => navigateHistory(1)}
            >
              →
            </button>
          </div>
          <input
            type="text"
            class="title-input"
            data-testid="chat-title-input"
            aria-label="Conversation title"
            bind:value={titleDraft}
            onblur={commitTitle}
            onkeydown={(e) => {
              if (e.key === 'Enter') {
                commitTitle();
                (e.currentTarget as HTMLInputElement).blur();
              }
            }}
          />
        </div>

        <div class="header-right">
          <button
            type="button"
            class={['btn', 'btn-xs', 'btn-ghost', { 'is-toggled': focusMode }]}
            onclick={() => (focusMode = !focusMode)}
            title="Toggle fullscreen conversation focus mode"
          >
            {focusMode ? 'Exit Focus' : 'Focus'}
          </button>
          <button
            type="button"
            class={['btn', 'btn-xs', 'btn-ghost', { 'is-toggled': store.contextPanelOpen && !focusMode }]}
            onclick={() => {
              focusMode = false;
              store.contextPanelOpen = !store.contextPanelOpen;
            }}
          >
            Context ({chat.pins.length + chat.bookmarks.length})
          </button>
          <button
            type="button"
            class="btn btn-xs btn-ghost"
            disabled={store.selectingWorkspace || store.hasLiveSessions || hasBusyTurns || store.sendingChat}
            title="Move this chat and its history to another project directory"
            onclick={() => store.moveChat(chat.id)}
          >
            Move chat…
          </button>
          <div class="more-menu-wrap">
            <button
              type="button"
              class={['btn', 'btn-xs', 'btn-ghost', 'more-btn', { 'is-toggled': moreMenuOpen }]}
              aria-expanded={moreMenuOpen}
              aria-label="More conversation actions"
              title="More conversation actions"
              onclick={() => (moreMenuOpen = !moreMenuOpen)}
            >
              ⋯
            </button>
            {#if moreMenuOpen}
              <div class="header-popover" role="menu" aria-label="Conversation actions">
                <button
                  type="button"
                  class={['popover-item', { active: selectMode }]}
                  onclick={() => {
                    selectMode = !selectMode;
                    if (!selectMode) selectedTurnIds = [];
                    moreMenuOpen = false;
                  }}
                >
                  <span>{selectMode ? 'Exit Multi-Select' : 'Select Messages'}</span>
                </button>
                <button
                  type="button"
                  class={['popover-item', { active: pauseRender }]}
                  onclick={() => {
                    pauseRender = !pauseRender;
                    moreMenuOpen = false;
                  }}
                >
                  <span>{pauseRender ? 'Resume Live UI' : 'Pause Live UI'}</span>
                </button>
                <button
                  type="button"
                  class="popover-item"
                  onclick={() => {
                    void exportCurrentChat();
                    moreMenuOpen = false;
                  }}
                >
                  <span>{exportedNotice ? 'Copied .md' : 'Export Markdown'}</span>
                </button>
                <button
                  type="button"
                  class="popover-item"
                  onclick={() => {
                    store.activeView = 'terminals';
                    moreMenuOpen = false;
                  }}
                >
                  <span>Open Terminals</span>
                </button>
              </div>
            {/if}
          </div>
        </div>
      </header>

      <div class="history-strip no-scrollbar">
        <div class="strip-telemetry">
          {#if tokenStats}
            <span class="mono" data-testid="chat-token-summary">
              {tokenStats.totalTokens.toLocaleString()} tok ({tokenStats.totalInput}↑ {tokenStats.totalOutput}↓{#if tokenStats.totalCached > 0}, {tokenStats.totalCached} cached{/if})
            </span>
            {#if tokenStats.activeSessions > 0}
              <span class="strip-dot" aria-hidden="true">·</span>
              <span class="mono">{tokenStats.activeSessions} resumable {tokenStats.activeSessions === 1 ? 'session' : 'sessions'}</span>
            {/if}
            {#if tokenStats.resumedTurns > 0}
              <span class="strip-dot" aria-hidden="true">·</span>
              <span class="mono">{tokenStats.resumedTurns} delta-synced</span>
            {/if}
          {:else}
            <span>SQLite thread</span>
          {/if}
          {#if store.ollamaError}
            <span class="strip-warn mono">· Ollama offline</span>
          {/if}
          {#if store.browserError}
            <span class="strip-warn mono">· {store.browserError}</span>
          {/if}
        </div>

        <div class="strip-toggles" role="group" aria-label="Conversation mode toggles">
          <button
            type="button"
            class={['micro-pill', { 'is-ok': chat.localOnly }]}
            data-testid="chat-local-only-toggle"
            aria-pressed={chat.localOnly}
            onclick={() => store.requestToggleLocalOnly(chat.id)}
            title="Local-only mode excludes non-local providers (even from Ask All)"
          >
            {chat.localOnly ? 'Local-only ON' : 'Local-only OFF'}
          </button>
          <button
            type="button"
            class={['micro-pill', { 'is-codex': chat.contextMode === 'compact' }]}
            data-testid="chat-context-mode-toggle"
            aria-pressed={chat.contextMode === 'compact'}
            onclick={() =>
              store.setChatContextMode(
                chat.id,
                chat.contextMode === 'compact' ? 'standard' : 'compact'
              )}
            title="Compact context caps history to 8 messages / 16 KiB to conserve tokens"
          >
            {chat.contextMode === 'compact' ? 'Context: Compact' : 'Context: Standard'}
          </button>
          <button
            type="button"
            class={['micro-pill', { 'is-gemini': store.tvpEnabled }]}
            data-testid="chat-tvp-toggle"
            aria-pressed={store.tvpEnabled}
            onclick={() => store.toggleTvpEnabled()}
            title="Allow AI models to move their TVP cursors, draw, and place charts on the live overlay"
          >
            {store.tvpEnabled ? 'TVP ON' : 'TVP OFF'}
          </button>
          <button
            type="button"
            class={['micro-pill', { 'is-gemini': store.overlayOpen }]}
            data-testid="chat-overlay-toggle"
            onclick={() => store.toggleTvpOverlay(!store.overlayOpen)}
            title="Toggle full-screen transparent click-through TVP desktop overlay"
          >
            {store.overlayOpen ? 'Hide Overlay' : 'Screen Overlay'}
          </button>
          <button
            type="button"
            class={['micro-pill', { 'is-codex': !chat.localOnly && store.browserEnabled }]}
            data-testid="chat-browser-toggle"
            aria-pressed={!chat.localOnly && store.browserEnabled}
            disabled={chat.localOnly}
            onclick={() => store.toggleBrowserEnabled()}
            title={chat.localOnly
              ? 'Disabled in Local-only chats so local models cannot reach the web'
              : 'Allow AI models to control an isolated Tandem Chrome window'}
          >
            {chat.localOnly
              ? 'Chrome OFF (local)'
              : store.browserEnabled
                ? 'Chrome ON'
                : 'Chrome OFF'}
          </button>
          {#if !chat.localOnly}
            <button
              type="button"
              class={['micro-pill', { 'is-codex': Boolean(store.browserStatus?.running) }]}
              data-testid="chat-browser-launch-btn"
              disabled={store.browserBusy}
              onclick={() =>
                store.browserStatus?.running ? store.closeBrowser() : store.launchBrowser()}
              title={store.browserStatus?.running
                ? 'Close the isolated Tandem Chrome window'
                : 'Launch isolated Tandem Chrome window'}
            >
              {#if store.browserBusy}
                Chrome…
              {:else if store.browserStatus?.running}
                Close Chrome ({store.browserStatus.tabsCount})
              {:else}
                Open Chrome
              {/if}
            </button>
          {/if}
        </div>
      </div>

      <!-- Bulk multi-select toolbar -->
      {#if selectMode || selectedTurnIds.length > 0}
        <div class="bulk-bar">
          <span class="mono">{selectedTurnIds.length} selected</span>
          <button
            type="button"
            class="btn btn-xs"
            onclick={() => (selectedTurnIds = chat.messages.map((m) => m.id))}
          >
            Select all
          </button>
          <button
            type="button"
            class="btn btn-xs"
            disabled={selectedTurnIds.length === 0}
            onclick={copySelectedMarkdown}
          >
            Copy .md
          </button>
          <button
            type="button"
            class="btn btn-xs"
            disabled={selectedTurnIds.length === 0}
            onclick={copySelectedPlain}
          >
            Copy plain
          </button>
          <button
            type="button"
            class="btn btn-xs"
            disabled={selectedTurnIds.length === 0}
            onclick={exportSelectedJson}
          >
            Copy JSON
          </button>
          <button
            type="button"
            class="btn btn-ghost btn-xs"
            onclick={() => {
              selectedTurnIds = [];
              selectMode = false;
            }}
          >
            Clear
          </button>
          {#if bulkNotice}
            <span class="mono bulk-notice">{bulkNotice}</span>
          {/if}
        </div>
      {/if}

      <!-- Timeline -->
      <div
        class="timeline"
        bind:this={timelineEl}
        onscroll={handleTimelineScroll}
        data-testid="chat-timeline"
      >
        {#if chat.messages.length === 0}
          <div class="empty-thread">
            <p class="empty-title">Thread ready in <code class="mono">{chat.workspace}</code></p>
            <p class="empty-copy">
              Choose one or more recipients below (or type <code class="mono">@</code> to mention a
              participant), then send. Tandem never broadcasts by default.
            </p>
          </div>
        {:else}
          {#if hiddenTurnCount > 0}
            <div class="load-earlier-wrap">
              <button
                type="button"
                class="btn btn-xs"
                onclick={() => (visibleTurnLimit += 80)}
              >
                Show earlier turns ({hiddenTurnCount} hidden)
              </button>
            </div>
          {/if}
          <ol class="turn-list">
            {#each turnViews as { turn, live, isPending, displayModel, displayThinking, displayActivities, displayBody, hasLiveProgress } (turn.id)}
              <MessageCard
                {store}
                {chat}
                {turn}
                {live}
                {isPending}
                {displayModel}
                {displayThinking}
                {displayActivities}
                {displayBody}
                {hasLiveProgress}
                otherTargets={otherTargetsForTurn(chat, turn)}
                bookmarked={isBookmarked(chat, turn.id)}
                highlighted={highlightedTurnId === turn.id}
                selected={selectedTurnIds.includes(turn.id)}
                {selectMode}
                {copiedTurnId}
                onToggleSelect={toggleSelectTurn}
                onJumpToTurn={jumpToTurn}
                onCopyBody={copyTurnBody}
                onCopyPlain={copyTurnPlain}
                onFocusComposer={() => composerEl?.focus()}
                onHandoff={handoffTurnToAgent}
              />
            {/each}
          </ol>
        {/if}

        {#if userScrolledUp}
          <button type="button" class="btn btn-primary btn-xs jump-btn" onclick={jumpToLatest}>
            ↓ Jump to latest
          </button>
        {/if}
      </div>

      <!-- Context preview drawer when requested -->
      {#if store.chatContextPreview}
        <div class="preview-drawer" data-testid="chat-context-preview-drawer">
          <div class="preview-head">
            <span class="mono">
              Context preview ({store.chatContextPreview.contextMode ?? 'standard'}) ·
              {#if store.chatContextPreview.estimatedTokens !== undefined}
                ~{store.chatContextPreview.estimatedTokens} est. tokens ·
              {/if}
              {store.chatContextPreview.omitted} omitted
              {store.chatContextPreview.omitted === 1 ? 'message' : 'messages'}
              {#if store.chatContextPreview.deltaReady}
                · delta resume ready
              {/if}
            </span>
            <button
              type="button"
              class="btn btn-ghost btn-xs"
              onclick={() => (store.chatContextPreview = null)}
            >
              Close
            </button>
          </div>
          <pre class="preview-pre mono">{store.chatContextPreview.prompt}</pre>
        </div>
      {/if}

      <!-- Queued follow-ups -->
      {#if chatFollowUps.length > 0}
        <div class="followup-strip">
          <span class="mono">Queued follow-ups ({chatFollowUps.length}):</span>
          {#each chatFollowUps as q (q.id)}
            <div class="followup-item">
              <span class="followup-text">{q.body.slice(0, 60)}</span>
              <button
                type="button"
                class="btn btn-xs btn-primary"
                onclick={() => store.sendQueuedFollowUp(chat.id, q.id)}
              >
                Send now
              </button>
              <button
                type="button"
                class="btn btn-ghost btn-xs"
                onclick={() => store.removeQueuedFollowUp(chat.id, q.id)}
              >
                Remove
              </button>
            </div>
          {/each}
        </div>
      {/if}

      <!-- Compact Floating Composer Island -->
      <div class="chat-composer-wrap">
      <div class="chat-composer">
        {#if quotedTurn}
          <div class="quote-preview" data-testid="chat-quote-preview">
            <button
              type="button"
              class="quote-jump"
              onclick={() => jumpToTurn(quotedTurn.id)}
            >
              <strong>Quoting {store.getParticipantLabel(quotedTurn.author)}:</strong>
              <span>{quotedTurn.body.slice(0, 110)}</span>
            </button>
            <button
              type="button"
              class="btn btn-ghost btn-xs"
              data-testid="chat-quote-clear"
              onclick={() => store.setChatQuote(chat.id, null)}
            >
              ×
            </button>
          </div>
        {/if}

        {#if controlsPopoverOpen}
          <div class="composer-popover" role="dialog" aria-label="Conversation controls">
            <div class="popover-head">
              <strong>Collaboration &amp; access</strong>
              <button type="button" class="btn btn-ghost btn-xs" onclick={() => (controlsPopoverOpen = false)}>Done</button>
            </div>
            <div class="popover-grid">
              <label class="popover-field">
                <span>Turns</span>
                <select class="popover-select" aria-label="Conversation mode" bind:value={store.conversationMode} onchange={() => queueMicrotask(() => store.saveConversationMode())} disabled={hasBusyTurns}>
                  <option value="parallel">Parallel</option>
                  <option value="sequential">Sequential</option>
                  <option value="collaborate">Collaborate (peer calls)</option>
                </select>
              </label>
              <label class="popover-field">
                <span>Access</span>
                <select class="popover-select" aria-label="Access mode" bind:value={store.accessMode} disabled={hasBusyTurns}>
                  <option value="chat">Chat</option>
                  <option value="inspect" disabled={chat.localOnly}>Inspect</option>
                  <option value="developer" disabled={chat.localOnly}>Developer</option>
                </select>
              </label>
              <label class="popover-field">
                <span>Approvals</span>
                <select class="popover-select" aria-label="Approval mode" bind:value={store.approvalMode} disabled={hasBusyTurns}>
                  <option value="manual">Ask me</option>
                  <option value="smart">Auto safe</option>
                  <option value="all">Auto approve permitted</option>
                </select>
              </label>
              {#if store.conversationMode === 'collaborate' || store.accessMode === 'developer'}
                <label class="popover-field">
                  <span>Max peer calls</span>
                  <select class="popover-select" aria-label="Maximum extra peer calls" bind:value={store.peerCallLimit} onchange={() => queueMicrotask(() => store.saveConversationMode())} disabled={hasBusyTurns}>
                    {#each [1, 2, 3, 4, 5, 6, 7, 8] as count}
                      <option value={count}>{count}</option>
                    {/each}
                  </select>
                </label>
              {/if}
            </div>
            <p class="popover-hint">
              {#if store.accessMode === 'developer'}
                Project edits enabled after approval. Writers take turns; peer calls stay read-only.
              {:else if store.conversationMode === 'collaborate'}
                Agents decide when to consult peers and how much context to send.
              {:else}
                {store.accessMode === 'inspect' ? 'Read/list project files without shell or edits.' : 'Chat only — no project tools.'}
              {/if}
            </p>
            <div class="popover-foot">
              <button
                type="button"
                class="btn btn-xs"
                data-testid="chat-ask-all-btn"
                onclick={() => store.selectAskAll(chat.id)}
              >
                {chat.localOnly ? 'Ask All Local' : 'Ask All'}
              </button>
              {#if addableProviders.length > 0}
                <select
                  class="popover-select"
                  aria-label="Add participant to chat"
                  onchange={(e) => {
                    const val = e.currentTarget.value;
                    if (val) {
                      store.addParticipantToChat(chat.id, val);
                      e.currentTarget.value = '';
                    }
                  }}
                >
                  <option value="">+ Add participant…</option>
                  {#each addableProviders as p (p.id)}
                    <option value={p.id}>
                      {p.name} ({p.local ? `local · ${p.runtime}` : p.runtime})
                    </option>
                  {/each}
                </select>
              {/if}
            </div>
          </div>
        {/if}

        {#if modelsPopoverOpen && !chat.localOnly && chatParticipantIds.some((id) => store.modelChoices[id])}
          <div class="composer-popover" role="dialog" aria-label="Models and thinking">
            <div class="popover-head">
              <strong>Models &amp; thinking</strong>
              <button type="button" class="btn btn-ghost btn-xs" onclick={() => (modelsPopoverOpen = false)}>Done</button>
            </div>
            <div class="model-grid">
              {#each chatParticipantIds.filter((id) => store.modelChoices[id]) as pid (pid)}
                {#each [store.modelChoices[pid]] as choice}
                <div class="model-row">
                  <strong>{store.getParticipantLabel(pid)}</strong>
                  <label>
                    <span>Model</span>
                    {#if store.providerMap[pid]?.modelOptions?.length}
                      <select aria-label={store.getParticipantLabel(pid) + ' model'} class="popover-select"
                        value={choice.model ?? ''} disabled={hasBusyTurns} onchange={(e) => {
                          const model = e.currentTarget.value;
                          const levels = store.providerMap[pid]?.modelOptions?.find((m) => m.id === model)?.efforts;
                          store.setModelChoice(pid, {model, effort: levels?.length && (!choice.effort || !levels.includes(choice.effort)) ? (levels.includes('low') ? 'low' : levels[0]) : choice.effort});
                        }}>
                        <option value="">Provider default</option>
                        {#if choice.model && !store.providerMap[pid]?.modelOptions?.some((m) => m.id === choice.model)}
                          <option value={choice.model}>{choice.model} (previous)</option>
                        {/if}
                        {#each store.providerMap[pid]?.modelOptions ?? [] as model}
                          <option value={model.id}>{model.id}</option>
                        {/each}
                      </select>
                    {:else}
                      <input aria-label={store.getParticipantLabel(pid) + ' model'} class="popover-select"
                        list={'models-' + pid} placeholder="Provider default" value={choice.model ?? ''}
                        disabled={hasBusyTurns} onchange={(e) => {
                          const model = e.currentTarget.value.trim();
                          const levels = store.providerMap[pid]?.modelOptions?.find((m) => m.id === model)?.efforts;
                          store.setModelChoice(pid, {model, effort: levels?.length && choice.effort && !levels.includes(choice.effort) ? (levels.includes('low') ? 'low' : levels[0]) : choice.effort});
                        }} />
                      <datalist id={'models-' + pid}>
                        {#each [...new Set([store.providerMap[pid]?.model, ...(store.providerMap[pid]?.modelOptions ?? []).map((m) => m.id), ...store.chats.flatMap((c) => c.messages.filter((m) => m.author === pid).map((m) => m.model))].filter((m): m is string => !!m))] as model}
                          <option value={model}></option>
                        {/each}
                      </datalist>
                    {/if}
                  </label>
                  {#if pid !== 'claude'}
                    <label>
                      <span>Thinking</span>
                      <select class="popover-select" aria-label={store.getParticipantLabel(pid) + ' thinking'}
                        value={choice.effort ?? ''} disabled={hasBusyTurns}
                        onchange={(e) => store.setModelChoice(pid, {...choice, effort: e.currentTarget.value})}>
                        <option value="">Provider default</option>
                        {#each (store.providerMap[pid]?.modelOptions?.find((m) => m.id === choice.model)?.efforts ?? (pid === 'codex' ? ['none', 'minimal', 'low', 'medium', 'high', 'xhigh', 'max', 'ultra', 'persistent'] : ['low', 'medium', 'high', 'xhigh'])) as effort}
                          <option value={effort}>{effort}</option>
                        {/each}
                      </select>
                    </label>
                  {:else}
                    <span class="meta-muted mono">Auto thinking</span>
                  {/if}
                </div>
                {/each}
              {/each}
            </div>
            <p class="popover-hint">Choices apply to new turns and peer calls.</p>
          </div>
        {/if}

        {#if slashSuggestions.length > 0}
          <div class="mention-menu" role="listbox" aria-label="Slash commands">
            {#each slashSuggestions as cmd, idx (cmd.command)}
              <button
                type="button"
                class={['mention-option', { active: idx === slashIndex }]}
                onclick={() => applySlashCommand(cmd)}
              >
                <span class="mono">{cmd.command} — {cmd.label}</span>
                <span class="mention-meta">{cmd.description}</span>
              </button>
            {/each}
          </div>
        {/if}

        {#if templatesOpen}
          <div class="composer-popover" aria-label="Prompt templates">
            <div class="popover-head">
              <strong>Prompt templates</strong>
              <button type="button" class="btn btn-ghost btn-xs" onclick={() => (templatesOpen = false)}>Close</button>
            </div>
            <div class="templates-list">
              {#each templates as tpl (tpl.id)}
                <div class="template-row">
                  <button
                    type="button"
                    class="template-insert"
                    onclick={() => insertTemplate(tpl)}
                  >
                    <strong>{tpl.name}</strong>
                    <span>{tpl.body}</span>
                  </button>
                  <button
                    type="button"
                    class="btn btn-ghost btn-xs"
                    title="Delete template"
                    onclick={() => removeTemplate(tpl.id)}
                  >
                    ×
                  </button>
                </div>
              {/each}
            </div>
            <form class="template-add" onsubmit={addTemplate}>
              <input
                type="text"
                class="pin-input"
                placeholder="Template name…"
                bind:value={newTemplateName}
              />
              <input
                type="text"
                class="pin-input"
                placeholder="Prompt body…"
                bind:value={newTemplateBody}
              />
              <button type="submit" class="btn btn-xs btn-primary">Save</button>
            </form>
          </div>
        {/if}

        {#if mentionSuggestions.length > 0}
          <div class="mention-menu" role="listbox" aria-label="Mention participant">
            {#each mentionSuggestions as p, idx (p.id)}
              <button
                type="button"
                class={['mention-option', { active: idx === mentionIndex }]}
                onclick={() => applyMention(p)}
              >
                <span>{p.name}</span>
                <span class="mono mention-meta">
                  {p.local ? `local · ${p.runtime}` : `external · ${p.runtime}`}
                </span>
              </button>
            {/each}
          </div>
        {/if}

        <textarea
          bind:this={composerEl}
          class="composer-input"
          data-testid="chat-composer-input"
          rows="1"
          placeholder="Message {chat.draftTargets.length ? chat.draftTargets.map((id) => store.getParticipantLabel(id)).join(', ') : 'participants'}…  (@ mention · / command · ↑ history)"
          value={chat.draft}
          oninput={(e) => {
            store.setChatDraft(chat.id, e.currentTarget.value);
            autoResizeComposer();
          }}
          onkeydown={handleComposerKeydown}
        ></textarea>

        <div class="composer-bar">
          <div class="composer-pills">
            {#each composerParticipantIds as pid (pid)}
              <button
                type="button"
                class={[
                  'target-pill',
                  {
                    selected: isTargetSelected(chat, pid),
                    local: store.isParticipantLocal(pid),
                    codex: pid === 'codex',
                    gemini: pid === 'gemini',
                    claude: pid === 'claude',
                  },
                ]}
                data-testid="chat-target-{pid}"
                aria-pressed={isTargetSelected(chat, pid)}
                disabled={(chat.localOnly && !store.isParticipantLocal(pid)) ||
                  store.providerMap[pid]?.available === false}
                title={store.providerMap[pid]?.reason ??
                  (store.isParticipantLocal(pid)
                    ? `Local model (${store.providerMap[pid]?.runtime ?? 'ollama'})`
                    : `External provider (${store.providerMap[pid]?.runtime ?? pid})`)}
                onclick={() => store.toggleChatTarget(chat.id, pid)}
              >
                <span class="pill-dot" aria-hidden="true"></span>
                <span>{store.getParticipantLabel(pid)}</span>
              </button>
            {/each}

            <span class="bar-sep" aria-hidden="true"></span>

            <button
              type="button"
              class={['tool-pill', { active: controlsPopoverOpen }]}
              data-testid="composer-controls-btn"
              aria-expanded={controlsPopoverOpen}
              onclick={() => {
                controlsPopoverOpen = !controlsPopoverOpen;
                modelsPopoverOpen = false;
                templatesOpen = false;
              }}
              title="Turns, access mode, approvals, and peer call budget"
            >
              <span>{store.conversationMode === 'collaborate' ? 'Collab' : store.conversationMode === 'sequential' ? 'Seq' : 'Parallel'}</span>
              <span class="pill-muted">· {store.accessMode === 'developer' ? 'Dev' : store.accessMode === 'inspect' ? 'Inspect' : 'Chat'}</span>
            </button>

            {#if !chat.localOnly && chatParticipantIds.some((id) => store.modelChoices[id])}
              <button
                type="button"
                class={['tool-pill', { active: modelsPopoverOpen }]}
                data-testid="composer-models-btn"
                aria-expanded={modelsPopoverOpen}
                onclick={() => {
                  modelsPopoverOpen = !modelsPopoverOpen;
                  controlsPopoverOpen = false;
                  templatesOpen = false;
                }}
                title="Model & reasoning effort per agent"
              >
                Models
              </button>
            {/if}

            <button
              type="button"
              class={['tool-pill', { active: templatesOpen }]}
              onclick={() => {
                templatesOpen = !templatesOpen;
                controlsPopoverOpen = false;
                modelsPopoverOpen = false;
              }}
              title="Insert or manage reusable prompt templates"
            >
              Templates
            </button>

            <button
              type="button"
              class="tool-pill"
              data-testid="chat-context-preview-btn"
              onclick={() => store.previewActiveChatContext()}
              disabled={store.loadingContextPreview}
              title="Preview exact context sent to the model"
            >
              {store.loadingContextPreview ? 'Preview…' : 'Context'}
            </button>
          </div>

          <div class="composer-send-group">
            {#if hasBusyTurns}
              <button
                type="button"
                class="tool-pill"
                onclick={() => store.queueFollowUp(chat.id)}
                disabled={chat.draft.trim().length === 0 || chat.draftTargets.length === 0}
              >
                Queue
              </button>
            {/if}
            <button
              type="button"
              class="send-btn"
              data-testid="chat-send-btn"
              onclick={sendCurrentChat}
              disabled={store.sendingChat ||
                chat.draft.trim().length === 0 ||
                chat.draftTargets.length === 0}
              title={chat.draftTargets.length === 0 ? 'Select a recipient first' : 'Send message (Enter)'}
              aria-label="Send"
            >
              {#if store.sendingChat}
                <span class="mono" style="font-size:11px;">…</span>
              {:else}
                <svg width="14" height="14" viewBox="0 0 16 16" fill="none" aria-hidden="true">
                  <path d="M8 13V3.5M8 3.5L3.8 7.7M8 3.5l4.2 4.2" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" />
                </svg>
              {/if}
            </button>
          </div>
        </div>
      </div>
      </div>
    {/if}
  </div>

  <!-- Right collapsible Context Panel -->
  {#if chat && store.contextPanelOpen && !focusMode}
    <aside class="context-panel" data-testid="chat-context-panel" aria-label="Conversation context">
      <div class="ctx-section">
        <div class="ctx-title">Organization</div>
        <input
          type="text"
          class="pin-input"
          placeholder="Folder name (e.g. Backend)…"
          aria-label="Conversation folder"
          bind:value={folderDraft}
          onblur={commitFolder}
          onkeydown={(e) => {
            if (e.key === 'Enter') {
              commitFolder();
              (e.currentTarget as HTMLInputElement).blur();
            }
          }}
        />
        <form class="pin-form" style="margin-top: 6px;" onsubmit={addTagToActiveChat}>
          <input
            type="text"
            class="pin-input"
            placeholder="Add tag (e.g. bug, ui)…"
            bind:value={tagDraft}
          />
          <button type="submit" class="btn btn-xs">Tag</button>
        </form>
        {#if activeMeta.tags.length > 0}
          <div class="tag-chip-row">
            {#each activeMeta.tags as tag (tag)}
              <button
                type="button"
                class="tag-chip mono"
                title="Remove tag"
                onclick={() => removeTagFromActiveChat(tag)}
              >
                #{tag} ×
              </button>
            {/each}
          </div>
        {/if}
      </div>

      <div class="ctx-section">
        <div class="ctx-title">Instructions</div>
        <textarea
          class="ctx-textarea"
          data-testid="chat-instructions-input"
          rows="4"
          placeholder="Per-chat system/working instructions…"
          bind:value={instructionsDraft}
          onblur={commitInstructions}
        ></textarea>
      </div>

      <div class="ctx-section">
        <div class="ctx-title">Pinned Context ({chat.pins.length})</div>
        <form class="pin-form" onsubmit={handleAddPin}>
          <input
            type="text"
            class="pin-input"
            data-testid="chat-pin-input"
            placeholder="Add pinned context note…"
            bind:value={newPinText}
          />
          <button type="submit" class="btn btn-xs" data-testid="chat-pin-add-btn">Add</button>
        </form>
        {#if chat.pins.length > 0}
          <ul class="pin-list">
            {#each chat.pins as pin, idx (idx)}
              <li>
                <span>{pin}</span>
                <button
                  type="button"
                  class="btn btn-ghost btn-xs"
                  onclick={() => store.removePin(chat.id, idx)}
                >
                  ×
                </button>
              </li>
            {/each}
          </ul>
        {/if}
      </div>

      <div class="ctx-section">
        <div class="ctx-title">Bookmarks ({chat.bookmarks.length})</div>
        {#if chat.bookmarks.length === 0}
          <div class="ctx-empty">Click ☆ Save on any turn to bookmark it here.</div>
        {:else}
          <ul class="pin-list">
            {#each chat.bookmarks as bmId (bmId)}
              <li>
                <button type="button" class="bm-jump" onclick={() => jumpToTurn(bmId)}>
                  {(findTurn(chat, bmId)?.body ?? bmId).slice(0, 64)}
                </button>
              </li>
            {/each}
          </ul>
        {/if}
      </div>

      <div class="ctx-section">
        <div class="ctx-title">
          Resumable CLI Sessions ({Object.keys(chat.sessions ?? {}).length})
        </div>
        {#if Object.keys(chat.sessions ?? {}).length === 0}
          <div class="ctx-empty">
            No active session checkpoints yet. Codex & Claude CLIs save resumable session checkpoints automatically.
          </div>
        {:else}
          <ul class="pin-list">
            {#each Object.entries(chat.sessions ?? {}) as [pid, sess] (pid)}
              <li>
                <span class="mono" style="font-size:11px;">
                  {store.getParticipantLabel(pid)} · {sess.sessionId.slice(0, 10)}… ({sess.resumedCount}Δ{sess.developer ? ' dev' : ''})
                </span>
                <button
                  type="button"
                  class="btn btn-ghost btn-xs"
                  data-testid="chat-reset-session-{pid}"
                  onclick={() => store.resetChatSessions(chat.id, pid)}
                >
                  Reset
                </button>
              </li>
            {/each}
          </ul>
          <button
            type="button"
            class="btn btn-xs"
            data-testid="chat-reset-all-sessions"
            onclick={() => store.resetChatSessions(chat.id, null)}
          >
            Reset all checkpoints
          </button>
        {/if}
      </div>

      <div class="ctx-section">
        <div class="ctx-title">Participants</div>
        <ul class="pin-list">
          {#each chatParticipantIds as pid (pid)}
            <li>
              <span>
                {store.getParticipantLabel(pid)}
                <span class="mono ctx-tag">
                  {store.isParticipantLocal(pid) ? 'local' : 'ext'}
                </span>
              </span>
              {#if chat.participants.includes(pid)}
                <button
                  type="button"
                  class="btn btn-ghost btn-xs"
                  onclick={() => store.removeParticipantFromChat(chat.id, pid)}
                >
                  ×
                </button>
              {/if}
            </li>
          {/each}
        </ul>
      </div>
    </aside>
  {/if}
</section>

<style>
  .rail-filters { display: flex; gap: 4px; margin-top: 6px; }
  .rail-filter-select {
    flex: 1;
    min-width: 0;
    height: 22px;
    font-size: 10.5px;
    background: var(--bg-canvas);
    color: var(--text-secondary);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    padding: 0 4px;
  }
  .nav-arrows { display: flex; align-items: center; gap: 2px; flex-shrink: 0; }
  .bulk-bar {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 6px 14px;
    background: var(--bg-elevated);
    border-bottom: 1px solid var(--border);
    font-size: 11.5px;
    flex-wrap: wrap;
  }
  .bulk-notice { color: var(--accent, var(--codex-fg)); margin-left: auto; }
  .load-earlier-wrap { display: flex; justify-content: center; padding: 4px 0 10px; }
  .templates-list { display: flex; flex-direction: column; gap: 4px; max-height: 180px; overflow-y: auto; }
  .template-row { display: flex; align-items: flex-start; gap: 6px; }
  .template-insert {
    flex: 1;
    min-width: 0;
    text-align: left;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-surface);
    padding: 5px 8px;
    cursor: pointer;
    display: flex;
    flex-direction: column;
    gap: 2px;
    font-size: 11.5px;
  }
  .template-insert:hover { border-color: var(--accent-border); background: var(--bg-hover); }
  .template-insert span { color: var(--text-muted); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .template-add { display: flex; gap: 6px; flex-wrap: wrap; }
  .tag-chip-row { display: flex; gap: 4px; flex-wrap: wrap; margin-top: 6px; }
  .tag-chip {
    border: 1px solid var(--border);
    border-radius: 999px;
    background: var(--bg-canvas);
    color: var(--text-secondary);
    padding: 1px 7px;
    font-size: 10.5px;
    cursor: pointer;
  }
  .tag-chip:hover { border-color: var(--err-border); color: var(--err-fg); }
  .chats-shell {
    flex: 1;
    min-height: 0;
    display: flex;
    background: var(--bg-canvas);
    overflow: hidden;
  }

  .thread-rail {
    width: 228px;
    flex-shrink: 0;
    display: flex;
    flex-direction: column;
    background: var(--bg-rail);
    border-right: 1px solid var(--border);
  }

  .rail-workspace {
    padding: 10px 12px 8px;
  }

  .rail-ws-label {
    font-size: 10px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--text-muted);
    margin-bottom: 5px;
  }

  .rail-ws-row {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .ws-path {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 11px;
    color: var(--text-secondary);
  }

  .rail-controls {
    display: flex;
    gap: 6px;
    padding: 2px 12px 8px;
  }

  .new-chat-btn {
    flex: 1;
  }

  .rail-search-wrap {
    padding: 0 12px 10px;
    border-bottom: 1px solid var(--border);
  }

  .rail-search {
    width: 100%;
    height: 28px;
    padding: 0 10px;
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    font-size: 12px;
    transition: border-color var(--dur-fast) var(--ease-ui), background var(--dur-fast) var(--ease-ui);
  }

  .rail-search:focus {
    outline: none;
    border-color: var(--border-focus);
    background: var(--bg-elevated);
  }

  .chat-list {
    flex: 1;
    overflow-y: auto;
    padding: 8px;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .rail-empty {
    padding: 16px 10px;
    font-size: 12px;
    color: var(--text-muted);
    line-height: 1.45;
  }

  .chat-list-row {
    border: none;
    border-radius: var(--radius-md);
    background: transparent;
    padding: 7px 9px;
    transition: background-color var(--dur-fast) var(--ease-ui);
  }

  .chat-list-row:hover {
    background: var(--bg-hover);
  }

  .chat-list-row.selected {
    background: var(--bg-active);
  }

  .chat-select-btn {
    width: 100%;
    border: none;
    background: transparent;
    padding: 0;
    text-align: left;
  }

  .chat-row-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
  }

  .chat-row-title {
    font-size: 12.5px;
    font-weight: 500;
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .unread-pill {
    font-size: 10px;
    padding: 1px 6px;
    border-radius: var(--radius-pill);
    background: var(--accent-bg);
    color: var(--accent-fg);
  }

  .chat-row-meta {
    display: flex;
    align-items: center;
    gap: 5px;
    margin-top: 3px;
    font-size: 10.5px;
    color: var(--text-muted);
    flex-wrap: wrap;
  }

  .meta-tag {
    padding: 0 5px;
    border-radius: var(--radius-pill);
    background: var(--bg-subtle);
  }

  .meta-local {
    color: var(--local-fg);
    background: var(--local-bg);
  }

  .chat-row-actions {
    display: flex;
    gap: 4px;
    margin-top: 4px;
    opacity: 0;
    max-height: 0;
    overflow: hidden;
    transition: opacity var(--dur-fast) var(--ease-ui), max-height var(--dur-fast) var(--ease-ui);
  }

  .chat-list-row:hover .chat-row-actions,
  .chat-list-row:focus-within .chat-row-actions {
    opacity: 1;
    max-height: 28px;
  }

  .thread-main {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    position: relative;
    background: var(--bg-canvas);
  }

  .alert-slot {
    padding: 8px 16px 0;
  }

  .empty-hero {
    max-width: 480px;
    margin: auto;
    padding: 32px;
    text-align: center;
    border-radius: var(--radius-lg);
    background: var(--bg-surface);
    border: 1px solid var(--border);
    box-shadow: var(--shadow-sm);
  }

  .empty-hero h2 {
    margin: 0 0 8px;
    font-family: var(--font-display);
    font-size: 18px;
    font-weight: 650;
    letter-spacing: -0.025em;
  }

  .empty-hero p {
    margin: 0 0 18px;
    font-size: 13px;
    line-height: 1.55;
    color: var(--text-secondary);
  }

  .hero-actions {
    display: flex;
    gap: 8px;
    flex-wrap: wrap;
    justify-content: center;
  }

  .thread-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    height: 44px;
    padding: 0 14px;
    background: var(--bg-canvas);
    border-bottom: 1px solid var(--border);
    flex-shrink: 0;
    flex-wrap: nowrap;
    position: relative;
    z-index: 15;
  }

  .header-left {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    flex: 1;
    flex-wrap: nowrap;
  }

  .header-right {
    display: flex;
    align-items: center;
    gap: 3px;
    flex-shrink: 0;
    flex-wrap: nowrap;
  }

  .nav-arrows {
    display: flex;
    align-items: center;
    gap: 1px;
    flex-shrink: 0;
  }

  .icon-btn {
    width: 24px;
    padding: 0;
  }

  .is-toggled {
    background: var(--accent-bg) !important;
    color: var(--accent-fg) !important;
  }

  .title-input {
    min-width: 100px;
    max-width: 340px;
    width: 100%;
    height: 28px;
    padding: 0 8px;
    background: transparent;
    border: 1px solid transparent;
    border-radius: var(--radius-md);
    font-family: var(--font-display);
    font-size: 14px;
    font-weight: 600;
    letter-spacing: -0.02em;
    color: var(--text-primary);
    text-overflow: ellipsis;
  }

  .title-input:hover,
  .title-input:focus {
    background: var(--bg-input);
    border-color: var(--border);
    outline: none;
  }

  .more-menu-wrap {
    position: relative;
  }

  .more-btn {
    width: 26px;
    padding: 0;
    font-size: 15px;
    line-height: 1;
  }

  .header-popover {
    position: absolute;
    top: calc(100% + 6px);
    right: 0;
    min-width: 204px;
    padding: 5px;
    border-radius: var(--radius-lg);
    background: var(--bg-popover);
    backdrop-filter: blur(16px);
    -webkit-backdrop-filter: blur(16px);
    border: 1px solid var(--border-strong);
    box-shadow: var(--shadow-md);
    display: flex;
    flex-direction: column;
    gap: 2px;
    z-index: 40;
    animation: riseIn var(--dur-fast) var(--ease-ui);
  }

  .popover-item {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    width: 100%;
    padding: 6px 9px;
    border: none;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-primary);
    font-size: 12px;
    text-align: left;
    transition: background-color var(--dur-fast) var(--ease-ui);
  }

  .popover-item:hover:not(:disabled) {
    background: var(--bg-hover);
  }

  .popover-item.active {
    background: var(--accent-bg);
    color: var(--accent-fg);
  }

  .popover-hint {
    font-size: 10px;
    color: var(--text-muted);
  }

  .history-strip {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    height: 29px;
    padding: 0 14px;
    background: var(--bg-subtle);
    border-bottom: 1px solid var(--border);
    font-size: 11px;
    color: var(--text-muted);
    flex-shrink: 0;
    overflow-x: auto;
    white-space: nowrap;
  }

  .strip-telemetry {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }

  .strip-dot {
    opacity: 0.5;
  }

  .strip-toggles {
    display: flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
  }

  .micro-pill {
    display: inline-flex;
    align-items: center;
    height: 20px;
    padding: 0 8px;
    border: none;
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--text-muted);
    font-size: 10.5px;
    font-weight: 500;
    white-space: nowrap;
    transition:
      background-color var(--dur-fast) var(--ease-ui),
      color var(--dur-fast) var(--ease-ui);
  }

  .micro-pill:hover:not(:disabled) {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .micro-pill.is-ok {
    background: var(--gemini-bg);
    color: var(--gemini-fg);
  }

  .micro-pill.is-codex {
    background: var(--codex-bg);
    color: var(--codex-fg);
  }

  .micro-pill.is-gemini {
    background: var(--gemini-bg);
    color: var(--gemini-fg);
  }

  .strip-warn {
    color: var(--warn-fg);
  }

  .timeline {
    position: relative;
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 20px 24px 18px;
  }

  .empty-thread {
    max-width: 480px;
    margin: 64px auto;
    padding: 24px;
    text-align: center;
    border-radius: var(--radius-lg);
    background: var(--bg-subtle);
    border: 1px dashed var(--border-strong);
  }

  .empty-title {
    margin: 0 0 6px;
    font-size: 14px;
    font-weight: 600;
  }

  .empty-copy {
    margin: 0;
    font-size: 12.5px;
    line-height: 1.55;
    color: var(--text-secondary);
  }

  .turn-list {
    list-style: none;
    margin: 0 auto;
    padding: 0;
    max-width: 820px;
    width: 100%;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .jump-btn {
    position: sticky;
    bottom: 8px;
    float: right;
    box-shadow: var(--shadow-sm);
  }

  .preview-drawer {
    flex-shrink: 0;
    margin: 0 16px 8px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-lg);
    background: var(--bg-elevated);
    max-height: 190px;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    box-shadow: var(--shadow-md);
  }

  .preview-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 6px 12px;
    background: var(--bg-surface);
    border-bottom: 1px solid var(--border);
    font-size: 11.5px;
    color: var(--text-secondary);
  }

  .preview-pre {
    margin: 0;
    padding: 10px 12px;
    overflow-y: auto;
    font-size: 11.5px;
    white-space: pre-wrap;
  }

  .followup-strip {
    display: flex;
    flex-direction: column;
    gap: 4px;
    margin: 0 auto 6px;
    width: calc(100% - 32px);
    max-width: 820px;
    padding: 6px 12px;
    border-radius: var(--radius-md);
    background: var(--bg-elevated);
    border: 1px solid var(--border);
    font-size: 11.5px;
  }

  .followup-item {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .followup-text {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text-secondary);
  }

  /* ── Compact Floating Composer Island ───────────────────────────────── */
  .chat-composer-wrap {
    flex-shrink: 0;
    padding: 4px 16px 14px;
    display: flex;
    justify-content: center;
    background: linear-gradient(to top, var(--bg-canvas) 65%, transparent);
  }

  .chat-composer {
    position: relative;
    width: 100%;
    max-width: 820px;
    padding: 10px 12px 8px;
    border-radius: 16px;
    background: var(--bg-popover);
    backdrop-filter: blur(14px);
    -webkit-backdrop-filter: blur(14px);
    border: 1px solid var(--border-strong);
    box-shadow: var(--shadow-composer);
    display: flex;
    flex-direction: column;
    gap: 6px;
    transition: border-color var(--dur-fast) var(--ease-ui), box-shadow var(--dur-fast) var(--ease-ui);
  }

  .chat-composer:focus-within {
    border-color: var(--border-focus);
  }

  /* Upward Floating Popovers */
  .composer-popover {
    position: absolute;
    bottom: calc(100% + 8px);
    left: 0;
    right: 0;
    max-width: 560px;
    padding: 12px 14px;
    border-radius: var(--radius-lg);
    background: var(--bg-popover);
    backdrop-filter: blur(16px);
    -webkit-backdrop-filter: blur(16px);
    border: 1px solid var(--border-strong);
    box-shadow: var(--shadow-lg);
    z-index: 40;
    display: flex;
    flex-direction: column;
    gap: 10px;
    animation: riseIn 160ms var(--ease-ui);
  }

  .popover-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 12.5px;
    color: var(--text-primary);
  }

  .popover-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(140px, 1fr));
    gap: 8px;
  }

  .popover-field {
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-size: 11px;
    color: var(--text-muted);
  }

  .popover-select {
    height: 28px;
    padding: 0 8px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border);
    background: var(--bg-input);
    color: var(--text-primary);
    font-size: 12px;
  }

  .popover-hint {
    margin: 0;
    font-size: 11.5px;
    color: var(--text-muted);
    line-height: 1.4;
  }

  .popover-foot {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
    padding-top: 6px;
    border-top: 1px solid var(--border);
  }

  .model-grid {
    display: flex;
    flex-direction: column;
    gap: 7px;
  }

  .model-row {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
    font-size: 12px;
  }

  .model-row strong {
    min-width: 84px;
    font-size: 12px;
  }

  .model-row label {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 11px;
    color: var(--text-muted);
  }

  .quote-preview {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 5px 10px;
    border-radius: var(--radius-md);
    background: var(--accent-bg);
    font-size: 11.5px;
  }

  .quote-jump {
    border: none;
    background: transparent;
    color: var(--accent-fg);
    text-align: left;
    display: flex;
    gap: 6px;
    overflow: hidden;
  }

  .composer-input {
    width: 100%;
    min-height: 36px;
    max-height: 180px;
    resize: none;
    padding: 4px 4px;
    background: transparent;
    border: none;
    color: var(--text-primary);
    font-size: 13.75px;
    line-height: 1.5;
  }

  .composer-input:focus {
    outline: none;
  }

  .composer-input::placeholder {
    color: var(--text-muted);
  }

  .composer-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding-top: 2px;
  }

  .composer-pills {
    display: flex;
    align-items: center;
    gap: 4px;
    flex-wrap: wrap;
    min-width: 0;
  }

  .bar-sep {
    width: 1px;
    height: 16px;
    background: var(--border);
    margin: 0 3px;
  }

  .target-pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 24px;
    padding: 0 9px;
    border: 1px solid var(--border);
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--text-muted);
    font-size: 11.5px;
    font-weight: 500;
    transition: all var(--dur-fast) var(--ease-ui);
  }

  .pill-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--text-muted);
    opacity: 0.5;
  }

  .target-pill:hover:not(:disabled) {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .target-pill.selected {
    background: var(--accent-bg);
    border-color: var(--accent-border);
    color: var(--accent-fg);
  }

  .target-pill.selected .pill-dot {
    background: var(--accent);
    opacity: 1;
  }

  .target-pill.selected.codex {
    background: var(--codex-bg);
    border-color: var(--codex-border);
    color: var(--codex-fg);
  }
  .target-pill.selected.codex .pill-dot { background: var(--codex-accent); }

  .target-pill.selected.gemini {
    background: var(--gemini-bg);
    border-color: var(--gemini-border);
    color: var(--gemini-fg);
  }
  .target-pill.selected.gemini .pill-dot { background: var(--gemini-accent); }

  .target-pill.selected.claude {
    background: var(--claude-bg);
    border-color: var(--claude-border);
    color: var(--claude-fg);
  }
  .target-pill.selected.claude .pill-dot { background: var(--claude-accent); }

  .target-pill.selected.local {
    background: var(--local-bg);
    border-color: var(--local-border);
    color: var(--local-fg);
  }
  .target-pill.selected.local .pill-dot { background: var(--local-accent); }

  .tool-pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 24px;
    padding: 0 9px;
    border: none;
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 500;
    transition: background-color var(--dur-fast) var(--ease-ui), color var(--dur-fast) var(--ease-ui);
  }

  .tool-pill:hover:not(:disabled),
  .tool-pill.active {
    background: var(--bg-active);
    color: var(--text-primary);
  }

  .pill-muted {
    color: var(--text-muted);
    font-weight: 400;
  }

  .composer-send-group {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }

  .send-btn {
    width: 30px;
    height: 30px;
    padding: 0;
    border: none;
    border-radius: 50%;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    background: var(--accent-solid);
    color: #ffffff;
    box-shadow: 0 2px 10px rgba(99, 102, 241, 0.35);
    transition: transform var(--dur-fast) var(--ease-ui), background var(--dur-fast) var(--ease-ui), opacity var(--dur-fast) var(--ease-ui);
  }

  .send-btn:hover:not(:disabled) {
    background: var(--accent);
    transform: translateY(-1px);
  }

  .send-btn:disabled {
    background: var(--bg-active);
    color: var(--text-muted);
    box-shadow: none;
  }

  .mention-menu {
    display: flex;
    flex-direction: column;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-md);
    background: var(--bg-elevated);
    overflow: hidden;
    box-shadow: var(--shadow-md);
  }

  .mention-option {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 7px 12px;
    border: none;
    background: transparent;
    text-align: left;
    font-size: 12.5px;
  }

  .mention-option.active,
  .mention-option:hover {
    background: var(--bg-active);
  }

  .mention-meta {
    font-size: 11px;
    color: var(--text-muted);
  }

  .context-panel {
    width: 268px;
    flex-shrink: 0;
    background: var(--bg-rail);
    border-left: 1px solid var(--border);
    overflow-y: auto;
    padding: 12px;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .ctx-section {
    display: flex;
    flex-direction: column;
    gap: 7px;
  }

  .ctx-title {
    font-size: 10.5px;
    font-weight: 650;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--text-muted);
  }

  .ctx-textarea {
    width: 100%;
    padding: 8px 10px;
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    font-size: 12px;
    resize: vertical;
  }

  .pin-form {
    display: flex;
    gap: 6px;
  }

  .pin-input {
    flex: 1;
    min-width: 0;
    height: 28px;
    padding: 0 9px;
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    font-size: 12px;
  }

  .pin-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .pin-list li {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    padding: 6px 8px;
    border-radius: var(--radius-sm);
    background: var(--bg-subtle);
    font-size: 11.5px;
  }

  .bm-jump {
    border: none;
    background: transparent;
    padding: 0;
    text-align: left;
    color: var(--accent-fg);
    font-size: 11.5px;
  }

  .ctx-empty {
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .ctx-tag {
    font-size: 10px;
    color: var(--text-muted);
    margin-left: 4px;
  }

  .templates-list {
    display: flex;
    flex-direction: column;
    gap: 4px;
    max-height: 200px;
    overflow-y: auto;
  }

  .template-row {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .template-insert {
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 6px 8px;
    border: none;
    border-radius: var(--radius-sm);
    background: var(--bg-subtle);
    text-align: left;
    font-size: 12px;
  }

  .template-insert:hover {
    background: var(--bg-hover);
  }

  .template-insert span {
    font-size: 11px;
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .template-add {
    display: flex;
    gap: 6px;
    flex-wrap: wrap;
  }

  @media (max-width: 960px) {
    .thread-rail {
      width: 196px;
    }
    .context-panel {
      width: 224px;
    }
    .timeline {
      padding: 14px 12px;
    }
  }

  @media (max-width: 780px) {
    .chats-shell {
      flex-direction: column;
    }

    .thread-rail,
    .context-panel {
      width: 100%;
      max-height: 170px;
      border-right: none;
      border-left: none;
      border-bottom: 1px solid var(--border);
    }

    .chat-composer-wrap {
      padding: 4px 10px 10px;
    }

    .composer-popover {
      max-width: none;
    }
  }
</style>
