/**
 * Project Renaissance — Unified Settings Architecture
 *
 * 112 distinct, typed, validated, searchable settings across 11 categories.
 * Every setting declares whether it is immediately applied to the live runtime
 * ('live') or persisted and validated for subsystem integration ('persisted').
 */

export type SettingCategoryId =
  | 'general'
  | 'appearance'
  | 'conversations'
  | 'composer'
  | 'agents'
  | 'collaboration'
  | 'developer'
  | 'visuals'
  | 'voice'
  | 'privacy'
  | 'data';

export type SettingType = 'boolean' | 'select' | 'number' | 'text';

export interface SettingOption {
  value: string;
  label: string;
}

export interface SettingDefinition {
  id: string;
  category: SettingCategoryId;
  label: string;
  description: string;
  type: SettingType;
  defaultValue: boolean | string | number;
  options?: SettingOption[];
  min?: number;
  max?: number;
  step?: number;
  unit?: string;
  workspaceOverridable?: boolean;
  /** 'live' settings take effect immediately in the UI/runtime; 'persisted' are validated & stored for backend/phase hooks. */
  effect: 'live' | 'persisted';
}

export interface SettingCategoryMeta {
  id: SettingCategoryId;
  label: string;
  description: string;
}

export type SettingsValues = Record<string, boolean | string | number>;

export interface SettingsEnvelope {
  version: number;
  exportedAt: string;
  values: SettingsValues;
}

export const SETTINGS_STORAGE_KEY = 'tandem.renaissance.settings.v1';
export const SETTINGS_SCHEMA_VERSION = 1;

export const SETTING_CATEGORIES: SettingCategoryMeta[] = [
  { id: 'general', label: 'General', description: 'Startup, defaults, windows, and notifications.' },
  { id: 'appearance', label: 'Appearance', description: 'Theme, accent, density, typography, and motion.' },
  { id: 'conversations', label: 'Conversations', description: 'Sorting, timestamps, scrolling, and context defaults.' },
  { id: 'composer', label: 'Composer', description: 'Shortcuts, autocomplete, drafts, and queueing.' },
  { id: 'agents', label: 'Agents & Models', description: 'Defaults, thinking level, verbosity, and sessions.' },
  { id: 'collaboration', label: 'Collaboration', description: 'Consultation budgets, depth, approval, and visibility.' },
  { id: 'developer', label: 'Developer Workspace', description: 'Editor, Git diffs, file search, and terminals.' },
  { id: 'visuals', label: 'Visual Protocol', description: 'Overlays, cursors, snapping, charts, and sharing.' },
  { id: 'voice', label: 'Voice & Accessibility', description: 'Audio devices, speech, captions, and contrast.' },
  { id: 'privacy', label: 'Privacy & Security', description: 'Permission profiles, local-only defaults, and redaction.' },
  { id: 'data', label: 'Data & Performance', description: 'Backups, caches, streaming throttle, and memory limits.' },
];

