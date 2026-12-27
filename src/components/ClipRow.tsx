import React, { useEffect, useRef, useState } from "react";
import {
  ArrowDown,
  ArrowUp,
  Check,
  Code2,
  Copy,
  FileText,
  GripVertical,
  Link2,
  Pin,
  Tag,
  Trash2,
} from "lucide-react";
import type { CategoryItem, ClipItem } from "../types";

export interface ClipRowProps {
  item: ClipItem;
  isActive: boolean;
  assignableCategories: CategoryItem[];
  nowTick: number;
  imageHoverDelayMs?: number;
  onImageHoverPreview?: (item: ClipItem) => void;
  onImageHoverCancel?: () => void;
  showDragHandle?: boolean;
  canMoveUp?: boolean;
  canMoveDown?: boolean;
  onMoveUp?: () => void;
  onMoveDown?: () => void;
  onSelect: () => void;
  onPaste: () => void;
  onCopy: () => void;
  onTogglePin: () => void;
  onSetCategory: (categorySlug: string) => void;
  onDelete: () => void;
}

function defaultCategorySlugForKind(kind: ClipItem["kind"]): string {
  switch (kind) {
    case "link":
      return "links";
    case "code":
      return "code";
    case "image":
      return "images";
    default:
      return "text";
  }
}

function formatRelativeTime(timestamp: number, nowMs: number): string {
  const tsMs = timestamp > 0 && timestamp < 1e12 ? timestamp * 1000 : timestamp;
  const diffSec = Math.max(0, Math.floor((nowMs - tsMs) / 1000));

  if (diffSec < 45) return "just now";
  const mins = Math.floor(diffSec / 60);
  if (mins < 60) return `${mins}m ago`;
  const hours = Math.floor(mins / 60);
  if (hours < 24) return `${hours}h ago`;
  const days = Math.floor(hours / 24);
  if (days < 7) return `${days}d ago`;
  const weeks = Math.floor(days / 7);
  if (weeks < 5) return `${weeks}w ago`;
  const months = Math.floor(days / 30);
  if (months < 12) return `${months}mo ago`;
  const years = Math.floor(days / 365);
  return `${years}y ago`;
}

function getPreviewLine(item: ClipItem): string {
  if (item.kind === "image") {
    const label = item.preview_text?.trim();
    if (label) return label;
    if (item.image_width && item.image_height) {
      return `Image (${item.image_width}×${item.image_height} PNG)`;
    }
    return "Image";
  }

  const raw = (item.preview_text || item.content_text || "").replace(/\s+/g, " ").trim();
  return raw || "(empty clip)";
}

