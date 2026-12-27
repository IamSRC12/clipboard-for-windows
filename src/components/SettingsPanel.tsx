import { useState } from "react";
import {
  Check,
  Filter,
  FolderOpen,
  Plus,
  RotateCcw,
  Settings,
  Sparkles,
  Sun,
  Moon,
  Trash2,
  X,
} from "lucide-react";
import type {
  AppSettings,
  AppTheme,
  CategoryItem,
  CategoryRule,
  RuleMatchKind,
} from "../types";

export interface SettingsPanelProps {
  settings: AppSettings;
  categories: CategoryItem[];
  onChange: (next: AppSettings) => void;
  onClose: () => void;
  onCreateCategory: (name: string) => Promise<void> | void;
  onDeleteCategory: (slug: string) => Promise<void> | void;
  onApplyRulesNow: () => Promise<void> | void;
  onResetBounds: () => void;
  onOpenDataFolder: () => void;
  onRestoreMsClipboard: () => void;
}

const ACCENT_PRESETS = [
  { name: "Blue", hex: "#2563eb" },
  { name: "Indigo", hex: "#4f46e5" },
  { name: "Teal", hex: "#0d9488" },
  { name: "Emerald", hex: "#059669" },
  { name: "Rose", hex: "#e11d48" },
  { name: "Amber", hex: "#d97706" },
  { name: "Slate", hex: "#475569" },
];

const THEME_OPTIONS: Array<{ id: AppTheme; label: string; icon: typeof Sparkles }> = [
  { id: "translucent", label: "Translucent", icon: Sparkles },
  { id: "light", label: "Light", icon: Sun },
  { id: "dark", label: "Dark", icon: Moon },
];

const HISTORY_LIMITS = [1000, 5000, 10000, 25000];
const HOVER_DELAYS = [
  { label: "1s", ms: 1000 },
  { label: "2s", ms: 2000 },
  { label: "3s", ms: 3000 },
  { label: "5s", ms: 5000 },
  { label: "8s", ms: 8000 },
];

