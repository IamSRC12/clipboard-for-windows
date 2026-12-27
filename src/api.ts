import { invoke } from "@tauri-apps/api/core";
import type {
  AppSettings,
  AppStateSnapshot,
  CategoryItem,
  ClipItem,
  ClipQuery,
  MigrationReport,
} from "./types";

export async function listClips(query: ClipQuery = {}): Promise<ClipItem[]> {
  return invoke<ClipItem[]>("list_clips", { query });
}

export async function listPinned(): Promise<ClipItem[]> {
  return invoke<ClipItem[]>("list_pinned");
}

export async function listCategories(): Promise<CategoryItem[]> {
  return invoke<CategoryItem[]>("list_categories");
}

export async function getStateSnapshot(
  query: ClipQuery = {},
): Promise<AppStateSnapshot> {
  return invoke<AppStateSnapshot>("get_state_snapshot", { query });
}

export async function pasteClip(id: number): Promise<void> {
  return invoke<void>("paste_clip", { id });
}

export async function copyClip(id: number): Promise<void> {
  return invoke<void>("copy_clip", { id });
}

export async function togglePin(
  id: number,
  pinLabel?: string | null,
): Promise<ClipItem> {
  return invoke<ClipItem>("toggle_pin", {
    id,
    pinLabel: pinLabel ?? null,
  });
}

export async function reorderPinned(orderedIds: number[]): Promise<void> {
  return invoke<void>("reorder_pinned", { orderedIds });
}

export async function updatePinLabel(
  id: number,
  pinLabel: string | null,
): Promise<ClipItem> {
  return invoke<ClipItem>("update_pin_label", { id, pinLabel });
}

export async function setClipCategory(
  id: number,
  category: string,
): Promise<ClipItem> {
  return invoke<ClipItem>("set_clip_category", { id, category });
}

export async function deleteClip(id: number): Promise<void> {
  return invoke<void>("delete_clip", { id });
}

export async function deleteUnpinned(): Promise<number> {
  return invoke<number>("delete_unpinned");
}

export async function deleteAll(): Promise<number> {
  return invoke<number>("delete_all");
}

export async function createCategory(name: string): Promise<CategoryItem> {
  return invoke<CategoryItem>("create_category", { name });
}

export async function deleteCategory(slug: string): Promise<void> {
  return invoke<void>("delete_category", { slug });
}

export async function restoreDefaultCategories(): Promise<CategoryItem[]> {
  return invoke<CategoryItem[]>("restore_default_categories");
}

export async function hideWindow(): Promise<void> {
  return invoke<void>("hide_window");
}

export async function showWindowNearCursor(): Promise<void> {
  return invoke<void>("show_window_near_cursor");
}

export async function resetWindowBounds(): Promise<void> {
  return invoke<void>("reset_window_bounds");
}

export async function getClipFullImage(id: number): Promise<string | null> {
  return invoke<string | null>("get_clip_full_image", { id });
}

export async function getMigrationStatus(): Promise<MigrationReport | null> {
  return invoke<MigrationReport | null>("get_migration_status");
}

export async function restoreMsClipboard(): Promise<void> {
  return invoke<void>("restore_ms_clipboard");
}

export async function getSettings(): Promise<AppSettings> {
  return invoke<AppSettings>("get_settings");
}

export async function updateSettings(
  settings: AppSettings,
): Promise<AppSettings> {
  return invoke<AppSettings>("update_settings", { settings });
}

export async function openDataFolder(): Promise<void> {
  return invoke<void>("open_data_folder");
}

export async function applyCategoryRulesNow(): Promise<number> {
  return invoke<number>("apply_category_rules_now");
}