function AppIconBadge({ item }: { item: ClipItem }): JSX.Element {
  const src = (item.source_app || "").toLowerCase();

  if (src.includes("code.exe") || src.includes("cursor.exe") || /\b(vscode|code|cursor)\b/.test(src)) {
    return (
      <span
        className="w-7 h-7 rounded-[7px] shrink-0 flex items-center justify-center"
        style={{ background: "rgba(37, 99, 235, 0.1)" }}
        aria-hidden="true"
      >
        <svg width="17" height="17" viewBox="0 0 24 24" fill="none">
          <path
            d="M17.5 3.2L8.4 11.4 4.5 8.5 2.7 9.9l4.2 3.1-4.2 3.1 1.8 1.4 3.9-2.9 9.1 8.2 3.8-1.8V5l-3.8-1.8z"
            fill="#007ACC"
          />
          <path d="M17.5 3.2l3.8 1.8v14l-3.8 1.8V3.2z" fill="#1F9CF0" />
          <path d="M17.5 17.1l-6.1-4.1 6.1-4.1v8.2z" fill="#E6F4FF" />
        </svg>
      </span>
    );
  }

  if (
    src.includes("terminal") ||
    src.includes("powershell") ||
    src.includes("pwsh") ||
    src.includes("cmd.exe") ||
    src.includes("wt.exe") ||
    src.includes("windowsterminal") ||
    src.includes("wsl") ||
    src.includes("bash")
  ) {
    return (
      <span
        className="w-7 h-7 rounded-[7px] shrink-0 flex items-center justify-center"
        style={{ background: "#1E293B" }}
        aria-hidden="true"
      >
        <svg width="16" height="16" viewBox="0 0 24 24" fill="none">
          <path
            d="M6.5 8.2L10.8 12l-4.3 3.8"
            stroke="#F8FAFC"
            strokeWidth="2.1"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
          <path
            d="M12.5 16h5"
            stroke="#94A3B8"
            strokeWidth="2.1"
            strokeLinecap="round"
          />
        </svg>
      </span>
    );
  }

  if (
    item.kind === "image" ||
    src.includes("snippingtool") ||
    src.includes("screenclipping") ||
    src.includes("screensketch") ||
    src.includes("sharex")
  ) {
    return (
      <span
        className="w-7 h-7 rounded-[7px] shrink-0 flex items-center justify-center"
        style={{ background: "rgba(14, 165, 233, 0.12)" }}
        aria-hidden="true"
      >
        <svg width="16" height="16" viewBox="0 0 24 24" fill="none">
          <path
            d="M6 2v14a2 2 0 0 0 2 2h14"
            stroke="#0284C7"
            strokeWidth="2"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
          <path
            d="M18 22V8a2 2 0 0 0-2-2H2"
            stroke="#0369A1"
            strokeWidth="2"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
          <circle cx="12.5" cy="11.5" r="2" fill="#38BDF8" />
        </svg>
      </span>
    );
  }

  if (
    src.includes("chrome") ||
    src.includes("msedge") ||
    src.includes("edge") ||
    src.includes("firefox") ||
    src.includes("brave") ||
    src.includes("opera") ||
    src.includes("vivaldi")
  ) {
    return (
      <span
        className="w-7 h-7 rounded-[7px] shrink-0 flex items-center justify-center"
        style={{ background: "rgba(15, 118, 110, 0.1)" }}
        aria-hidden="true"
      >
        <svg width="16" height="16" viewBox="0 0 24 24" fill="none">
          <circle cx="12" cy="12" r="8.5" stroke="#0F766E" strokeWidth="1.8" />
          <ellipse cx="12" cy="12" rx="3.8" ry="8.5" stroke="#0F766E" strokeWidth="1.6" />
          <path d="M3.8 12h16.4" stroke="#0F766E" strokeWidth="1.6" />
          <path d="M5.5 7.5h13M5.5 16.5h13" stroke="#14B8A6" strokeWidth="1.3" />
        </svg>
      </span>
    );
  }

  if (item.kind === "link") {
    return (
      <span
        className="w-7 h-7 rounded-[7px] shrink-0 flex items-center justify-center"
        style={{ background: "rgba(37, 99, 235, 0.09)", color: "#2563EB" }}
        aria-hidden="true"
      >
        <Link2 size={15} strokeWidth={2} />
      </span>
    );
  }

  if (item.kind === "code") {
    return (
      <span
        className="w-7 h-7 rounded-[7px] shrink-0 flex items-center justify-center"
        style={{ background: "rgba(51, 65, 85, 0.1)", color: "#334155" }}
        aria-hidden="true"
      >
        <Code2 size={15} strokeWidth={2} />
      </span>
    );
  }

  return (
    <span
      className="w-7 h-7 rounded-[7px] shrink-0 flex items-center justify-center"
      style={{ background: "rgba(100, 116, 139, 0.1)", color: "#475569" }}
      aria-hidden="true"
    >
      <FileText size={15} strokeWidth={1.9} />
    </span>
  );
}