export const SETTING_DEFINITIONS: SettingDefinition[] = [
  // ── General (10) ───────────────────────────────────────────────────────
  {
    id: 'general.startupBehavior',
    category: 'general',
    label: 'Startup Behavior',
    description: 'What Tandem opens when launched.',
    type: 'select',
    defaultValue: 'last-workspace',
    options: [
      { value: 'last-workspace', label: 'Last workspace' },
      { value: 'chats', label: 'Chats view' },
      { value: 'tasks', label: 'Task board' },
      { value: 'terminals', label: 'Terminals' },
    ],
    effect: 'persisted',
  },
  {
    id: 'general.defaultWorkspace',
    category: 'general',
    label: 'Default Workspace Path',
    description: 'Fallback workspace directory when no workspace is active.',
    type: 'text',
    defaultValue: '',
    effect: 'persisted',
  },
  {
    id: 'general.defaultConversationMode',
    category: 'general',
    label: 'Default Conversation Mode',
    description: 'How multiple agents respond to a shared turn.',
    type: 'select',
    defaultValue: 'parallel',
    options: [
      { value: 'parallel', label: 'Parallel' },
      { value: 'sequential', label: 'Sequential' },
      { value: 'single', label: 'Single target' },
    ],
    workspaceOverridable: true,
    effect: 'persisted',
  },
  {
    id: 'general.defaultAccessMode',
    category: 'general',
    label: 'Default Access Mode',
    description: 'Initial access boundary for new conversations (independent of approval policy).',
    type: 'select',
    defaultValue: 'chat',
    options: [
      { value: 'chat', label: 'Chat' },
      { value: 'inspect', label: 'Inspect' },
      { value: 'developer', label: 'Developer' },
    ],
    workspaceOverridable: true,
    effect: 'persisted',
  },
  {
    id: 'general.defaultApprovalPolicy',
    category: 'general',
    label: 'Default Approval Policy',
    description: 'Independent policy for approving permitted agent actions.',
    type: 'select',
    defaultValue: 'ask',
    options: [
      { value: 'ask', label: 'Ask user' },
      { value: 'safe-auto', label: 'Auto-approve safe actions' },
      { value: 'boundary-auto', label: 'Auto-approve within boundary' },
    ],
    workspaceOverridable: true,
    effect: 'persisted',
  },
  {
    id: 'general.defaultAgentTeam',
    category: 'general',
    label: 'Default Agent Team',
    description: 'Initial participant roster for new chats.',
    type: 'select',
    defaultValue: 'codex-gemini',
    options: [
      { value: 'codex-gemini', label: 'Codex + Gemini' },
      { value: 'codex-claude', label: 'Codex + Claude' },
      { value: 'all-cli', label: 'All available CLIs' },
      { value: 'local-only', label: 'Local Ollama only' },
    ],
    workspaceOverridable: true,
    effect: 'persisted',
  },
  {
    id: 'general.restoreAppState',
    category: 'general',
    label: 'Restore Application State',
    description: 'Reopen the last active view and selection on startup.',
    type: 'boolean',
    defaultValue: true,
    effect: 'live',
  },
  {
    id: 'general.restoreWindows',
    category: 'general',
    label: 'Restore Window Positions',
    description: 'Remember size and position of main and floating windows.',
    type: 'boolean',
    defaultValue: true,
    effect: 'persisted',
  },
  {
    id: 'general.menuBarIntegration',
    category: 'general',
    label: 'Menu Bar Quick Access',
    description: 'Keep a lightweight Tandem status item in the macOS menu bar.',
    type: 'boolean',
    defaultValue: false,
    effect: 'persisted',
  },
  {
    id: 'general.notificationBehavior',
    category: 'general',
    label: 'Notification Behavior',
    description: 'When Tandem emits desktop alerts for turns and tasks.',
    type: 'select',
    defaultValue: 'unfocused',
    options: [
      { value: 'always', label: 'Always' },
      { value: 'unfocused', label: 'Only when unfocused' },
      { value: 'errors', label: 'Errors & approvals only' },
      { value: 'off', label: 'Off' },
    ],
    effect: 'persisted',
  },

  // ── Appearance (12) ────────────────────────────────────────────────────
  {
    id: 'appearance.theme',
    category: 'appearance',
    label: 'Theme',
    description: 'Color scheme for the entire Tandem workbench.',
    type: 'select',
    defaultValue: 'dark',
    options: [
      { value: 'dark', label: 'Dark' },
      { value: 'light', label: 'Light' },
      { value: 'system', label: 'System' },
    ],
    effect: 'live',
  },
  {
    id: 'appearance.accentColor',
    category: 'appearance',
    label: 'Accent Color',
    description: 'Primary highlight color for controls, focus rings, and active states.',
    type: 'select',
    defaultValue: 'violet',
    options: [
      { value: 'blue', label: 'Ocean Blue' },
      { value: 'emerald', label: 'Emerald' },
      { value: 'violet', label: 'Iris Violet' },
      { value: 'amber', label: 'Warm Amber' },
      { value: 'rose', label: 'Coral Rose' },
    ],
    effect: 'live',
  },
  {
    id: 'appearance.density',
    category: 'appearance',
    label: 'Interface Density',
    description: 'Controls padding and vertical rhythm across lists and panels.',
    type: 'select',
    defaultValue: 'comfortable',
    options: [
      { value: 'compact', label: 'Compact' },
      { value: 'comfortable', label: 'Comfortable' },
    ],
    effect: 'live',
  },
  {
    id: 'appearance.interfaceScale',
    category: 'appearance',
    label: 'Interface Scale',
    description: 'Global UI zoom percentage.',
    type: 'number',
    defaultValue: 100,
    min: 85,
    max: 125,
    step: 5,
    unit: '%',
    effect: 'live',
  },
  {
    id: 'appearance.fontFamily',
    category: 'appearance',
    label: 'UI Font Family',
    description: 'Primary font stack for interface text and conversations.',
    type: 'select',
    defaultValue: 'system',
    options: [
      { value: 'system', label: 'SF Pro / System' },
      { value: 'inter', label: 'Inter / Geometric' },
      { value: 'humanist', label: 'Humanist Sans' },
    ],
    effect: 'live',
  },
  {
    id: 'appearance.fontSize',
    category: 'appearance',
    label: 'Base Font Size',
    description: 'Root body text size in pixels.',
    type: 'number',
    defaultValue: 13,
    min: 11,
    max: 17,
    step: 1,
    unit: 'px',
    effect: 'live',
  },
  {
    id: 'appearance.codeFont',
    category: 'appearance',
    label: 'Code Font Family',
    description: 'Monospace stack for code blocks, diffs, and terminals.',
    type: 'select',
    defaultValue: 'sf-mono',
    options: [
      { value: 'sf-mono', label: 'SF Mono / System Mono' },
      { value: 'jetbrains', label: 'JetBrains Mono' },
      { value: 'menlo', label: 'Menlo / Consolas' },
    ],
    effect: 'live',
  },
  {
    id: 'appearance.codeHighlightTheme',
    category: 'appearance',
    label: 'Code Highlighting Theme',
    description: 'Syntax palette used inside Markdown code blocks.',
    type: 'select',
    defaultValue: 'github',
    options: [
      { value: 'github', label: 'GitHub Dark/Light' },
      { value: 'nord', label: 'Nordic Slate' },
      { value: 'solarized', label: 'Solarized' },
      { value: 'mono', label: 'Minimal Monochrome' },
    ],
    effect: 'live',
  },
  {
    id: 'appearance.animations',
    category: 'appearance',
    label: 'Interface Animations',
    description: 'Enable smooth transitions and streaming indicators.',
    type: 'boolean',
    defaultValue: true,
    effect: 'live',
  },
  {
    id: 'appearance.sidebarLayout',
    category: 'appearance',
    label: 'Sidebar Layout',
    description: 'Keep the navigation sidebar visible or collapsed.',
    type: 'select',
    defaultValue: 'collapsed',
    options: [
      { value: 'expanded', label: 'Expanded' },
      { value: 'collapsed', label: 'Compact Icon Dock (Cmd/Ctrl+B)' },
    ],
    effect: 'live',
  },
  {
    id: 'appearance.sidebarWidth',
    category: 'appearance',
    label: 'Sidebar Width',
    description: 'Width of the navigation sidebar in pixels.',
    type: 'number',
    defaultValue: 224,
    min: 180,
    max: 320,
    step: 4,
    unit: 'px',
    effect: 'live',
  },
  {
    id: 'appearance.cornerRadius',
    category: 'appearance',
    label: 'Corner Radius',
    description: 'Roundness of cards, inputs, and buttons.',
    type: 'number',
    defaultValue: 8,
    min: 2,
    max: 14,
    step: 1,
    unit: 'px',
    effect: 'live',
  },

  // ── Conversations (10) ─────────────────────────────────────────────────
  {
    id: 'conversations.autoTitles',
    category: 'conversations',
    label: 'Automatic Titles',
    description: 'Generate concise titles automatically for new conversations.',
    type: 'boolean',
    defaultValue: true,
    effect: 'persisted',
  },
  {
    id: 'conversations.defaultSort',
    category: 'conversations',
    label: 'Default Sorting',
    description: 'Order used for conversation lists.',
    type: 'select',
    defaultValue: 'recent',
    options: [
      { value: 'recent', label: 'Most recently updated' },
      { value: 'created', label: 'Newest created' },
      { value: 'title', label: 'Alphabetical' },
    ],
    effect: 'persisted',
  },
  {
    id: 'conversations.grouping',
    category: 'conversations',
    label: 'Conversation Grouping',
    description: 'Group chats in the sidebar list.',
    type: 'select',
    defaultValue: 'workspace',
    options: [
      { value: 'workspace', label: 'By workspace' },
      { value: 'date', label: 'By date' },
      { value: 'none', label: 'Flat list' },
    ],
    effect: 'persisted',
  },
  {
    id: 'conversations.timestampFormat',
    category: 'conversations',
    label: 'Timestamp Format',
    description: 'Controls how timestamps display (UTC is always stored in SQLite).',
    type: 'select',
    defaultValue: 'utc',
    options: [
      { value: 'utc', label: 'UTC' },
      { value: 'local', label: 'Local time' },
    ],
    effect: 'live',
  },
  {
    id: 'conversations.messageDensity',
    category: 'conversations',
    label: 'Message Density',
    description: 'Vertical spacing between conversation turns.',
    type: 'select',
    defaultValue: 'comfortable',
    options: [
      { value: 'compact', label: 'Compact' },
      { value: 'comfortable', label: 'Comfortable' },
      { value: 'airy', label: 'Airy' },
    ],
    effect: 'live',
  },
  {
    id: 'conversations.defaultExportFormat',
    category: 'conversations',
    label: 'Default Export Format',
    description: 'Format used when exporting conversations or messages.',
    type: 'select',
    defaultValue: 'markdown',
    options: [
      { value: 'markdown', label: 'Markdown' },
      { value: 'json', label: 'JSON' },
      { value: 'text', label: 'Plain text' },
    ],
    effect: 'persisted',
  },
  {
    id: 'conversations.draftRetentionDays',
    category: 'conversations',
    label: 'Draft Retention',
    description: 'Days to retain unfinished drafts before pruning.',
    type: 'number',
    defaultValue: 30,
    min: 1,
    max: 365,
    step: 1,
    unit: 'days',
    effect: 'persisted',
  },
  {
    id: 'conversations.autoScroll',
    category: 'conversations',
    label: 'Auto-Scroll Streaming',
    description: 'Automatically keep the latest streamed token in view.',
    type: 'boolean',
    defaultValue: true,
    effect: 'persisted',
  },
  {
    id: 'conversations.messageActionVisibility',
    category: 'conversations',
    label: 'Message Action Visibility',
    description: 'Show quick actions only on hover or always visible.',
    type: 'select',
    defaultValue: 'hover',
    options: [
      { value: 'hover', label: 'On hover / focus' },
      { value: 'always', label: 'Always visible' },
    ],
    effect: 'persisted',
  },
  {
    id: 'conversations.defaultContextMode',
    category: 'conversations',
    label: 'Default Context Mode',
    description: 'Balance completeness vs. token efficiency for new chats.',
    type: 'select',
    defaultValue: 'compact',
    options: [
      { value: 'compact', label: 'Compact (token-saving)' },
      { value: 'standard', label: 'Standard' },
    ],
    workspaceOverridable: true,
    effect: 'persisted',
  },

  // ── Composer (10) ──────────────────────────────────────────────────────
  {
    id: 'composer.sendShortcut',
    category: 'composer',
    label: 'Send Shortcut',
    description: 'Key combination that submits the active message.',
    type: 'select',
    defaultValue: 'enter',
    options: [
      { value: 'enter', label: 'Enter' },
      { value: 'mod-enter', label: 'Cmd/Ctrl + Enter' },
    ],
    effect: 'persisted',
  },
  {
    id: 'composer.multilineBehavior',
    category: 'composer',
    label: 'Multiline Auto-Resize',
    description: 'Automatically grow composer height as lines are added.',
    type: 'boolean',
    defaultValue: true,
    effect: 'persisted',
  },
  {
    id: 'composer.mentionAutocomplete',
    category: 'composer',
    label: 'Agent Mention Autocomplete',
    description: 'Show participant suggestions when typing @.',
    type: 'boolean',
    defaultValue: true,
    effect: 'persisted',
  },
  {
    id: 'composer.slashAutocomplete',
    category: 'composer',
    label: 'Slash Command Autocomplete',
    description: 'Show command suggestions when typing /.',
    type: 'boolean',
    defaultValue: true,
    effect: 'persisted',
  },
  {
    id: 'composer.fileAutocomplete',
    category: 'composer',
    label: 'File Path Autocomplete',
    description: 'Suggest workspace files inside the composer.',
    type: 'boolean',
    defaultValue: true,
    effect: 'persisted',
  },
  {
    id: 'composer.promptHistoryEnabled',
    category: 'composer',
    label: 'Prompt History Navigation',
    description: 'Recall previous prompts using arrow keys in an empty composer.',
    type: 'boolean',
    defaultValue: true,
    effect: 'persisted',
  },
  {
    id: 'composer.defaultPromptTemplate',
    category: 'composer',
    label: 'Default Prompt Template',
    description: 'Optional template prefix applied to new drafts.',
    type: 'text',
    defaultValue: '',
    effect: 'persisted',
  },
  {
    id: 'composer.attachmentBehavior',
    category: 'composer',
    label: 'Attachment Handling',
    description: 'How dropped files or images are attached to messages.',
    type: 'select',
    defaultValue: 'path-reference',
    options: [
      { value: 'path-reference', label: 'Reference path' },
      { value: 'inline-preview', label: 'Inline when supported' },
    ],
    effect: 'persisted',
  },
  {
    id: 'composer.contextPreviewBehavior',
    category: 'composer',
    label: 'Context Preview',
    description: 'When to open the token and context preview drawer.',
    type: 'select',
    defaultValue: 'manual',
    options: [
      { value: 'manual', label: 'On demand' },
      { value: 'large-turns', label: 'Warn on large turns' },
      { value: 'always', label: 'Always show summary' },
    ],
    effect: 'persisted',
  },
  {
    id: 'composer.queuedMessagePolicy',
    category: 'composer',
    label: 'Queued Message Policy',
    description: 'How follow-up messages behave while an agent is streaming.',
    type: 'select',
    defaultValue: 'queue',
    options: [
      { value: 'queue', label: 'Queue for next turn' },
      { value: 'confirm', label: 'Ask before sending' },
      { value: 'block', label: 'Wait until finished' },
    ],
    effect: 'persisted',
  },

  // ── Agents & Models (10) ───────────────────────────────────────────────
  {
    id: 'agents.defaultModelCodex',
    category: 'agents',
    label: 'Default Codex Model',
    description: 'Preferred model ID for Codex CLI (empty uses CLI default).',
    type: 'text',
    defaultValue: '',
    workspaceOverridable: true,
    effect: 'persisted',
  },
  {
    id: 'agents.defaultModelGemini',
    category: 'agents',
    label: 'Default Gemini Model',
    description: 'Preferred model ID for Antigravity / Gemini CLI.',
    type: 'text',
    defaultValue: '',
    workspaceOverridable: true,
    effect: 'persisted',
  },
  {
    id: 'agents.defaultModelClaude',
    category: 'agents',
    label: 'Default Claude Model',
    description: 'Preferred model ID for Claude CLI.',
    type: 'text',
    defaultValue: '',
    workspaceOverridable: true,
    effect: 'persisted',
  },
  {
    id: 'agents.defaultThinkingLevel',
    category: 'agents',
    label: 'Default Thinking Level',
    description: 'Requested reasoning effort where supported by the provider.',
    type: 'select',
    defaultValue: 'provider-default',
    options: [
      { value: 'provider-default', label: 'Provider default' },
      { value: 'low', label: 'Low' },
      { value: 'medium', label: 'Medium' },
      { value: 'high', label: 'High' },
    ],
    workspaceOverridable: true,
    effect: 'persisted',
  },
  {
    id: 'agents.defaultVerbosity',
    category: 'agents',
    label: 'Default Verbosity',
    description: 'Preferred response length style for agents.',
    type: 'select',
    defaultValue: 'balanced',
    options: [
      { value: 'concise', label: 'Concise' },
      { value: 'balanced', label: 'Balanced' },
      { value: 'detailed', label: 'Detailed' },
    ],
    workspaceOverridable: true,
    effect: 'persisted',
  },
  {
    id: 'agents.defaultContextBudget',
    category: 'agents',
    label: 'Default Context Budget',
    description: 'Soft token target for injected conversation context.',
    type: 'number',
    defaultValue: 24000,
    min: 2000,
    max: 200000,
    step: 1000,
    unit: 'tok',
    workspaceOverridable: true,
    effect: 'persisted',
  },
  {
    id: 'agents.sessionResumption',
    category: 'agents',
    label: 'Session Resumption',
    description: 'Reuse provider sessions with delta sync to save tokens.',
    type: 'boolean',
    defaultValue: true,
    effect: 'persisted',
  },
  {
    id: 'agents.autoSessionRecovery',
    category: 'agents',
    label: 'Automatic Session Recovery',
    description: 'Offer one-click session reset when resumption fails.',
    type: 'boolean',
    defaultValue: true,
    effect: 'persisted',
  },
  {
    id: 'agents.preferredLocalModel',
    category: 'agents',
    label: 'Preferred Local Model',
    description: 'Ollama model name prioritized for local-only mode.',
    type: 'text',
    defaultValue: '',
    workspaceOverridable: true,
    effect: 'persisted',
  },
  {
    id: 'agents.rolePreset',
    category: 'agents',
    label: 'Default Role Preset',
    description: 'Role profile applied when adding a new agent turn.',
    type: 'select',
    defaultValue: 'generalist',
    options: [
      { value: 'generalist', label: 'Generalist' },
      { value: 'architect', label: 'Architect' },
      { value: 'implementer', label: 'Implementer' },
      { value: 'reviewer', label: 'Reviewer' },
    ],
    effect: 'persisted',
  },

  // ── Collaboration (10) ─────────────────────────────────────────────────
  {
    id: 'collab.defaultConsultationBudget',
    category: 'collaboration',
    label: 'Default Consultation Budget',
    description: 'Maximum peer consultation calls allowed per branch.',
    type: 'number',
    defaultValue: 2,
    min: 0,
    max: 10,
    step: 1,
    unit: 'calls',
    workspaceOverridable: true,
    effect: 'persisted',
  },
  {
    id: 'collab.maxDelegationDepth',
    category: 'collaboration',
    label: 'Maximum Delegation Depth',
    description: 'Limits nested agent-to-agent consultations to prevent loops.',
    type: 'number',
    defaultValue: 2,
    min: 1,
    max: 5,
    step: 1,
    effect: 'persisted',
  },
  {
    id: 'collab.maxCollaborationRounds',
    category: 'collaboration',
    label: 'Max Collaboration Rounds',
    description: 'Cap on autonomous debate or review rounds per prompt.',
    type: 'number',
    defaultValue: 3,
    min: 1,
    max: 8,
    step: 1,
    effect: 'persisted',
  },
  {
    id: 'collab.consultationApproval',
    category: 'collaboration',
    label: 'Consultation Approval',
    description: 'Require explicit user approval before peer delegation.',
    type: 'select',
    defaultValue: 'auto-within-budget',
    options: [
      { value: 'always-ask', label: 'Always ask' },
      { value: 'auto-within-budget', label: 'Allow within budget' },
      { value: 'disabled', label: 'Disable auto-consultations' },
    ],
    workspaceOverridable: true,
    effect: 'persisted',
  },
  {
    id: 'collab.defaultConsultationVisibility',
    category: 'collaboration',
    label: 'Consultation Visibility',
    description: 'Default visibility of agent-to-agent consultations in timeline.',
    type: 'select',
    defaultValue: 'public',
    options: [
      { value: 'public', label: 'Public in timeline' },
      { value: 'collapsed', label: 'Collapsed summary' },
      { value: 'private', label: 'Private to invoker' },
    ],
    effect: 'persisted',
  },
  {
    id: 'collab.autoCollaboration',
    category: 'collaboration',
    label: 'Automatic Collaboration',
    description: 'Allow agents to consult peers when they judge it useful.',
    type: 'boolean',
    defaultValue: true,
    effect: 'persisted',
  },
  {
    id: 'collab.peerContextLimit',
    category: 'collaboration',
    label: 'Peer Context Messages',
    description: 'Maximum recent messages forwarded during a consultation.',
    type: 'number',
    defaultValue: 8,
    min: 0,
    max: 24,
    step: 1,
    unit: 'msgs',
    effect: 'persisted',
  },
  {
    id: 'collab.reviewerPreference',
    category: 'collaboration',
    label: 'Preferred Reviewer',
    description: 'Default peer suggested for read-only code review requests.',
    type: 'select',
    defaultValue: 'opposite',
    options: [
      { value: 'opposite', label: 'Different provider' },
      { value: 'codex', label: 'Codex' },
      { value: 'gemini', label: 'Gemini' },
      { value: 'claude', label: 'Claude' },
    ],
    effect: 'persisted',
  },
  {
    id: 'collab.taskAssignmentBehavior',
    category: 'collaboration',
    label: 'Task Assignment Sync',
    description: 'Automatically link active chat participants to task owners.',
    type: 'boolean',
    defaultValue: true,
    effect: 'persisted',
  },
  {
    id: 'collab.cancellationBehavior',
    category: 'collaboration',
    label: 'Collaboration Cancellation',
    description: 'Whether cancelling a parent turn also stops child consultations.',
    type: 'select',
    defaultValue: 'cascade',
    options: [
      { value: 'cascade', label: 'Cancel all children' },
      { value: 'parent-only', label: 'Cancel parent only' },
    ],
    effect: 'persisted',
  },

  // ── Developer Workspace (10) ───────────────────────────────────────────
  {
    id: 'developer.externalEditor',
    category: 'developer',
    label: 'External Editor',
    description: 'Application used when opening files externally.',
    type: 'select',
    defaultValue: 'vscode',
    options: [
      { value: 'vscode', label: 'VS Code' },
      { value: 'cursor', label: 'Cursor' },
      { value: 'zed', label: 'Zed' },
      { value: 'system', label: 'System default' },
    ],
    effect: 'persisted',
  },
  {
    id: 'developer.defaultDiffDisplay',
    category: 'developer',
    label: 'Default Git Diff Display',
    description: 'Preferred layout for inspecting file changes.',
    type: 'select',
    defaultValue: 'unified',
    options: [
      { value: 'unified', label: 'Unified' },
      { value: 'split', label: 'Side-by-side' },
    ],
    effect: 'persisted',
  },
  {
    id: 'developer.fileSearchBehavior',
    category: 'developer',
    label: 'File Search Mode',
    description: 'Include ignored files or respect .gitignore during search.',
    type: 'select',
    defaultValue: 'respect-gitignore',
    options: [
      { value: 'respect-gitignore', label: 'Respect .gitignore' },
      { value: 'all', label: 'Include all files' },
    ],
    effect: 'persisted',
  },
  {
    id: 'developer.fileExclusions',
    category: 'developer',
    label: 'File Exclusion Globs',
    description: 'Comma-separated patterns excluded from project searches.',
    type: 'text',
    defaultValue: 'node_modules, target, dist, .git',
    workspaceOverridable: true,
    effect: 'persisted',
  },
  {
    id: 'developer.terminalShell',
    category: 'developer',
    label: 'Terminal Shell',
    description: 'Shell binary launched for integrated terminals.',
    type: 'text',
    defaultValue: '/bin/zsh',
    effect: 'persisted',
  },
  {
    id: 'developer.terminalFont',
    category: 'developer',
    label: 'Terminal Font Size',
    description: 'Font size inside xterm.js terminal panes.',
    type: 'number',
    defaultValue: 12,
    min: 10,
    max: 18,
    step: 1,
    unit: 'px',
    effect: 'persisted',
  },
  {
    id: 'developer.terminalScrollback',
    category: 'developer',
    label: 'Terminal Scrollback Limit',
    description: 'Maximum retained lines per terminal session.',
    type: 'number',
    defaultValue: 5000,
    min: 500,
    max: 50000,
    step: 500,
    unit: 'lines',
    effect: 'persisted',
  },
  {
    id: 'developer.commandTimeoutSec',
    category: 'developer',
    label: 'Command Timeout',
    description: 'Default timeout for dev runner commands.',
    type: 'number',
    defaultValue: 300,
    min: 15,
    max: 3600,
    step: 15,
    unit: 's',
    workspaceOverridable: true,
    effect: 'persisted',
  },
  {
    id: 'developer.fileReservationMinutes',
    category: 'developer',
    label: 'File Reservation Duration',
    description: 'Default lease length when reserving workspace files.',
    type: 'number',
    defaultValue: 30,
    min: 5,
    max: 240,
    step: 5,
    unit: 'min',
    effect: 'persisted',
  },
  {
    id: 'developer.testCommand',
    category: 'developer',
    label: 'Default Test Command',
    description: 'Quick-run verification command for the active workspace.',
    type: 'text',
    defaultValue: 'npm test',
    workspaceOverridable: true,
    effect: 'persisted',
  },

  // ── Visual Protocol (10) ───────────────────────────────────────────────
  {
    id: 'visuals.overlayVisibleByDefault',
    category: 'visuals',
    label: 'Show Overlay on Startup',
    description: 'Launch with the transparent TVP desktop overlay enabled.',
    type: 'boolean',
    defaultValue: false,
    effect: 'persisted',
  },
  {
    id: 'visuals.agentLayerVisibility',
    category: 'visuals',
    label: 'Agent Layer Visibility',
    description: 'Default visibility of per-agent drawing layers.',
    type: 'select',
    defaultValue: 'all',
    options: [
      { value: 'all', label: 'All agents' },
      { value: 'active-only', label: 'Active agent only' },
      { value: 'none', label: 'Hidden until toggled' },
    ],
    effect: 'persisted',
  },
  {
    id: 'visuals.cursorAnimations',
    category: 'visuals',
    label: 'Cursor Glide Animations',
    description: 'Smoothly interpolate animated agent cursors across the screen.',
    type: 'boolean',
    defaultValue: true,
    effect: 'persisted',
  },
  {
    id: 'visuals.cursorTrail',
    category: 'visuals',
    label: 'Cursor Trail',
    description: 'Show a subtle fading path behind moving agent cursors.',
    type: 'boolean',
    defaultValue: true,
    effect: 'persisted',
  },
  {
    id: 'visuals.annotationLifetimeSec',
    category: 'visuals',
    label: 'Annotation Lifetime',
    description: 'Seconds before temporary highlights auto-fade (0 = persistent).',
    type: 'number',
    defaultValue: 0,
    min: 0,
    max: 600,
    step: 10,
    unit: 's',
    effect: 'persisted',
  },
  {
    id: 'visuals.gridSnapping',
    category: 'visuals',
    label: 'Snap Objects to Grid',
    description: 'Align moved or drawn visual objects to a normalized grid.',
    type: 'boolean',
    defaultValue: false,
    effect: 'persisted',
  },
  {
    id: 'visuals.alignmentGuides',
    category: 'visuals',
    label: 'Visual Alignment Guides',
    description: 'Display smart guides while positioning TVP cards.',
    type: 'boolean',
    defaultValue: true,
    effect: 'persisted',
  },
  {
    id: 'visuals.chartStyle',
    category: 'visuals',
    label: 'Chart Appearance',
    description: 'Default visual style for Plane 2 charts and dashboards.',
    type: 'select',
    defaultValue: 'crisp',
    options: [
      { value: 'crisp', label: 'Crisp technical' },
      { value: 'minimal', label: 'Minimal' },
      { value: 'high-contrast', label: 'High contrast' },
    ],
    effect: 'persisted',
  },
  {
    id: 'visuals.overlayOpacity',
    category: 'visuals',
    label: 'Overlay Opacity',
    description: 'Global opacity percentage for floating TVP visuals.',
    type: 'number',
    defaultValue: 92,
    min: 20,
    max: 100,
    step: 2,
    unit: '%',
    effect: 'persisted',
  },
  {
    id: 'visuals.hideDuringScreenShare',
    category: 'visuals',
    label: 'Hide During Screen Sharing',
    description: 'Automatically conceal desktop overlays when sharing your screen.',
    type: 'boolean',
    defaultValue: true,
    effect: 'persisted',
  },

  // ── Voice & Accessibility (10) ─────────────────────────────────────────
  {
    id: 'voice.audioInputDevice',
    category: 'voice',
    label: 'Audio Input Device',
    description: 'Microphone used for explicitly authorized push-to-talk capture.',
    type: 'text',
    defaultValue: 'System Default',
    effect: 'persisted',
  },
  {
    id: 'voice.audioOutputDevice',
    category: 'voice',
    label: 'Audio Output Device',
    description: 'Speaker or headphones used for agent speech synthesis.',
    type: 'text',
    defaultValue: 'System Default',
    effect: 'persisted',
  },
  {
    id: 'voice.pushToTalkShortcut',
    category: 'voice',
    label: 'Push-to-Talk Shortcut',
    description: 'Hold-to-speak shortcut (microphone stays opt-in).',
    type: 'text',
    defaultValue: 'Alt+Space',
    effect: 'persisted',
  },
  {
    id: 'voice.speechRecognition',
    category: 'voice',
    label: 'Speech Recognition Mode',
    description: 'Prefer on-device recognition whenever available.',
    type: 'select',
    defaultValue: 'local-only',
    options: [
      { value: 'local-only', label: 'Local on-device only' },
      { value: 'off', label: 'Disabled' },
    ],
    effect: 'persisted',
  },
  {
    id: 'voice.speechVoice',
    category: 'voice',
    label: 'Speech Synthesis Voice',
    description: 'Default macOS voice identifier for spoken summaries.',
    type: 'text',
    defaultValue: 'System Default',
    effect: 'persisted',
  },
  {
    id: 'voice.speechSpeed',
    category: 'voice',
    label: 'Speech Speed',
    description: 'Playback rate multiplier for synthetic speech.',
    type: 'number',
    defaultValue: 1,
    min: 0.5,
    max: 2,
    step: 0.1,
    unit: '×',
    effect: 'persisted',
  },
  {
    id: 'voice.speechVolume',
    category: 'voice',
    label: 'Speech Volume',
    description: 'Output volume percentage for spoken agent replies.',
    type: 'number',
    defaultValue: 80,
    min: 0,
    max: 100,
    step: 5,
    unit: '%',
    effect: 'persisted',
  },
  {
    id: 'voice.liveCaptions',
    category: 'voice',
    label: 'Live Speech Captions',
    description: 'Display real-time captions when voice capture or playback is active.',
    type: 'boolean',
    defaultValue: true,
    effect: 'persisted',
  },
  {
    id: 'voice.reducedMotion',
    category: 'voice',
    label: 'Reduced Motion',
    description: 'Disable non-essential animations across the interface.',
    type: 'boolean',
    defaultValue: false,
    effect: 'live',
  },
  {
    id: 'voice.highContrast',
    category: 'voice',
    label: 'High-Contrast Mode',
    description: 'Increase border and text contrast for improved legibility.',
    type: 'boolean',
    defaultValue: false,
    effect: 'live',
  },

  // ── Privacy & Security (10) ────────────────────────────────────────────
  {
    id: 'privacy.workspacePermissionProfile',
    category: 'privacy',
    label: 'Permission Profile',
    description: 'Named baseline permission profile applied to workspaces.',
    type: 'select',
    defaultValue: 'standard',
    options: [
      { value: 'strict', label: 'Strict (chat-only default)' },
      { value: 'standard', label: 'Standard (workspace scoped)' },
      { value: 'custom', label: 'Custom per workspace' },
    ],
    workspaceOverridable: true,
    effect: 'persisted',
  },
  {
    id: 'privacy.tempGrantDurationMin',
    category: 'privacy',
    label: 'Temporary Grant Duration',
    description: 'Expiration duration for temporary permission approvals.',
    type: 'number',
    defaultValue: 15,
    min: 1,
    max: 120,
    step: 1,
    unit: 'min',
    effect: 'persisted',
  },
  {
    id: 'privacy.permissionTimeoutSec',
    category: 'privacy',
    label: 'Permission Request Timeout',
    description: 'Auto-deny unanswered permission prompts after this period.',
    type: 'number',
    defaultValue: 120,
    min: 15,
    max: 600,
    step: 15,
    unit: 's',
    effect: 'persisted',
  },
  {
    id: 'privacy.sensitiveWindowExclusions',
    category: 'privacy',
    label: 'Sensitive Window Exclusions',
    description: 'App names excluded from desktop overlay context (comma-separated).',
    type: 'text',
    defaultValue: '1Password, Keychain Access, System Settings',
    effect: 'persisted',
  },
  {
    id: 'privacy.browserToolDefault',
    category: 'privacy',
    label: 'Browser Tool Availability',
    description: 'Default availability of isolated Chrome CDP tools in new chats.',
    type: 'boolean',
    defaultValue: false,
    workspaceOverridable: true,
    effect: 'persisted',
  },
  {
    id: 'privacy.tvpToolDefault',
    category: 'privacy',
    label: 'TVP Tool Availability',
    description: 'Default availability of Tandem Visual Protocol drawing tools.',
    type: 'boolean',
    defaultValue: true,
    workspaceOverridable: true,
    effect: 'persisted',
  },
  {
    id: 'privacy.localOnlyDefault',
    category: 'privacy',
    label: 'Local-Only by Default',
    description: 'Start new conversations restricted to local Ollama models.',
    type: 'boolean',
    defaultValue: false,
    workspaceOverridable: true,
    effect: 'persisted',
  },
  {
    id: 'privacy.diagnosticRedaction',
    category: 'privacy',
    label: 'Redact Secrets in Diagnostics',
    description: 'Automatically mask tokens, keys, and credentials in exported logs.',
    type: 'boolean',
    defaultValue: true,
    effect: 'persisted',
  },
  {
    id: 'privacy.auditRetentionDays',
    category: 'privacy',
    label: 'Audit History Retention',
    description: 'Days to keep local permission change audit records.',
    type: 'number',
    defaultValue: 90,
    min: 7,
    max: 365,
    step: 1,
    unit: 'days',
    effect: 'persisted',
  },
  {
    id: 'privacy.privateContextPolicy',
    category: 'privacy',
    label: 'Private Conversation Isolation',
    description: 'Exclude private chats from cross-chat or peer context sharing.',
    type: 'boolean',
    defaultValue: true,
    effect: 'persisted',
  },

  // ── Data & Performance (10) ────────────────────────────────────────────
  {
    id: 'data.backupFrequency',
    category: 'data',
    label: 'Backup Frequency',
    description: 'Schedule for automatic local SQLite backups.',
    type: 'select',
    defaultValue: 'daily',
    options: [
      { value: 'off', label: 'Manual only' },
      { value: 'daily', label: 'Daily' },
      { value: 'weekly', label: 'Weekly' },
    ],
    effect: 'persisted',
  },
  {
    id: 'data.backupRetentionCount',
    category: 'data',
    label: 'Backup Retention',
    description: 'Number of rolling backups retained on disk.',
    type: 'number',
    defaultValue: 7,
    min: 1,
    max: 30,
    step: 1,
    unit: 'copies',
    effect: 'persisted',
  },
  {
    id: 'data.cacheSizeLimitMb',
    category: 'data',
    label: 'Cache Size Limit',
    description: 'Upper bound for generated caches before pruning.',
    type: 'number',
    defaultValue: 256,
    min: 32,
    max: 2048,
    step: 32,
    unit: 'MB',
    effect: 'persisted',
  },
  {
    id: 'data.diagnosticStorageLimitMb',
    category: 'data',
    label: 'Diagnostic Storage Limit',
    description: 'Upper bound for local trace and diagnostic logs.',
    type: 'number',
    defaultValue: 128,
    min: 16,
    max: 1024,
    step: 16,
    unit: 'MB',
    effect: 'persisted',
  },
  {
    id: 'data.terminalStorageLimitMb',
    category: 'data',
    label: 'Terminal Scrollback Storage',
    description: 'Upper bound for persisted terminal output buffers.',
    type: 'number',
    defaultValue: 64,
    min: 8,
    max: 512,
    step: 8,
    unit: 'MB',
    effect: 'persisted',
  },
  {
    id: 'data.maxLiveTraceEvents',
    category: 'data',
    label: 'Max Live Trace Events',
    description: 'Bounded event count kept in memory per active turn.',
    type: 'number',
    defaultValue: 400,
    min: 50,
    max: 2000,
    step: 50,
    effect: 'persisted',
  },
  {
    id: 'data.streamRenderIntervalMs',
    category: 'data',
    label: 'Streaming Render Interval',
    description: 'Throttle interval for batching streamed token updates.',
    type: 'number',
    defaultValue: 24,
    min: 16,
    max: 200,
    step: 8,
    unit: 'ms',
    effect: 'persisted',
  },
  {
    id: 'data.memoryWarningThresholdMb',
    category: 'data',
    label: 'Memory Warning Threshold',
    description: 'Surface a subtle warning if app memory exceeds this limit.',
    type: 'number',
    defaultValue: 1024,
    min: 256,
    max: 8192,
    step: 128,
    unit: 'MB',
    effect: 'persisted',
  },
  {
    id: 'data.updateCheckFrequency',
    category: 'data',
    label: 'Update Check Frequency',
    description: 'How often Tandem checks for signed, verified releases.',
    type: 'select',
    defaultValue: 'weekly',
    options: [
      { value: 'off', label: 'Never' },
      { value: 'daily', label: 'Daily' },
      { value: 'weekly', label: 'Weekly' },
    ],
    effect: 'persisted',
  },
  {
    id: 'data.dataRecoveryMode',
    category: 'data',
    label: 'Crash Recovery Mode',
    description: 'How interrupted turns are surfaced on the next launch.',
    type: 'select',
    defaultValue: 'mark-interrupted',
    options: [
      { value: 'mark-interrupted', label: 'Mark failed & offer retry' },
      { value: 'prompt', label: 'Prompt before resuming' },
    ],
    effect: 'persisted',
  },
];

