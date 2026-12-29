import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { createBrowserFixtureBackend } from './fixtures';
import {
  clampDimension,
  isAgentStatus,
  isChat,
  isChatChangedEvent,
  isChatPreview,
  isMessage,
  isProvidersResponse,
  isSession,
  isTerminalExitEvent,
  isTerminalOutputEvent,
  isTurnStreamEvent,
  type AgentStatus,
  type BrowserStatus,
  type Chat,
  type ChatChangedEvent,
  type ChatEdit,
  type ChatPreview,
  type ChatRequestPayload,
  type CreateTaskPayload,
  type DbBackupInfo,
  type DbIntegrityReport,
  type DesktopWindowsResponse,
  type DevCommandExitEvent,
  type DevCommandOutputEvent,
  type DevRunSummary,
  type FileReservation,
  type FileSearchHit,
  type GitBranchesReport,
  type GitCommitSummary,
  type GitDiffReport,
  type GitStatusReport,
  type Message,
  type ProvidersResponse,
  type ReserveFilePayload,
  type ReserveOutcome,
  type ResizeSessionPayload,
  type ScreenshotResult,
  type SendChatPayload,
  type SendMessagePayload,
  type Session,
  type StartSessionPayload,
  type SystemDiagnostics,
  type TandemBackend,
  type TaskBoard,
  type TaskItem,
  type TerminalExitEvent,
  type TerminalOutputEvent,
  type TurnStreamEvent,
  type TvpChangedEvent,
  type TvpItem,
  type TvpPlane,
  type UnlistenFn,
  type UpsertTvpPayload,
  type WriteInputPayload,
} from './types';

export type InvokeFn = <T>(cmd: string, args?: Record<string, unknown>) => Promise<T>;
export type ListenFn = <T>(
  event: string,
  handler: (event: { payload: T }) => void
) => Promise<UnlistenFn>;

export const TERMINAL_OUTPUT_EVENT = 'terminal-output';
export const TERMINAL_EXIT_EVENT = 'terminal-exit';
export const CHAT_CHANGED_EVENT = 'chat-changed';
export const CHAT_STREAM_EVENT = 'chat-stream';
export const DEV_COMMAND_OUTPUT_EVENT = 'dev-command-output';
export const DEV_COMMAND_EXIT_EVENT = 'dev-command-exit';
export const TVP_CHANGED_EVENT = 'tvp-changed';

export function isTauriRuntime(
  win: unknown = typeof window !== 'undefined' ? window : undefined
): boolean {
  if (typeof win !== 'object' || win === null) {
    return false;
  }
  return '__TAURI_INTERNALS__' in win;
}

export function normalizeIpcError(err: unknown): string {
  if (typeof err === 'string' && err.trim().length > 0) {
    return err.trim();
  }
  if (err instanceof Error && err.message.trim().length > 0) {
    return err.message.trim();
  }
  if (typeof err === 'object' && err !== null && 'message' in err) {
    const msg = (err as { message?: unknown }).message;
    if (typeof msg === 'string' && msg.trim().length > 0) {
      return msg.trim();
    }
  }
  return 'Unexpected backend error.';
}