export const ClipRow: React.FC<ClipRowProps> = ({
  item,
  isActive,
  assignableCategories,
  nowTick,
  imageHoverDelayMs = 5000,
  onImageHoverPreview,
  onImageHoverCancel,
  showDragHandle = false,
  canMoveUp = false,
  canMoveDown = false,
  onMoveUp,
  onMoveDown,
  onSelect,
  onPaste,
  onCopy,
  onTogglePin,
  onSetCategory,
  onDelete,
}) => {
  const [catMenuOpen, setCatMenuOpen] = useState(false);
  const catMenuRef = useRef<HTMLDivElement>(null);
  const hoverTimerRef = useRef<number | null>(null);

  const cancelHover = () => {
    if (hoverTimerRef.current !== null) {
      window.clearTimeout(hoverTimerRef.current);
      hoverTimerRef.current = null;
    }
    onImageHoverCancel?.();
  };

  useEffect(() => {
    return () => {
      if (hoverTimerRef.current !== null) {
        window.clearTimeout(hoverTimerRef.current);
      }
    };
  }, []);

  const handleMouseEnter = () => {
    if (item.kind !== "image" || !onImageHoverPreview || imageHoverDelayMs <= 0) {
      return;
    }
    if (hoverTimerRef.current !== null) {
      window.clearTimeout(hoverTimerRef.current);
    }
    hoverTimerRef.current = window.setTimeout(() => {
      hoverTimerRef.current = null;
      onImageHoverPreview(item);
    }, imageHoverDelayMs);
  };

  useEffect(() => {
    if (!catMenuOpen) return;
    const handlePointerDown = (event: MouseEvent) => {
      if (catMenuRef.current && !catMenuRef.current.contains(event.target as Node)) {
        setCatMenuOpen(false);
      }
    };
    const handleKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.stopPropagation();
        setCatMenuOpen(false);
      }
    };
    document.addEventListener("mousedown", handlePointerDown);
    document.addEventListener("keydown", handleKey, true);
    return () => {
      document.removeEventListener("mousedown", handlePointerDown);
      document.removeEventListener("keydown", handleKey, true);
    };
  }, [catMenuOpen]);

  const preview = getPreviewLine(item);
  const relativeTime = formatRelativeTime(item.updated_at, nowTick);
  const assignedCustom = assignableCategories.find(
    (c) => !c.is_builtin && c.slug === item.category,
  );
  const defaultSlug = defaultCategorySlugForKind(item.kind);

  const handleRowKeyDown = (event: React.KeyboardEvent<HTMLDivElement>) => {
    if (event.target !== event.currentTarget) return;
    if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      onPaste();
    }
  };

  return (
    <div
      role="option"
      aria-selected={isActive}
      tabIndex={-1}
      onClick={() => {
        cancelHover();
        onPaste();
      }}
      onFocus={onSelect}
      onMouseEnter={handleMouseEnter}
      onMouseLeave={cancelHover}
      onKeyDown={handleRowKeyDown}
      title={
        item.kind === "image"
          ? imageHoverDelayMs > 0
            ? `${preview} — hover ${Math.round(imageHoverDelayMs / 1000)}s to preview`
            : preview
          : item.content_text
      }
      className={`group relative flex items-center gap-2.5 h-[52px] px-2.5 py-1.5 rounded-[10px] border select-none transition-colors duration-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--cfw-accent)] ${
        showDragHandle ? "cursor-grab active:cursor-grabbing" : "cursor-pointer"
      } ${isActive ? "clip-row-active" : "clip-row"}`}
    >
      {showDragHandle && (
        <span
          title="Drag up or down to reorder pinned clip"
          className="flex shrink-0 items-center text-[var(--cfw-text-muted)] opacity-60 group-hover:opacity-100 -ml-1 -mr-1"
          aria-hidden="true"
        >
          <GripVertical size={14} strokeWidth={1.9} />
        </span>
      )}
      <AppIconBadge item={item} />

      {item.kind === "image" && item.thumb_data_url && (
        <img
          src={item.thumb_data_url}
          alt={preview}
          className="w-[46px] h-[34px] rounded-[6px] object-cover border border-[var(--cfw-border-strong)] shrink-0"
          draggable={false}
        />
      )}

      <div className="flex-1 min-w-0 flex flex-col justify-center">
        <div
          className="text-[12.5px] font-medium leading-[1.3] truncate"
          style={{ color: "var(--cfw-text-primary)" }}
        >
          {preview}
        </div>
        <div
          className="flex items-center gap-1.5 text-[11px] leading-[1.2] mt-0.5 truncate"
          style={{ color: "var(--cfw-text-muted)" }}
        >
          <span className="truncate">{relativeTime}</span>
          {assignedCustom && (
            <span className="inline-flex items-center rounded-full bg-[var(--cfw-accent-soft)] px-1.5 py-[1px] text-[10px] font-medium text-[var(--cfw-accent)] shrink-0">
              {assignedCustom.name}
            </span>
          )}
        </div>
      </div>

      <div
        className="flex items-center gap-0.5 shrink-0"
        onClick={(e) => e.stopPropagation()}
        onMouseEnter={cancelHover}
      >
        {showDragHandle && (onMoveUp || onMoveDown) && (
          <div className="hidden group-hover:flex items-center gap-0.5 mr-0.5">
            <button
              type="button"
              disabled={!canMoveUp}
              aria-label="Move pinned clip up"
              title="Move up"
              onClick={(e) => {
                e.stopPropagation();
                onMoveUp?.();
              }}
              className="w-[22px] h-[22px] rounded flex items-center justify-center transition-colors hover:bg-[var(--cfw-surface-hover)] disabled:opacity-30"
              style={{ color: "var(--cfw-text-secondary)" }}
            >
              <ArrowUp size={12.5} strokeWidth={2} />
            </button>
            <button
              type="button"
              disabled={!canMoveDown}
              aria-label="Move pinned clip down"
              title="Move down"
              onClick={(e) => {
                e.stopPropagation();
                onMoveDown?.();
              }}
              className="w-[22px] h-[22px] rounded flex items-center justify-center transition-colors hover:bg-[var(--cfw-surface-hover)] disabled:opacity-30"
              style={{ color: "var(--cfw-text-secondary)" }}
            >
              <ArrowDown size={12.5} strokeWidth={2} />
            </button>
          </div>
        )}

        {assignableCategories.length > 0 && (
          <div ref={catMenuRef} className="relative">
            <button
              type="button"
              aria-label="Assign category"
              title={assignedCustom ? `Category: ${assignedCustom.name}` : "Assign category"}
              onClick={(e) => {
                e.stopPropagation();
                setCatMenuOpen((prev) => !prev);
              }}
              className="w-[26px] h-[26px] rounded-md flex items-center justify-center cursor-pointer transition-colors hover:bg-[var(--cfw-surface-hover)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--cfw-accent)]"
              style={{ color: assignedCustom ? "var(--cfw-accent)" : "var(--cfw-text-secondary)" }}
            >
              <Tag size={13.5} strokeWidth={1.85} />
            </button>

            {catMenuOpen && (
              <div
                role="menu"
                aria-label="Assign category"
                className="flyout-acrylic absolute right-0 top-[30px] z-50 min-w-[144px] rounded-[9px] p-1"
              >
                {assignableCategories.map((cat) => {
                  const selected = item.category === cat.slug;
                  return (
                    <button
                      key={cat.slug}
                      type="button"
                      role="menuitem"
                      onClick={(e) => {
                        e.stopPropagation();
                        setCatMenuOpen(false);
                        onSetCategory(selected ? defaultSlug : cat.slug);
                      }}
                      className="flex w-full items-center justify-between gap-2 rounded-[6px] px-2 py-1 text-left text-[12px] font-medium text-[var(--cfw-text-primary)] hover:bg-[var(--cfw-surface-hover)]"
                    >
                      <span className="truncate">{cat.name}</span>
                      {selected && (
                        <Check size={12.5} strokeWidth={2.2} className="shrink-0 text-[var(--cfw-accent)]" />
                      )}
                    </button>
                  );
                })}
                {assignedCustom && (
                  <>
                    <div className="my-1 h-px bg-[var(--cfw-border)]" />
                    <button
                      type="button"
                      role="menuitem"
                      onClick={(e) => {
                        e.stopPropagation();
                        setCatMenuOpen(false);
                        onSetCategory(defaultSlug);
                      }}
                      className="flex w-full items-center rounded-[6px] px-2 py-1 text-left text-[11.5px] font-medium text-[var(--cfw-text-muted)] hover:bg-[var(--cfw-surface-hover)] hover:text-[var(--cfw-text-primary)]"
                    >
                      Reset to default
                    </button>
                  </>
                )}
              </div>
            )}
          </div>
        )}

        <button
          type="button"
          aria-label="Copy clip"
          title="Copy"
          onClick={(e) => {
            e.stopPropagation();
            onCopy();
          }}
          className="w-[26px] h-[26px] rounded-md flex items-center justify-center cursor-pointer transition-colors hover:bg-[var(--cfw-surface-hover)] hover:text-[var(--cfw-text-primary)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--cfw-accent)]"
          style={{ color: "var(--cfw-text-secondary)" }}
        >
          <Copy size={14} strokeWidth={1.85} />
        </button>

        <button
          type="button"
          aria-label={item.is_pinned ? "Unpin clip" : "Pin clip"}
          title={item.is_pinned ? "Unpin (P)" : "Pin (P)"}
          onClick={(e) => {
            e.stopPropagation();
            onTogglePin();
          }}
          className="w-[26px] h-[26px] rounded-md flex items-center justify-center cursor-pointer transition-colors hover:bg-[var(--cfw-surface-hover)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--cfw-accent)]"
          style={{ color: item.is_pinned ? "var(--cfw-accent)" : "var(--cfw-text-secondary)" }}
        >
          <Pin
            size={14}
            strokeWidth={1.85}
            style={{ fill: item.is_pinned ? "var(--cfw-accent)" : "none" }}
          />
        </button>

        <button
          type="button"
          aria-label="Delete clip"
          title="Delete (Del)"
          onClick={(e) => {
            e.stopPropagation();
            onDelete();
          }}
          className="w-[26px] h-[26px] rounded-md flex items-center justify-center cursor-pointer transition-colors hover:bg-[var(--cfw-danger-soft)] hover:text-[var(--cfw-danger)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--cfw-accent)]"
          style={{ color: "var(--cfw-text-secondary)" }}
        >
          <Trash2 size={14} strokeWidth={1.85} />
        </button>
      </div>
    </div>
  );
};