const DEFINITION_MAP = new Map<string, SettingDefinition>(
  SETTING_DEFINITIONS.map((def) => [def.id, def])
);

export function getSettingDefinition(id: string): SettingDefinition | undefined {
  return DEFINITION_MAP.get(id);
}

export function getDefaultSettings(): SettingsValues {
  const defaults: SettingsValues = {};
  for (const def of SETTING_DEFINITIONS) {
    defaults[def.id] = def.defaultValue;
  }
  return defaults;
}

export function validateSettingValue(
  def: SettingDefinition,
  raw: unknown
): boolean | string | number | null {
  if (def.type === 'boolean') {
    return typeof raw === 'boolean' ? raw : null;
  }
  if (def.type === 'number') {
    if (typeof raw !== 'number' || !Number.isFinite(raw)) return null;
    let clamped = raw;
    if (typeof def.min === 'number') clamped = Math.max(def.min, clamped);
    if (typeof def.max === 'number') clamped = Math.min(def.max, clamped);
    return clamped;
  }
  if (def.type === 'select') {
    if (typeof raw !== 'string') return null;
    if (def.options && !def.options.some((opt) => opt.value === raw)) return null;
    return raw;
  }
  if (typeof raw !== 'string') return null;
  return raw.slice(0, 500);
}