export function createTauriBackend(
  invoker: InvokeFn = invoke,
  listener: ListenFn = listen
): TandemBackend {
  return {
    mode: 'live',

    async listMessages(): Promise<Message[]> {
      try {
        const raw = await invoker<unknown>('list_messages', {});
        if (!Array.isArray(raw) || !raw.every(isMessage)) {
          throw new Error('Backend returned malformed message history from list_messages.');
        }
        return [...raw].sort((a, b) => a.id - b.id);
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async sendMessage(payload: SendMessagePayload): Promise<Message> {
      if (payload.sender === payload.recipient) {
        throw new Error('Sender and recipient must be distinct agents.');
      }
      if (payload.body.trim().length === 0) {
        throw new Error('Handoff body must not be empty.');
      }

      try {
        const raw = await invoker<unknown>('send_message', {
          sender: payload.sender,
          recipient: payload.recipient,
          body: payload.body,
        });
        if (!isMessage(raw)) {
          throw new Error('Backend returned a malformed message from send_message.');
        }
        return raw;
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async probeAgents(): Promise<AgentStatus[]> {
      try {
        const raw = await invoker<unknown>('probe_agents', {});
        if (!Array.isArray(raw) || !raw.every(isAgentStatus)) {
          throw new Error('Backend returned malformed agent status list from probe_agents.');
        }
        return raw;
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async selectWorkspace(): Promise<string | null> {
      try {
        const raw = await invoker<unknown>('select_workspace', {});
        if (raw === null) return null;
        if (typeof raw !== 'string' || raw.length === 0) {
          throw new Error('Backend returned malformed workspace path from select_workspace.');
        }
        return raw;
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async getWorkspace(): Promise<string | null> {
      try {
        const raw = await invoker<unknown>('get_workspace', {});
        if (raw === null) return null;
        if (typeof raw !== 'string' || raw.length === 0) {
          throw new Error('Backend returned malformed workspace path from get_workspace.');
        }
        return raw;
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async listSessions(): Promise<Session[]> {
      try {
        const raw = await invoker<unknown>('list_sessions', {});
        if (!Array.isArray(raw) || !raw.every(isSession)) {
          throw new Error('Backend returned malformed session list from list_sessions.');
        }
        return raw;
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async startSession(payload: StartSessionPayload): Promise<Session> {
      const cols = clampDimension(payload.cols, 80);
      const rows = clampDimension(payload.rows, 24);
      try {
        const raw = await invoker<unknown>('start_session', {
          agent: payload.agent,
          workspace: payload.workspace,
          cols,
          rows,
        });
        if (!isSession(raw)) {
          throw new Error('Backend returned malformed session from start_session.');
        }
        return raw;
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async writeInput(payload: WriteInputPayload): Promise<void> {
      if (!payload.sessionId) {
        throw new Error('Cannot write input without a valid sessionId.');
      }
      try {
        await invoker<void>('write_input', {
          sessionId: payload.sessionId,
          data: payload.data,
        });
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async resizeSession(payload: ResizeSessionPayload): Promise<void> {
      if (!payload.sessionId) {
        throw new Error('Cannot resize session without a valid sessionId.');
      }
      const cols = clampDimension(payload.cols, 80);
      const rows = clampDimension(payload.rows, 24);
      try {
        await invoker<void>('resize_session', {
          sessionId: payload.sessionId,
          cols,
          rows,
        });
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async stopSession(sessionId: string): Promise<void> {
      if (!sessionId) {
        throw new Error('Cannot stop session without a valid sessionId.');
      }
      try {
        await invoker<void>('stop_session', { sessionId });
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async listenTerminalOutput(
      handler: (event: TerminalOutputEvent) => void
    ): Promise<UnlistenFn> {
      try {
        return await listener<unknown>(TERMINAL_OUTPUT_EVENT, (ev) => {
          if (isTerminalOutputEvent(ev.payload)) {
            handler(ev.payload);
          }
        });
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async listenTerminalExit(handler: (event: TerminalExitEvent) => void): Promise<UnlistenFn> {
      try {
        return await listener<unknown>(TERMINAL_EXIT_EVENT, (ev) => {
          if (isTerminalExitEvent(ev.payload)) {
            handler(ev.payload);
          }
        });
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    // USER-003 & USER-004 unified chat + local models IPC
    async listProviders(): Promise<ProvidersResponse> {
      try {
        const raw = await invoker<unknown>('list_providers', {});
        if (!isProvidersResponse(raw)) {
          throw new Error('Backend returned malformed provider list from list_providers.');
        }
        return raw;
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async listChats(workspace: string): Promise<Chat[]> {
      try {
        const raw = await invoker<unknown>('list_chats', { workspace });
        if (!Array.isArray(raw) || !raw.every(isChat)) {
          throw new Error('Backend returned malformed chat list from list_chats.');
        }
        return raw;
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async createChat(workspace: string, title: string): Promise<Chat> {
      try {
        const raw = await invoker<unknown>('create_chat', { workspace, title });
        if (!isChat(raw)) {
          throw new Error('Backend returned malformed chat from create_chat.');
        }
        return raw;
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async moveChat(workspace: string, chatId: string, draft: string): Promise<Chat | null> {
      const raw = await invoker<unknown>('move_chat', { workspace, chatId, draft });
      if (raw === null) return null;
      if (!isChat(raw)) throw new Error('Malformed moved chat.');
      return raw;
    },

    async updateChat(workspace: string, chatId: string, patch: Partial<ChatEdit>): Promise<Chat> {
      try {
        const raw = await invoker<unknown>('update_chat', { workspace, chatId, patch });
        if (!isChat(raw)) {
          throw new Error('Backend returned malformed chat from update_chat.');
        }
        return raw;
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async branchChat(
      workspace: string,
      chatId: string,
      messageId: string,
      title: string
    ): Promise<Chat> {
      try {
        const raw = await invoker<unknown>('branch_chat', {
          workspace,
          chatId,
          messageId,
          title,
        });
        if (!isChat(raw)) {
          throw new Error('Backend returned malformed chat from branch_chat.');
        }
        return raw;
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async previewChat(
      workspace: string,
      chatId: string,
      body: string,
      parentId: string | null
    ): Promise<ChatPreview> {
      try {
        const raw = await invoker<unknown>('preview_chat', {
          workspace,
          chatId,
          body,
          parentId,
        });
        if (!isChatPreview(raw)) {
          throw new Error('Backend returned malformed preview from preview_chat.');
        }
        return raw;
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async sendChat(payload: SendChatPayload): Promise<Chat> {
      try {
        const raw = await invoker<unknown>('send_chat', {
          workspace: payload.workspace,
          chatId: payload.chatId,
          body: payload.body,
          parentId: payload.parentId,
          targets: payload.targets,
          confirmExternal: payload.confirmExternal,
          ...(payload.collaboration ? { collaboration: payload.collaboration } : {}),
        });
        if (!isChat(raw)) {
          throw new Error('Backend returned malformed chat from send_chat.');
        }
        return raw;
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async cancelChat(payload: ChatRequestPayload): Promise<Chat> {
      try {
        const raw = await invoker<unknown>('cancel_chat', {
          workspace: payload.workspace,
          chatId: payload.chatId,
          requestId: payload.requestId,
        });
        if (!isChat(raw)) {
          throw new Error('Backend returned malformed chat from cancel_chat.');
        }
        return raw;
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async retryChat(payload: ChatRequestPayload): Promise<Chat> {
      try {
        const raw = await invoker<unknown>('retry_chat', {
          workspace: payload.workspace,
          chatId: payload.chatId,
          requestId: payload.requestId,
          confirmExternal: payload.confirmExternal,
        });
        if (!isChat(raw)) {
          throw new Error('Backend returned malformed chat from retry_chat.');
        }
        return raw;
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async resetChatSessions(
      workspace: string,
      chatId: string,
      participantId: string | null = null
    ): Promise<Chat> {
      try {
        const raw = await invoker<unknown>('reset_chat_sessions', {
          workspace,
          chatId,
          participantId,
        });
        if (!isChat(raw)) {
          throw new Error('Backend returned malformed chat from reset_chat_sessions.');
        }
        return raw;
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async listenChatChanged(handler: (event: ChatChangedEvent) => void): Promise<UnlistenFn> {
      try {
        return await listener<unknown>(CHAT_CHANGED_EVENT, (ev) => {
          if (isChatChangedEvent(ev.payload)) {
            handler(ev.payload);
          }
        });
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async listenChatStream(handler: (event: TurnStreamEvent) => void): Promise<UnlistenFn> {
      try {
        return await listener<unknown>(CHAT_STREAM_EVENT, (ev) => {
          if (isTurnStreamEvent(ev.payload)) {
            handler(ev.payload);
          }
        });
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    // Shared Task Board & Advisory File Reservations
    async listTaskBoard(workspace: string): Promise<TaskBoard> {
      try {
        return await invoker<TaskBoard>('list_task_board', { workspace });
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async createTask(payload: CreateTaskPayload): Promise<TaskItem> {
      try {
        return await invoker<TaskItem>('create_task', { ...payload });
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async updateTask(
      workspace: string,
      taskId: string,
      patch: Record<string, unknown>
    ): Promise<TaskItem> {
      try {
        return await invoker<TaskItem>('update_task', { workspace, taskId, patch });
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async deleteTask(workspace: string, taskId: string): Promise<void> {
      try {
        await invoker<void>('delete_task', { workspace, taskId });
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async addTaskVerification(payload: {
      workspace: string;
      taskId: string;
      command: string;
      passed: boolean;
      summary: string;
      actor: string;
    }): Promise<TaskItem> {
      try {
        return await invoker<TaskItem>('add_task_verification', { ...payload });
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async reserveFile(payload: ReserveFilePayload): Promise<ReserveOutcome> {
      try {
        return await invoker<ReserveOutcome>('reserve_file', { ...payload });
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async renewFileReservation(
      workspace: string,
      reservationId: string,
      ttlMinutes = 20
    ): Promise<FileReservation> {
      try {
        return await invoker<FileReservation>('renew_file_reservation', {
          workspace,
          reservationId,
          ttlMinutes,
        });
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async releaseFileReservation(workspace: string, reservationId: string): Promise<void> {
      try {
        await invoker<void>('release_file_reservation', { workspace, reservationId });
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    // Developer Experience
    async devGitStatus(workspace: string): Promise<GitStatusReport> {
      try {
        return await invoker<GitStatusReport>('dev_git_status', { workspace });
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async devGitDiff(
      workspace: string,
      path: string | null = null,
      staged = false
    ): Promise<GitDiffReport> {
      try {
        return await invoker<GitDiffReport>('dev_git_diff', { workspace, path, staged });
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async listDevRuns(workspace: string): Promise<DevRunSummary[]> {
      try {
        return await invoker<DevRunSummary[]>('list_dev_runs', { workspace });
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async devRunCommand(
      workspace: string,
      command: string,
      label?: string
    ): Promise<DevRunSummary> {
      try {
        return await invoker<DevRunSummary>('dev_run_command', { workspace, command, label });
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async devCancelCommand(runId: string): Promise<void> {
      try {
        await invoker<void>('dev_cancel_command', { runId });
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async listenDevCommandOutput(
      handler: (event: DevCommandOutputEvent) => void
    ): Promise<UnlistenFn> {
      try {
        return await listener<DevCommandOutputEvent>(DEV_COMMAND_OUTPUT_EVENT, (ev) => {
          if (ev.payload && typeof ev.payload.runId === 'string') {
            handler(ev.payload);
          }
        });
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async listenDevCommandExit(
      handler: (event: DevCommandExitEvent) => void
    ): Promise<UnlistenFn> {
      try {
        return await listener<DevCommandExitEvent>(DEV_COMMAND_EXIT_EVENT, (ev) => {
          if (ev.payload && typeof ev.payload.runId === 'string') {
            handler(ev.payload);
          }
        });
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    // TVP & Desktop Awareness
    async listTvpItems(workspace: string): Promise<TvpItem[]> {
      try {
        return await invoker<TvpItem[]>('list_tvp_items', { workspace });
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async upsertTvpItem(payload: UpsertTvpPayload): Promise<TvpItem> {
      try {
        return await invoker<TvpItem>('upsert_tvp_item', { ...payload });
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async deleteTvpItem(workspace: string, itemId: string): Promise<void> {
      try {
        await invoker<void>('delete_tvp_item', { workspace, itemId });
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async clearTvpPlane(workspace: string, plane: TvpPlane): Promise<void> {
      try {
        await invoker<void>('clear_tvp_plane', { workspace, plane });
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async captureScreenshot(
      mode: 'full' | 'window' | 'selection' = 'full'
    ): Promise<ScreenshotResult> {
      try {
        return await invoker<ScreenshotResult>('capture_screenshot', { mode });
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async listDesktopWindows(): Promise<DesktopWindowsResponse> {
      try {
        return await invoker<DesktopWindowsResponse>('list_desktop_windows', {});
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async getTvpOverlayState(): Promise<boolean> {
      try {
        return await invoker<boolean>('get_tvp_overlay_state', {});
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async toggleTvpOverlay(open: boolean): Promise<boolean> {
      try {
        return await invoker<boolean>('toggle_tvp_overlay', { open });
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async listenTvpChanged(handler: (event: TvpChangedEvent) => void): Promise<UnlistenFn> {
      try {
        return await listener<TvpChangedEvent>(TVP_CHANGED_EVENT, (ev) => {
          if (ev.payload && typeof ev.payload.workspace === 'string') {
            handler(ev.payload);
          }
        });
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    // Isolated Chrome Browser Automation (CDP)
    async browserStatus(): Promise<BrowserStatus> {
      try {
        return await invoker<BrowserStatus>('browser_status', {});
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async browserLaunch(url: string | null = null): Promise<BrowserStatus> {
      try {
        return await invoker<BrowserStatus>('browser_launch', { url });
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async browserClose(): Promise<BrowserStatus> {
      try {
        return await invoker<BrowserStatus>('browser_close', {});
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    // Tandem 2.0 Persistence, Backups, Diagnostics & Native Dev IPC
    async loadAppSettings(): Promise<string | null> {
      try {
        return await invoker<string | null>('load_app_settings', {});
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async saveAppSettings(json: string): Promise<void> {
      try {
        await invoker<void>('save_app_settings', { json });
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async dbIntegrityCheck(): Promise<DbIntegrityReport> {
      try {
        return await invoker<DbIntegrityReport>('db_integrity_check', {});
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async dbBackupCreate(): Promise<DbBackupInfo> {
      try {
        return await invoker<DbBackupInfo>('db_backup_create', {});
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async dbBackupList(): Promise<DbBackupInfo[]> {
      try {
        return await invoker<DbBackupInfo[]>('db_backup_list', {});
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async dbBackupRestore(filename: string): Promise<DbIntegrityReport> {
      try {
        return await invoker<DbIntegrityReport>('db_backup_restore', { filename });
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async systemDiagnostics(): Promise<SystemDiagnostics> {
      try {
        return await invoker<SystemDiagnostics>('system_diagnostics', {});
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async devGitBranches(workspace: string): Promise<GitBranchesReport> {
      try {
        return await invoker<GitBranchesReport>('dev_git_branches', { workspace });
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async devGitCheckout(
      workspace: string,
      branch: string,
      create = false
    ): Promise<GitStatusReport> {
      try {
        return await invoker<GitStatusReport>('dev_git_checkout', { workspace, branch, create });
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async devGitLog(workspace: string, limit = 25): Promise<GitCommitSummary[]> {
      try {
        return await invoker<GitCommitSummary[]>('dev_git_log', { workspace, limit });
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async devSearchFiles(workspace: string, query: string, limit = 60): Promise<FileSearchHit[]> {
      try {
        return await invoker<FileSearchHit[]>('dev_search_files', { workspace, query, limit });
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async devRevealInFinder(workspace: string, path: string): Promise<void> {
      try {
        await invoker<void>('dev_reveal_in_finder', { workspace, path });
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },

    async devOpenInEditor(workspace: string, path: string, editor?: string): Promise<string> {
      try {
        return await invoker<string>('dev_open_in_editor', {
          workspace,
          path,
          editor: editor ?? null,
        });
      } catch (err) {
        throw new Error(normalizeIpcError(err));
      }
    },
  };
}

export function resolveBackend(): TandemBackend {
  if (isTauriRuntime()) {
    return createTauriBackend();
  }
  return createBrowserFixtureBackend();
}
