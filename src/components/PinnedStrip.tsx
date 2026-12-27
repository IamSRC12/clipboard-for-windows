import React, { useEffect, useRef, useState } from "react";
import { Pencil, Pin, X } from "lucide-react";
import type { ClipItem } from "../types";

export interface PinnedStripProps {
  items: ClipItem[];
  imageHoverDelayMs?: number;
  onImageHoverPreview?: (item: ClipItem) => void;
  onImageHoverCancel?: () => void;
  onPaste: (id: number) => void;
  onUnpin: (id: number) => void;
  onEditLabel?: (id: number, label: string | null) => void;
  onReorder?: (orderedIds: number[]) => void;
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
  imageHoverDelayMs = 5000,
  onImageHoverPreview,
  onImageHoverCancel,
  onPaste,
  onUnpin,
  onEditLabel,
  onReorder,
}: PinnedStripProps): JSX.Element | null {
  const scrollRef = useRef<HTMLDivElement | null>(null);
  const editInputRef = useRef<HTMLInputElement | null>(null);
  const cancelEditRef = useRef(false);
  const hoverTimerRef = useRef<number | null>(null);
  const [editingId, setEditingId] = useState<number | null>(null);
  const [draftLabel, setDraftLabel] = useState("");
  const [draggingId, setDraggingId] = useState<number | null>(null);
  const [overId, setOverId] = useState<number | null>(null);
  const dragRef = useRef<{
    id: number;
    startX: number;
    startY: number;
    moved: boolean;
    overId: number | null;
  } | null>(null);
  const suppressClickRef = useRef(false);
  const itemsRef = useRef(items);
  itemsRef.current = items;
  const onReorderRef = useRef(onReorder);
  onReorderRef.current = onReorder;

  const clearHoverTimer = () => {
    if (hoverTimerRef.current !== null) {
      window.clearTimeout(hoverTimerRef.current);
      hoverTimerRef.current = null;
    }
  };

  useEffect(() => clearHoverTimer, []);

  useEffect(() => {
    const handleMove = (e: PointerEvent) => {
      const drag = dragRef.current;
      if (!drag) return;
      if (!drag.moved) {
        if (Math.hypot(e.clientX - drag.startX, e.clientY - drag.startY) < 6) {
          return;
        }
        clearHoverTimer();
        drag.moved = true;
        setDraggingId(drag.id);
      }
      const el = document.elementFromPoint(e.clientX, e.clientY);
      const card = el?.closest<HTMLElement>("[data-pin-card-id]");
      const targetId = card ? Number(card.dataset.pinCardId) : null;
      if (targetId && Number.isFinite(targetId) && targetId !== drag.overId) {
        drag.overId = targetId;
        setOverId(targetId);
      }
    };

    const handleUp = () => {
      const drag = dragRef.current;
      dragRef.current = null;
      if (!drag) return;
      setDraggingId(null);
      setOverId(null);
      if (drag.moved) {
        suppressClickRef.current = true;
        window.setTimeout(() => {
          suppressClickRef.current = false;
        }, 80);
        if (drag.overId !== null && drag.overId !== drag.id && onReorderRef.current) {
          const list = itemsRef.current.map((it) => it.id);
          const fromIdx = list.indexOf(drag.id);
          const toIdx = list.indexOf(drag.overId);
          if (fromIdx !== -1 && toIdx !== -1 && fromIdx !== toIdx) {
            const [moved] = list.splice(fromIdx, 1);
            list.splice(toIdx, 0, moved);
            onReorderRef.current(list);
          }
        }
      }
    };

    window.addEventListener("pointermove", handleMove);
    window.addEventListener("pointerup", handleUp);
    window.addEventListener("pointercancel", handleUp);
    return () => {
      window.removeEventListener("pointermove", handleMove);
      window.removeEventListener("pointerup", handleUp);
      window.removeEventListener("pointercancel", handleUp);
    };
  }, []);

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
    clearHoverTimer();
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
        const isDragging = draggingId === item.id;
        const isOver = overId === item.id && draggingId !== null && draggingId !== item.id;
        const title = item.pin_label?.trim() || derivePinTitle(item);
        const subtitle = derivePinSubtitle(item);

        return (
          <div
            key={item.id}
            data-pin-card-id={item.id}
            role="button"
            tabIndex={0}
            onPointerDown={(e) => {
              if (e.button !== 0 || isEditing || !onReorder) return;
              const target = e.target as HTMLElement | null;
              if (target?.closest("button, input")) return;
              dragRef.current = {
                id: item.id,
                startX: e.clientX,
                startY: e.clientY,
                moved: false,
                overId: item.id,
              };
            }}
            onMouseEnter={() => {
              if (item.kind !== "image" || !onImageHoverPreview || imageHoverDelayMs <= 0) return;
              clearHoverTimer();
              hoverTimerRef.current = window.setTimeout(() => {
                hoverTimerRef.current = null;
                onImageHoverPreview(item);
              }, imageHoverDelayMs);
            }}
            onMouseLeave={() => {
              clearHoverTimer();
              onImageHoverCancel?.();
            }}
            onClick={() => {
              clearHoverTimer();
              if (suppressClickRef.current) return;
              if (!isEditing) onPaste(item.id);
            }}
            onKeyDown={(e) => handleCardKeyDown(e, item.id)}
            title={item.kind === "image" ? `${subtitle} (hover ${Math.round(imageHoverDelayMs / 1000)}s to preview)` : item.content_text}
            className={`group relative flex flex-col justify-center min-w-[138px] max-w-[170px] h-[52px] shrink-0 px-2.5 py-1.5 rounded-[9px] border text-left select-none transition-all duration-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--cfw-accent)] ${
              isOver ? "pin-card-over ring-2 ring-[var(--cfw-accent)]" : "pin-card"
            } ${
              isDragging
                ? "opacity-55 scale-[0.97] cursor-grabbing"
                : onReorder
                  ? "cursor-grab active:cursor-grabbing"
                  : "cursor-pointer"
            }`}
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
                    className="w-full min-w-0 h-[20px] px-1 text-[11.5px] font-semibold rounded bg-[var(--cfw-flyout-bg)] border outline-none focus:ring-1 focus:ring-[var(--cfw-accent)]"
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
                  className="absolute top-1 right-1 flex items-center gap-0.5 rounded-[5px] border border-[var(--cfw-border)] bg-[var(--cfw-flyout-bg)] p-[1px] opacity-0 group-hover:opacity-100 group-focus-within:opacity-100 transition-opacity duration-100"
                  onClick={(e) => e.stopPropagation()}
                  onMouseEnter={clearHoverTimer}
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
                      className="w-[18px] h-[18px] rounded-[4px] flex items-center justify-center cursor-pointer transition-colors hover:bg-[var(--cfw-surface-hover)] focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-[var(--cfw-accent)]"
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
                    className="w-[18px] h-[18px] rounded-[4px] flex items-center justify-center cursor-pointer transition-colors hover:bg-[var(--cfw-danger-soft)] hover:text-[var(--cfw-danger)] focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-[var(--cfw-accent)]"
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