export function loadSettings(): SettingsValues {
  const values = getDefaultSettings();
  try {
    if (typeof localStorage === 'undefined') return values;
    const raw = localStorage.getItem(SETTINGS_STORAGE_KEY);
    if (!raw) return values;
    const parsed = JSON.parse(raw) as Partial<SettingsEnvelope> | Record<string, unknown>;
    const candidate =
      parsed && typeof parsed === 'object' && 'values' in parsed && parsed.values && typeof parsed.values === 'object'
        ? (parsed.values as Record<string, unknown>)
        : (parsed as Record<string, unknown>);
    for (const def of SETTING_DEFINITIONS) {
      if (Object.prototype.hasOwnProperty.call(candidate, def.id)) {
        const validated = validateSettingValue(def, candidate[def.id]);
        if (validated !== null) {
          values[def.id] = validated;
        }
      }
    }
  } catch {
    // Fall back safely to defaults on corrupted storage.
  }
  return values;
}

export function saveSettings(values: SettingsValues): void {
  try {
    if (typeof localStorage === 'undefined') return;
    const envelope: SettingsEnvelope = {
      version: SETTINGS_SCHEMA_VERSION,
      exportedAt: new Date().toISOString(),
      values,
    };
    localStorage.setItem(SETTINGS_STORAGE_KEY, JSON.stringify(envelope));
  } catch {
    // Ignore storage quota / private mode failures.
  }
}

