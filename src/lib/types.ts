export interface Note {
  id: string;
  folder_id: string | null;
  content: string;
  is_pinned: boolean;
  pinned_at?: number | null;
  version: number;
  updated_at: number;
  deleted_at: number | null;
}

export interface Folder {
  id: string;
  name: string;
  color?: string | null;
  sort_order: number;
  updated_at: number;
  deleted_at: number | null;
}

export interface Attachment {
  id: string;
  note_id: string;
  mime_type: string;
  data_base64: string;
  width: number | null;
  height: number | null;
  created_at: number;
}

export interface NoteQuery {
  folder_id?: string | null;
  pinned_only?: boolean;
  trashed?: boolean;
  search?: string;
}

export type NavView = 'all' | 'uncategorized' | 'pinned' | 'trash' | string;
export type ThemePreference = 'system' | 'light' | 'dark';

export type TextBlockKind = 'h1' | 'h2' | 'h3' | 'p' | 'todo' | 'bullet' | 'numbered' | 'quote';

export interface TextBlock {
  id: string;
  type: TextBlockKind;
  html: string;
  checked?: boolean;
}

export interface TableBlock {
  id: string;
  type: 'table';
  rows: string[][];
}

export interface ImageBlock {
  id: string;
  type: 'image';
  src: string;
  alt: string;
  size: 'sm' | 'md' | 'full';
}

export interface CodeBlock {
  id: string;
  type: 'code';
  language: string;
  code: string;
}

export interface DividerBlock {
  id: string;
  type: 'divider';
}

export type EditorBlock = TextBlock | TableBlock | ImageBlock | CodeBlock | DividerBlock;

export interface NoteMeta {
  title: string;
  summary: string;
  totalTodos: number;
  doneTodos: number;
  hasTable: boolean;
  hasImage: boolean;
  hasCode: boolean;
  charCount: number;
}

export interface BackupBundle {
  schema_version: number;
  exported_at: number;
  folders: Folder[];
  notes: Note[];
  attachments: Attachment[];
}

export interface ImportSummary {
  folders_imported: number;
  notes_imported: number;
  attachments_imported: number;
}

export type SyncStateKind = 'disconnected' | 'idle' | 'syncing' | 'offline' | 'error';

export interface SyncStatus {
  configured: boolean;
  state: SyncStateKind;
  server_url: string | null;
  email: string | null;
  user_id: string | null;
  device_id: string;
  pending_count: number;
  last_synced_at: number | null;
  last_server_seq: number;
  ws_connected: boolean;
  last_error: string | null;
}

export interface SyncServerHealth {
  status: string;
  version: string;
  allow_register: boolean;
  invite_code_required: boolean;
}

export interface SyncUpdatedPayload {
  pulled_folders: number;
  pulled_notes: number;
  conflicts: number;
}

export interface UiState {
  sidebar_open: boolean;
  sidebar_width: number;
  list_width: number;
  pinned_open: boolean;
  active_nav: NavView;
  active_note_id: string | null;
  theme: ThemePreference;
}
