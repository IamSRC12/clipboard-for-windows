import React, { useEffect, useRef, useState } from "react";
import { Pencil, Pin, X } from "lucide-react";
import type { ClipItem } from "../types";

export interface PinnedStripProps {
  items: ClipItem[];
  onPaste: (id: number) => void;
  onUnpin: (id: number) => void;
  onEditLabel?: (id: number, label: string | null) => void;
}

function collapseWhitespace(value: string): string {
  return value.replace(/\s+/g, " ").trim();
}

function formatSourceName(sourceApp: string | null): string | null {
  if (!sourceApp) return null;
  const base = sourceApp.replace(/^.*[\\/]/, "").replace(/\.exe$/i, "").trim();
  if (!base) return null;
  const lower = base.toLowerCase();
  if (lower === "code") return "VS Code";
  if (lower === "cursor") return "Cursor";
  if (lower === "msedge") return "Edge";
  if (lower === "chrome") return "Chrome";
  if (lower === "firefox") return "Firefox";
  if (lower === "brave") return "Brave";
  if (lower === "snippingtool" || lower === "screenclippinghost") return "Snipping Tool";
  if (lower === "windowsterminal" || lower === "wt") return "Terminal";
  if (lower === "pwsh" || lower === "powershell") return "PowerShell";
  if (lower === "cmd") return "Command Prompt";
  return base.charAt(0).toUpperCase() + base.slice(1);
}

function derivePinTitle(item: ClipItem): string {
  if (item.kind === "image") {
    const title = item.source_title ? collapseWhitespace(item.source_title) : "";
    if (title) return title;
    return formatSourceName(item.source_app) || "Screenshot";
  }

  if (item.kind === "link") {
    const raw = item.content_text.trim();
    try {
      const parsed = new URL(raw);
      return parsed.hostname.replace(/^www\./i, "") || raw;
    } catch {
      return collapseWhitespace(item.preview_text || raw) || "Link";
    }
  }

  const lines = (item.content_text || item.preview_text)
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter(Boolean);

  if (lines.length > 0) {
    return lines[0];
  }

  return item.kind === "code" ? "Snippet" : "Clip";
}