export function SettingsPanel({
  settings,
  categories,
  onChange,
  onClose,
  onCreateCategory,
  onDeleteCategory,
  onApplyRulesNow,
  onResetBounds,
  onOpenDataFolder,
  onRestoreMsClipboard,
}: SettingsPanelProps) {
  const [newCatName, setNewCatName] = useState("");
  const [ruleSlug, setRuleSlug] = useState("");
  const [ruleKind, setRuleKind] = useState<RuleMatchKind>("link");
  const [ruleMin, setRuleMin] = useState("");
  const [ruleMax, setRuleMax] = useState("");
  const [ruleContains, setRuleContains] = useState("");

  const customCategories = categories.filter((c) => !c.is_builtin);
  const activeRuleSlug =
    ruleSlug && customCategories.some((c) => c.slug === ruleSlug)
      ? ruleSlug
      : customCategories[0]?.slug ?? "";

  const patch = (partial: Partial<AppSettings>) => {
    const next: AppSettings = { ...settings, ...partial };
    if (partial.theme === "dark") next.dark_mode = true;
    if (partial.theme === "light") next.dark_mode = false;
    onChange(next);
  };

  const handleAddCategory = async () => {
    const trimmed = newCatName.trim();
    if (!trimmed) return;
    setNewCatName("");
    await onCreateCategory(trimmed);
  };

  const handleAddRule = () => {
    if (!activeRuleSlug) return;
    const minVal = ruleMin.trim() === "" ? null : Math.max(0, Number(ruleMin));
    const maxVal = ruleMax.trim() === "" ? null : Math.max(0, Number(ruleMax));
    const newRule: CategoryRule = {
      id: `rule_${Date.now()}_${Math.random().toString(36).slice(2, 6)}`,
      category_slug: activeRuleSlug,
      match_kind: ruleKind,
      min_chars: minVal !== null && Number.isFinite(minVal) ? minVal : null,
      max_chars: maxVal !== null && Number.isFinite(maxVal) ? maxVal : null,
      contains: ruleContains.trim() || null,
      enabled: true,
    };
    patch({ category_rules: [...(settings.category_rules ?? []), newRule] });
    setRuleMin("");
    setRuleMax("");
    setRuleContains("");
  };

  const handleToggleRule = (id: string) => {
    patch({
      category_rules: (settings.category_rules ?? []).map((r) =>
        r.id === id ? { ...r, enabled: !r.enabled } : r,
      ),
    });
  };

  const handleDeleteRule = (id: string) => {
    patch({
      category_rules: (settings.category_rules ?? []).filter((r) => r.id !== id),
    });
  };

  return (
    <div
      role="dialog"
      aria-label="Settings"
      data-no-global-nav="true"
      className="slim-scroll flex-1 min-h-0 overflow-y-auto px-3.5 pb-3 pt-1 select-none"
    >
      <div className="mb-2.5 flex items-center justify-between border-b border-[var(--cfw-border)] pb-2">
        <div className="flex items-center gap-1.5 text-[13px] font-semibold text-[var(--cfw-text-primary)]">
          <Settings size={14} strokeWidth={1.9} aria-hidden="true" />
          <span>Settings</span>
        </div>
        <button
          type="button"
          onClick={onClose}
          aria-label="Close settings"
          className="flex h-[24px] w-[24px] items-center justify-center rounded-[6px] text-[var(--cfw-text-secondary)] transition-colors hover:bg-[var(--cfw-surface-hover)] hover:text-[var(--cfw-text-primary)]"
        >
          <X size={14} strokeWidth={1.9} aria-hidden="true" />
        </button>
      </div>

      <div className="flex flex-col gap-3">
        {/* Theme */}
        <section className="rounded-[10px] border border-[var(--cfw-border)] bg-[var(--cfw-surface)] p-2.5">
          <div className="mb-2 text-[11px] font-semibold uppercase tracking-[0.04em] text-[var(--cfw-text-muted)]">
            Theme
          </div>
          <div className="grid grid-cols-3 gap-1.5">
            {THEME_OPTIONS.map((opt) => {
              const Icon = opt.icon;
              const active = settings.theme === opt.id;
              return (
                <button
                  key={opt.id}
                  type="button"
                  onClick={() => patch({ theme: opt.id })}
                  className={`flex items-center justify-center gap-1.5 rounded-[8px] border px-2 py-1.5 text-[12px] font-medium transition-colors ${
                    active
                      ? "border-[var(--cfw-pill-active-border)] bg-[var(--cfw-pill-active)] text-[var(--cfw-text-primary)]"
                      : "border-[var(--cfw-border)] bg-transparent text-[var(--cfw-text-secondary)] hover:bg-[var(--cfw-surface-hover)] hover:text-[var(--cfw-text-primary)]"
                  }`}
                >
                  <Icon size={13} strokeWidth={1.9} aria-hidden="true" />
                  <span>{opt.label}</span>
                </button>
              );
            })}
          </div>

          {settings.theme === "translucent" && (
            <div className="mt-2.5 flex flex-col gap-2 border-t border-[var(--cfw-border)] pt-2.5">
              <div className="flex items-center justify-between text-[12px]">
                <span className="font-medium text-[var(--cfw-text-primary)]">
                  Dark mode glass
                </span>
                <button
                  type="button"
                  role="switch"
                  aria-checked={settings.dark_mode}
                  onClick={() => patch({ dark_mode: !settings.dark_mode })}
                  className={`relative h-[20px] w-[36px] rounded-full transition-colors ${
                    settings.dark_mode
                      ? "bg-[var(--cfw-accent)]"
                      : "bg-[rgba(100,116,139,0.35)]"
                  }`}
                >
                  <span
                    className={`absolute top-[2px] h-[16px] w-[16px] rounded-full bg-white shadow transition-transform ${
                      settings.dark_mode ? "left-[18px]" : "left-[2px]"
                    }`}
                  />
                </button>
              </div>

              <div>
                <div className="mb-1 flex items-center justify-between text-[11.5px]">
                  <span className="text-[var(--cfw-text-secondary)]">
                    Glass opacity (lower = more see-through)
                  </span>
                  <span className="tabular-nums font-medium text-[var(--cfw-text-primary)]">
                    {settings.translucency}%
                  </span>
                </div>
                <input
                  type="range"
                  min={15}
                  max={96}
                  step={1}
                  value={settings.translucency}
                  onChange={(e) =>
                    patch({ translucency: Number(e.target.value) })
                  }
                  className="h-1.5 w-full cursor-pointer accent-[var(--cfw-accent)]"
                />
              </div>
            </div>
          )}
        </section>

        {/* Accent Color */}
        <section className="rounded-[10px] border border-[var(--cfw-border)] bg-[var(--cfw-surface)] p-2.5">
          <div className="mb-2 text-[11px] font-semibold uppercase tracking-[0.04em] text-[var(--cfw-text-muted)]">
            Accent Color
          </div>
          <div className="flex flex-wrap items-center gap-2">
            {ACCENT_PRESETS.map((preset) => {
              const selected =
                settings.accent_color.toLowerCase() === preset.hex.toLowerCase();
              return (
                <button
                  key={preset.hex}
                  type="button"
                  title={preset.name}
                  aria-label={`${preset.name} accent`}
                  onClick={() => patch({ accent_color: preset.hex })}
                  style={{ backgroundColor: preset.hex }}
                  className={`flex h-[24px] w-[24px] items-center justify-center rounded-full transition-transform hover:scale-105 ${
                    selected
                      ? "ring-2 ring-offset-2 ring-[var(--cfw-text-primary)] ring-offset-transparent"
                      : ""
                  }`}
                >
                  {selected && (
                    <Check size={12.5} strokeWidth={2.5} className="text-white" />
                  )}
                </button>
              );
            })}
            <label
              title="Custom color"
              className="ml-auto flex cursor-pointer items-center gap-1.5 text-[11.5px] text-[var(--cfw-text-secondary)]"
            >
              <span>Custom</span>
              <input
                type="color"
                value={settings.accent_color}
                onChange={(e) => patch({ accent_color: e.target.value })}
                className="h-[22px] w-[28px] cursor-pointer rounded border border-[var(--cfw-border)] bg-transparent p-0"
              />
            </label>
          </div>
        </section>

        {/* Manage Categories */}
        <section className="rounded-[10px] border border-[var(--cfw-border)] bg-[var(--cfw-surface)] p-2.5 flex flex-col gap-2">
          <div className="text-[11px] font-semibold uppercase tracking-[0.04em] text-[var(--cfw-text-muted)]">
            Manage Categories
          </div>

          <div className="flex gap-1.5">
            <input
              type="text"
              data-no-global-nav="true"
              value={newCatName}
              onChange={(e) => setNewCatName(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") {
                  e.preventDefault();
                  void handleAddCategory();
                }
              }}
              placeholder="New category name..."
              className="flex-1 min-w-0 rounded-[7px] border border-[var(--cfw-border-strong)] bg-[var(--cfw-flyout-bg)] px-2.5 py-1 text-[12px] text-[var(--cfw-text-primary)] placeholder:text-[var(--cfw-text-muted)]"
            />
            <button
              type="button"
              onClick={() => void handleAddCategory()}
              className="flex items-center gap-1 rounded-[7px] bg-[var(--cfw-accent)] px-2.5 py-1 text-[12px] font-medium text-white transition-opacity hover:opacity-90"
            >
              <Plus size={13} strokeWidth={2.2} />
              <span>Add</span>
            </button>
          </div>

          {customCategories.length === 0 ? (
            <div className="text-[11.5px] text-[var(--cfw-text-muted)]">
              No custom categories yet. Add one above to organize or auto-filter clips.
            </div>
          ) : (
            <div className="flex flex-col gap-1">
              {customCategories.map((cat) => (
                <div
                  key={cat.slug}
                  className="flex items-center justify-between rounded-[7px] border border-[var(--cfw-border)] px-2.5 py-1"
                >
                  <div className="min-w-0 flex items-center gap-2">
                    <span className="truncate text-[12px] font-medium text-[var(--cfw-text-primary)]">
                      {cat.name}
                    </span>
                    <span className="rounded-full bg-[var(--cfw-accent-soft)] px-1.5 py-[1px] text-[10px] font-medium text-[var(--cfw-accent)]">
                      {cat.clip_count}
                    </span>
                  </div>
                  <button
                    type="button"
                    aria-label={`Delete category ${cat.name}`}
                    title={`Delete "${cat.name}"`}
                    onClick={() => {
                      const nextRules = (settings.category_rules ?? []).filter(
                        (r) => r.category_slug !== cat.slug,
                      );
                      patch({ category_rules: nextRules });
                      void onDeleteCategory(cat.slug);
                    }}
                    className="flex h-[24px] w-[24px] items-center justify-center rounded-[6px] text-[var(--cfw-danger)] transition-colors hover:bg-[var(--cfw-danger-soft)]"
                  >
                    <Trash2 size={13} strokeWidth={1.9} />
                  </button>
                </div>
              ))}
            </div>
          )}
        </section>

        {/* Auto-Filter Rules */}
        <section className="rounded-[10px] border border-[var(--cfw-border)] bg-[var(--cfw-surface)] p-2.5 flex flex-col gap-2">
          <div className="flex items-center justify-between">
            <div className="flex items-center gap-1.5 text-[11px] font-semibold uppercase tracking-[0.04em] text-[var(--cfw-text-muted)]">
              <Filter size={11.5} strokeWidth={2} />
              <span>Auto-Filter Rules</span>
            </div>
            {(settings.category_rules ?? []).length > 0 && (
              <button
                type="button"
                onClick={() => void onApplyRulesNow()}
                className="rounded-[6px] border border-[var(--cfw-pill-active-border)] bg-[var(--cfw-pill-active)] px-2 py-0.5 text-[11px] font-medium text-[var(--cfw-text-primary)] hover:opacity-90"
              >
                Apply to existing clips
              </button>
            )}
          </div>

          {customCategories.length === 0 ? (
            <div className="text-[11.5px] text-[var(--cfw-text-muted)]">
              Create a custom category above to attach auto-filter rules.
            </div>
          ) : (
            <div className="flex flex-col gap-1.5 rounded-[8px] border border-[var(--cfw-border)] p-2">
              <div className="grid grid-cols-2 gap-1.5">
                <select
                  value={activeRuleSlug}
                  onChange={(e) => setRuleSlug(e.target.value)}
                  className="rounded-[6px] border border-[var(--cfw-border-strong)] bg-[var(--cfw-flyout-bg)] px-2 py-1 text-[11.5px] text-[var(--cfw-text-primary)]"
                >
                  {customCategories.map((c) => (
                    <option key={c.slug} value={c.slug}>
                      → {c.name}
                    </option>
                  ))}
                </select>
                <select
                  value={ruleKind}
                  onChange={(e) => setRuleKind(e.target.value as RuleMatchKind)}
                  className="rounded-[6px] border border-[var(--cfw-border-strong)] bg-[var(--cfw-flyout-bg)] px-2 py-1 text-[11.5px] text-[var(--cfw-text-primary)]"
                >
                  <option value="link">Links only</option>
                  <option value="text">Text only</option>
                  <option value="code">Code only</option>
                  <option value="any">Any text/link/code</option>
                </select>
              </div>
              <div className="grid grid-cols-2 gap-1.5">
                <input
                  type="number"
                  min={0}
                  data-no-global-nav="true"
                  value={ruleMin}
                  onChange={(e) => setRuleMin(e.target.value)}
                  placeholder="Min chars (≥)"
                  className="rounded-[6px] border border-[var(--cfw-border-strong)] bg-[var(--cfw-flyout-bg)] px-2 py-1 text-[11.5px] text-[var(--cfw-text-primary)] placeholder:text-[var(--cfw-text-muted)]"
                />
                <input
                  type="number"
                  min={0}
                  data-no-global-nav="true"
                  value={ruleMax}
                  onChange={(e) => setRuleMax(e.target.value)}
                  placeholder="Max chars (≤)"
                  className="rounded-[6px] border border-[var(--cfw-border-strong)] bg-[var(--cfw-flyout-bg)] px-2 py-1 text-[11.5px] text-[var(--cfw-text-primary)] placeholder:text-[var(--cfw-text-muted)]"
                />
              </div>
              <div className="flex gap-1.5">
                <input
                  type="text"
                  data-no-global-nav="true"
                  value={ruleContains}
                  onChange={(e) => setRuleContains(e.target.value)}
                  placeholder="Contains text / domain (optional)"
                  className="flex-1 min-w-0 rounded-[6px] border border-[var(--cfw-border-strong)] bg-[var(--cfw-flyout-bg)] px-2 py-1 text-[11.5px] text-[var(--cfw-text-primary)] placeholder:text-[var(--cfw-text-muted)]"
                />
                <button
                  type="button"
                  onClick={handleAddRule}
                  className="rounded-[6px] bg-[var(--cfw-accent)] px-2.5 py-1 text-[11.5px] font-medium text-white hover:opacity-90"
                >
                  Add Rule
                </button>
              </div>
            </div>
          )}

          {(settings.category_rules ?? []).length > 0 && (
            <div className="flex flex-col gap-1">
              {(settings.category_rules ?? []).map((rule) => {
                const catName =
                  customCategories.find((c) => c.slug === rule.category_slug)
                    ?.name ?? rule.category_slug;
                const conds: string[] = [rule.match_kind.toUpperCase()];
                if (rule.min_chars !== null) conds.push(`≥${rule.min_chars}ch`);
                if (rule.max_chars !== null) conds.push(`≤${rule.max_chars}ch`);
                if (rule.contains) conds.push(`"${rule.contains}"`);
                return (
                  <div
                    key={rule.id}
                    className="flex items-center justify-between gap-2 rounded-[7px] border border-[var(--cfw-border)] px-2 py-1 text-[11.5px]"
                  >
                    <div className="min-w-0 flex items-center gap-1.5">
                      <input
                        type="checkbox"
                        checked={rule.enabled}
                        onChange={() => handleToggleRule(rule.id)}
                        className="accent-[var(--cfw-accent)] cursor-pointer"
                      />
                      <span className="truncate font-medium text-[var(--cfw-text-primary)]">
                        {conds.join(" · ")} → {catName}
                      </span>
                    </div>
                    <button
                      type="button"
                      aria-label="Delete rule"
                      onClick={() => handleDeleteRule(rule.id)}
                      className="flex h-[22px] w-[22px] shrink-0 items-center justify-center rounded-[5px] text-[var(--cfw-danger)] hover:bg-[var(--cfw-danger-soft)]"
                    >
                      <Trash2 size={12} />
                    </button>
                  </div>
                );
              })}
            </div>
          )}
        </section>

        {/* Behavior */}
        <section className="rounded-[10px] border border-[var(--cfw-border)] bg-[var(--cfw-surface)] p-2.5 flex flex-col gap-2.5">
          <div className="text-[11px] font-semibold uppercase tracking-[0.04em] text-[var(--cfw-text-muted)]">
            Behavior
          </div>

          <div className="flex items-center justify-between text-[12px]">
            <span className="font-medium text-[var(--cfw-text-primary)]">
              Global Win + V shortcut
            </span>
            <button
              type="button"
              role="switch"
              aria-checked={settings.winv_enabled}
              onClick={() => patch({ winv_enabled: !settings.winv_enabled })}
              className={`relative h-[20px] w-[36px] rounded-full transition-colors ${
                settings.winv_enabled
                  ? "bg-[var(--cfw-accent)]"
                  : "bg-[rgba(100,116,139,0.35)]"
              }`}
            >
              <span
                className={`absolute top-[2px] h-[16px] w-[16px] rounded-full bg-white shadow transition-transform ${
                  settings.winv_enabled ? "left-[18px]" : "left-[2px]"
                }`}
              />
            </button>
          </div>

          <div className="flex items-center justify-between text-[12px]">
            <span className="font-medium text-[var(--cfw-text-primary)]">
              Start with Windows
            </span>
            <button
              type="button"
              role="switch"
              aria-checked={settings.start_with_windows}
              onClick={() =>
                patch({ start_with_windows: !settings.start_with_windows })
              }
              className={`relative h-[20px] w-[36px] rounded-full transition-colors ${
                settings.start_with_windows
                  ? "bg-[var(--cfw-accent)]"
                  : "bg-[rgba(100,116,139,0.35)]"
              }`}
            >
              <span
                className={`absolute top-[2px] h-[16px] w-[16px] rounded-full bg-white shadow transition-transform ${
                  settings.start_with_windows ? "left-[18px]" : "left-[2px]"
                }`}
              />
            </button>
          </div>

          <div className="flex items-center justify-between text-[12px]">
            <span className="font-medium text-[var(--cfw-text-primary)]">
              Image hover preview delay
            </span>
            <select
              value={settings.image_hover_delay_ms}
              onChange={(e) =>
                patch({ image_hover_delay_ms: Number(e.target.value) })
              }
              className="rounded-[7px] border border-[var(--cfw-border-strong)] bg-[var(--cfw-flyout-bg)] px-2 py-1 text-[11.5px] font-medium text-[var(--cfw-text-primary)]"
            >
              {HOVER_DELAYS.map((d) => (
                <option key={d.ms} value={d.ms}>
                  {d.label}
                </option>
              ))}
            </select>
          </div>

          <div className="flex items-center justify-between text-[12px]">
            <span className="font-medium text-[var(--cfw-text-primary)]">
              Max unpinned history
            </span>
            <select
              value={settings.max_history_items}
              onChange={(e) =>
                patch({ max_history_items: Number(e.target.value) })
              }
              className="rounded-[7px] border border-[var(--cfw-border-strong)] bg-[var(--cfw-flyout-bg)] px-2 py-1 text-[11.5px] font-medium text-[var(--cfw-text-primary)]"
            >
              {HISTORY_LIMITS.map((n) => (
                <option key={n} value={n}>
                  {n.toLocaleString()} items
                </option>
              ))}
            </select>
          </div>
        </section>

        {/* Data & System */}
        <section className="rounded-[10px] border border-[var(--cfw-border)] bg-[var(--cfw-surface)] p-2.5 flex flex-col gap-1.5">
          <div className="mb-0.5 text-[11px] font-semibold uppercase tracking-[0.04em] text-[var(--cfw-text-muted)]">
            Data & System
          </div>

          <button
            type="button"
            onClick={onResetBounds}
            className="flex items-center gap-2 rounded-[7px] border border-[var(--cfw-border)] px-2.5 py-1.5 text-left text-[12px] font-medium text-[var(--cfw-text-primary)] transition-colors hover:bg-[var(--cfw-surface-hover)]"
          >
            <RotateCcw
              size={13}
              strokeWidth={1.9}
              className="text-[var(--cfw-text-secondary)]"
            />
            <span>Reset window size & position</span>
          </button>

          <button
            type="button"
            onClick={onOpenDataFolder}
            className="flex items-center gap-2 rounded-[7px] border border-[var(--cfw-border)] px-2.5 py-1.5 text-left text-[12px] font-medium text-[var(--cfw-text-primary)] transition-colors hover:bg-[var(--cfw-surface-hover)]"
          >
            <FolderOpen
              size={13}
              strokeWidth={1.9}
              className="text-[var(--cfw-text-secondary)]"
            />
            <span>Open local data folder</span>
          </button>

          <button
            type="button"
            onClick={onRestoreMsClipboard}
            className="flex items-center gap-2 rounded-[7px] border border-[var(--cfw-border)] px-2.5 py-1.5 text-left text-[12px] font-medium text-[var(--cfw-text-primary)] transition-colors hover:bg-[var(--cfw-surface-hover)]"
          >
            <RotateCcw
              size={13}
              strokeWidth={1.9}
              className="text-[var(--cfw-accent)]"
            />
            <span>Restore Microsoft Clipboard History</span>
          </button>
        </section>
      </div>
    </div>
  );
}
