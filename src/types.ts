export type ClipKind = "text" | "link" | "code" | "image";

export interface ClipItem {
  id: number;
  kind: ClipKind;
  content_text: string;
  preview_text: string;
  pin_label: string | null;
  category: string;
  source_app: string | null;
  source_title: string | null;
  sha256_hash: string;
  is_pinned: boolean;
  pin_order: number;
  image_width: number | null;
  image_height: number | null;
  image_bytes_len: number | null;
  thumb_data_url: string | null;
  hit_count: number;
  created_at: number;
  updated_at: number;
}

export interface NewClipInput {
  kind: ClipKind;
  content_text: string;
  preview_text: string;
  category?: string | null;
  source_app?: string | null;
  source_title?: string | null;
  sha256_hash: string;
  image_bytes?: number[] | null;
  image_width?: number | null;
  image_height?: number | null;
  image_bytes_len?: number | null;
  thumb_data_url?: string | null;
}

export interface CategoryItem {
  id: number;
  name: string;
  slug: string;
  is_builtin: boolean;
  sort_order: number;
  clip_count: number;
}

export interface ClipQuery {
  search?: string | null;
  category?: string | null;
  limit?: number | null;
  offset?: number | null;
}

export interface AppStateSnapshot {
  clips: ClipItem[];
  pinned: ClipItem[];
  categories: CategoryItem[];
  total_count: number;
  winv_active: boolean;
}

export interface MigrationReport {
  already_ran: boolean;
  backed_up_count: number;
  imported_count: number;
  backup_path: string | null;
  registry_disabled: boolean;
  note: string;
}

export type AppTheme = "translucent" | "light" | "dark";

export type RuleMatchKind = "any" | "text" | "link" | "code" | "image";

export interface CategoryRule {
  id: string;
  category_slug: string;
  match_kind: RuleMatchKind;
  min_chars: number | null;
  max_chars: number | null;
  strict_bounds: boolean;
  contains: string | null;
  enabled: boolean;
}

export interface AppSettings {
  theme: AppTheme;
  dark_mode: boolean;
  glass_blur: boolean;
  accent_color: string;
  translucency: number;
  winv_enabled: boolean;
  start_with_windows: boolean;
  max_history_items: number;
  image_hover_delay_ms: number;
  category_rules: CategoryRule[];
}