export function searchSettings(
  query: string,
  category: SettingCategoryId | 'all' = 'all'
): SettingDefinition[] {
  const q = query.trim().toLowerCase();
  return SETTING_DEFINITIONS.filter((def) => {
    if (category !== 'all' && def.category !== category) return false;
    if (!q) return true;
    return (
      def.label.toLowerCase().includes(q) ||
      def.description.toLowerCase().includes(q) ||
      def.id.toLowerCase().includes(q) ||
      def.category.toLowerCase().includes(q)
    );
  });
}

export function exportSettingsJson(values: SettingsValues): string {
  const envelope: SettingsEnvelope = {
    version: SETTINGS_SCHEMA_VERSION,
    exportedAt: new Date().toISOString(),
    values,
  };
  return JSON.stringify(envelope, null, 2);
}

export function importSettingsJson(
  jsonText: string,
  current: SettingsValues
): { ok: true; values: SettingsValues; updatedCount: number; skippedCount: number } | { ok: false; error: string } {
  let parsed: unknown;
  try {
    parsed = JSON.parse(jsonText);
  } catch {
    return { ok: false, error: 'Invalid JSON file.' };
  }
  if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) {
    return { ok: false, error: 'Settings payload must be a JSON object.' };
  }
  const obj = parsed as Record<string, unknown>;
  const source =
    obj.values && typeof obj.values === 'object' && !Array.isArray(obj.values)
      ? (obj.values as Record<string, unknown>)
      : obj;

  const next: SettingsValues = { ...current };
  let updatedCount = 0;
  let skippedCount = 0;

  for (const [key, raw] of Object.entries(source)) {
    const def = DEFINITION_MAP.get(key);
    if (!def) {
      skippedCount += 1;
      continue;
    }
    const validated = validateSettingValue(def, raw);
    if (validated === null) {
      skippedCount += 1;
      continue;
    }
    if (next[key] !== validated) {
      next[key] = validated;
      updatedCount += 1;
    }
  }
  return { ok: true, values: next, updatedCount, skippedCount };
}