function derivePinSubtitle(item: ClipItem): string {
  if (item.kind === "image") {
    if (item.image_width && item.image_height) {
      return `${item.image_width}×${item.image_height} PNG`;
    }
    return "Image PNG";
  }

  if (item.kind === "link") {
    const stripped = item.content_text
      .trim()
      .replace(/^https?:\/\//i, "")
      .replace(/^www\./i, "")
      .replace(/\/$/, "");
    return stripped || item.preview_text || "Link";
  }

  const lines = (item.content_text || "")
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter(Boolean);

  if (lines.length > 1) {
    return lines[1];
  }

  const fallback = collapseWhitespace(item.preview_text || item.content_text);
  const title = item.pin_label?.trim() || derivePinTitle(item);
  if (fallback && fallback !== title) {
    return fallback;
  }

  return formatSourceName(item.source_app) || (item.kind === "code" ? "Code snippet" : "Pinned clip");
}

export function PinnedStrip({
  items,
  onPaste,
  onUnpin,
  onEditLabel,
}: PinnedStripProps): JSX.Element | null {
  const scrollRef = useRef<HTMLDivElement | null>(null);
  const editInputRef = useRef<HTMLInputElement | null>(null);
  const cancelEditRef = useRef(false);
  const [editingId, setEditingId] = useState<number | null>(null);
  const [draftLabel, setDraftLabel] = useState("");

  useEffect(() => {
    const el = scrollRef.current;
    if (!el) return;

    const handleWheel = (event: WheelEvent) => {
      if (el.scrollWidth <= el.clientWidth) return;
      if (Math.abs(event.deltaY) > Math.abs(event.deltaX) && !event.shiftKey) {
        event.preventDefault();
        el.scrollLeft += event.deltaY;
      }
    };

    el.addEventListener("wheel", handleWheel, { passive: false });
    return () => el.removeEventListener("wheel", handleWheel);
  }, [items.length]);

  useEffect(() => {
    if (editingId !== null) {
      const input = editInputRef.current;
      if (input) {
        input.focus();
        input.select();
      }
    }
  }, [editingId]);

  useEffect(() => {
    if (editingId !== null && !items.some((item) => item.id === editingId)) {
      setEditingId(null);
    }
  }, [items, editingId]);

  if (items.length === 0) {
    return null;
  }

  const startEdit = (item: ClipItem) => {
    cancelEditRef.current = false;
    setDraftLabel(item.pin_label ?? derivePinTitle(item));
    setEditingId(item.id);
  };

  const commitEdit = (id: number) => {
    if (cancelEditRef.current) {
      cancelEditRef.current = false;
      return;
    }
    const trimmed = draftLabel.trim();
    setEditingId(null);
    onEditLabel?.(id, trimmed.length > 0 ? trimmed : null);
  };

  const cancelEdit = () => {
    cancelEditRef.current = true;
    setEditingId(null);
  };

  const handleCardKeyDown = (event: React.KeyboardEvent<HTMLDivElement>, id: number) => {
    if (event.target !== event.currentTarget) return;
    if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      onPaste(id);
    }
  };

  return (
    <div
      ref={scrollRef}
      role="region"
      aria-label="Pinned clips"
      className="slim-scroll-x flex items-center gap-2 overflow-x-auto overflow-y-hidden pb-1"
    >
      {items.map((item) => {
        const isEditing = editingId === item.id;
        const title = item.pin_label?.trim() || derivePinTitle(item);
        const subtitle = derivePinSubtitle(item);

        return (
          <div
            key={item.id}
            role="button"
            tabIndex={0}
            onClick={() => {
              if (!isEditing) onPaste(item.id);
            }}
            onKeyDown={(e) => handleCardKeyDown(e, item.id)}
            title={item.kind === "image" ? subtitle : item.content_text}
            className="group relative flex flex-col justify-center min-w-[138px] max-w-[170px] h-[52px] shrink-0 px-2.5 py-1.5 rounded-[9px] border text-left cursor-pointer select-none transition-colors duration-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--cfw-accent)]"
            style={{
              background: "var(--cfw-surface)",
              borderColor: "var(--cfw-border)",
            }}
            onMouseEnter={(e) => {
              e.currentTarget.style.background = "var(--cfw-surface-hover)";
              e.currentTarget.style.borderColor = "var(--cfw-border-strong)";
            }}
            onMouseLeave={(e) => {
              e.currentTarget.style.background = "var(--cfw-surface)";
              e.currentTarget.style.borderColor = "var(--cfw-border)";
            }}
          >
            {isEditing ? (
              <div
                className="flex flex-col gap-0.5 w-full"
                onClick={(e) => e.stopPropagation()}
              >
                <div className="flex items-center gap-1">
                  <Pin
                    size={11}
                    strokeWidth={2}
                    className="shrink-0"
                    style={{ color: "var(--cfw-accent)", fill: "var(--cfw-accent)" }}
                  />
                  <input
                    ref={editInputRef}
                    data-no-global-nav="true"
                    type="text"
                    value={draftLabel}
                    maxLength={60}
                    aria-label="Pin label"
                    onChange={(e) => setDraftLabel(e.target.value)}
                    onClick={(e) => e.stopPropagation()}
                    onBlur={() => commitEdit(item.id)}
                    onKeyDown={(e) => {
                      e.stopPropagation();
                      e.nativeEvent.stopPropagation();
                      if (e.key === "Enter") {
                        e.preventDefault();
                        commitEdit(item.id);
                      } else if (e.key === "Escape") {
                        e.preventDefault();
                        cancelEdit();
                      }
                    }}
                    className="w-full min-w-0 h-[20px] px-1 text-[11.5px] font-semibold rounded bg-white/85 border outline-none focus:ring-1 focus:ring-[var(--cfw-accent)]"
                    style={{
                      color: "var(--cfw-text-primary)",
                      borderColor: "var(--cfw-border-strong)",
                    }}
                  />
                </div>
                <span
                  className="text-[10.5px] leading-[1.2] truncate"
                  style={{ color: "var(--cfw-text-muted)" }}
                >
                  Enter to save · Esc
                </span>
              </div>
            ) : (
              <>
                <div className="flex items-center gap-1.5 min-w-0 pr-0.5">
                  <Pin
                    size={12}
                    strokeWidth={2}
                    className="shrink-0 -rotate-45"
                    style={{ color: "var(--cfw-accent)", fill: "var(--cfw-accent)" }}
                    aria-hidden="true"
                  />
                  <span
                    className="text-[12px] font-semibold leading-[1.25] truncate"
                    style={{ color: "var(--cfw-text-primary)" }}
                  >
                    {title}
                  </span>
                </div>
                <span
                  className="mt-0.5 text-[11px] leading-[1.25] truncate"
                  style={{ color: "var(--cfw-text-secondary)" }}
                >
                  {subtitle}
                </span>

                <div
                  className="absolute top-1 right-1 flex items-center gap-0.5 rounded-[5px] p-[1px] opacity-0 group-hover:opacity-100 group-focus-within:opacity-100 transition-opacity duration-100"
                  style={{
                    background: "rgba(255, 255, 255, 0.88)",
                    boxShadow: "0 1px 2px rgba(15, 23, 42, 0.08)",
                  }}
                  onClick={(e) => e.stopPropagation()}
                >
                  {onEditLabel && (
                    <button
                      type="button"
                      aria-label="Edit pin label"
                      title="Edit label"
                      onClick={(e) => {
                        e.stopPropagation();
                        startEdit(item);
                      }}
                      className="w-[18px] h-[18px] rounded-[4px] flex items-center justify-center cursor-pointer transition-colors hover:bg-slate-900/10 focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-[var(--cfw-accent)]"
                      style={{ color: "var(--cfw-text-secondary)" }}
                    >
                      <Pencil size={10} strokeWidth={2} />
                    </button>
                  )}
                  <button
                    type="button"
                    aria-label="Unpin clip"
                    title="Unpin"
                    onClick={(e) => {
                      e.stopPropagation();
                      onUnpin(item.id);
                    }}
                    className="w-[18px] h-[18px] rounded-[4px] flex items-center justify-center cursor-pointer transition-colors hover:bg-red-500/10 hover:text-[#DC2626] focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-[var(--cfw-accent)]"
                    style={{ color: "var(--cfw-text-secondary)" }}
                  >
                    <X size={11} strokeWidth={2.2} />
                  </button>
                </div>
              </>
            )}
          </div>
        );
      })}
    </div>
  );
}