const FONT_STACKS: Record<string, string> = {
  system: "-apple-system, BlinkMacSystemFont, 'SF Pro Text', 'Inter', 'Segoe UI', sans-serif",
  inter: "'Inter', -apple-system, BlinkMacSystemFont, 'Segoe UI', sans-serif",
  humanist: "'Avenir Next', 'Segoe UI', -apple-system, sans-serif",
};

const CODE_FONT_STACKS: Record<string, string> = {
  'sf-mono': "'SF Mono', ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace",
  jetbrains: "'JetBrains Mono', 'SF Mono', ui-monospace, Menlo, monospace",
  menlo: "Menlo, Consolas, ui-monospace, monospace",
};

export function resolveEffectiveTheme(themeSetting: unknown): 'dark' | 'light' {
  if (themeSetting === 'light') return 'light';
  if (themeSetting === 'system' && typeof window !== 'undefined' && typeof window.matchMedia === 'function') {
    return window.matchMedia('(prefers-color-scheme: light)').matches ? 'light' : 'dark';
  }
  return 'dark';
}

export function applyAppearanceSettings(values: SettingsValues): void {
  if (typeof document === 'undefined') return;
  const root = document.documentElement;
  const theme = resolveEffectiveTheme(values['appearance.theme']);
  root.setAttribute('data-theme', theme);
  root.setAttribute('data-accent', String(values['appearance.accentColor'] ?? 'violet'));
  root.setAttribute('data-density', String(values['appearance.density'] ?? 'comfortable'));
  root.setAttribute('data-code-theme', String(values['appearance.codeHighlightTheme'] ?? 'github'));
  root.setAttribute('data-msg-density', String(values['conversations.messageDensity'] ?? 'comfortable'));

  const reducedMotion =
    values['voice.reducedMotion'] === true || values['appearance.animations'] === false;
  root.setAttribute('data-motion', reducedMotion ? 'reduced' : 'normal');
  root.setAttribute('data-animations', reducedMotion ? 'none' : 'full');
  root.setAttribute('data-contrast', values['voice.highContrast'] === true ? 'high' : 'normal');

  const fontFamily = String(values['appearance.fontFamily'] ?? 'system');
  root.style.setProperty('--font-sans', FONT_STACKS[fontFamily] ?? FONT_STACKS.system);

  const codeFont = String(values['appearance.codeFont'] ?? 'sf-mono');
  root.style.setProperty('--font-mono', CODE_FONT_STACKS[codeFont] ?? CODE_FONT_STACKS['sf-mono']);

  const fontSize = Number(values['appearance.fontSize'] ?? 13);
  if (Number.isFinite(fontSize)) {
    root.style.setProperty('--font-size-base', `${fontSize}px`);
  }

  const scale = Number(values['appearance.interfaceScale'] ?? 100);
  if (Number.isFinite(scale)) {
    root.style.setProperty('--ui-scale', `${scale / 100}`);
  }

  const radius = Number(values['appearance.cornerRadius'] ?? 8);
  if (Number.isFinite(radius)) {
    root.style.setProperty('--radius-md', `${radius}px`);
    root.style.setProperty('--radius-sm', `${Math.max(4, radius - 2)}px`);
    root.style.setProperty('--radius-lg', `${Math.min(20, radius + 6)}px`);
  }

  const sidebarWidth = Number(values['appearance.sidebarWidth'] ?? 224);
  if (Number.isFinite(sidebarWidth)) {
    root.style.setProperty('--sidebar-width', `${sidebarWidth}px`);
  }
}
