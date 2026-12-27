import { useEffect, useMemo, useRef, useState } from "react";
import { Clipboard } from "lucide-react";
import type { CategoryItem, ClipItem } from "../types";
import { ClipRow } from "./ClipRow";

export interface ClipListProps {
  items: ClipItem[];
  assignableCategories: CategoryItem[];
  nowTick: number;
  imageHoverDelayMs?: number;
  onImageHoverPreview?: (item: ClipItem) => void;
  onImageHoverCancel?: () => void;
  allowReorder?: boolean;
  onReorder?: (orderedIds: number[]) => void;
  activeIndex: number;
  onSelectIndex: (index: number) => void;
  onPaste: (id: number) => void;
  onCopy: (id: number) => void;
  onTogglePin: (id: number) => void;
  onSetCategory: (id: number, categorySlug: string) => void;
  onDelete: (id: number) => void;
  emptyMessage?: string;
}

export function ClipList({
  items,
  assignableCategories,
  nowTick,
  imageHoverDelayMs,
  onImageHoverPreview,
  onImageHoverCancel,
  allowReorder = false,
  onReorder,
  activeIndex,
  onSelectIndex,
  onPaste,
  onCopy,
  onTogglePin,
  onSetCategory,
  onDelete,
  emptyMessage,
}: ClipListProps): JSX.Element {
  const listRef = useRef<HTMLDivElement | null>(null);
  const [draggingId, setDraggingId] = useState<number | null>(null);
  const [dropTarget, setDropTarget] = useState<{
    id: number;
    position: "before" | "after";
  } | null>(null);

  const dragRef = useRef<{
    id: number;
    startX: number;
    startY: number;
    moved: boolean;
    overId: number | null;
    position: "before" | "after";
  } | null>(null);

  const suppressClickRef = useRef(false);
  const itemsRef = useRef(items);
  itemsRef.current = items;
  const onReorderRef = useRef(onReorder);
  onReorderRef.current = onReorder;

  const pinnedIds = useMemo(
    () => items.filter((it) => it.is_pinned).map((it) => it.id),
    [items],
  );

  const movePinnedByDelta = (id: number, delta: -1 | 1) => {
    if (!onReorder) return;
    const list = [...pinnedIds];
    const idx = list.indexOf(id);
    const targetIdx = idx + delta;
    if (idx === -1 || targetIdx < 0 || targetIdx >= list.length) return;
    const [moved] = list.splice(idx, 1);
    list.splice(targetIdx, 0, moved);
    onReorder(list);
  };

  useEffect(() => {
    if (!allowReorder) return;

    const handleMove = (e: PointerEvent) => {
      const drag = dragRef.current;
      if (!drag) return;
      if (!drag.moved) {
        if (Math.hypot(e.clientX - drag.startX, e.clientY - drag.startY) < 5) {
          return;
        }
        drag.moved = true;
        setDraggingId(drag.id);
      }

      // Smooth edge auto-scroll when dragging near top or bottom of scroll container
      const scrollParent = listRef.current?.closest("main");
      if (scrollParent) {
        const rect = scrollParent.getBoundingClientRect();
        const edge = 36;
        if (e.clientY < rect.top + edge) {
          scrollParent.scrollTop -= 10;
        } else if (e.clientY > rect.bottom - edge) {
          scrollParent.scrollTop += 10;
        }
      }

      const el = document.elementFromPoint(e.clientX, e.clientY);
      const row = el?.closest<HTMLElement>("[data-clip-row-id][data-clip-pinned='true']");
      if (!row) return;
      const targetId = Number(row.dataset.clipRowId);
      if (!Number.isFinite(targetId)) return;

      const box = row.getBoundingClientRect();
      const position: "before" | "after" =
        e.clientY < box.top + box.height / 2 ? "before" : "after";

      if (targetId !== drag.overId || position !== drag.position) {
        drag.overId = targetId;
        drag.position = position;
        setDropTarget(targetId === drag.id ? null : { id: targetId, position });
      }
    };

    const handleUp = () => {
      const drag = dragRef.current;
      dragRef.current = null;
      if (!drag) return;
      setDraggingId(null);
      setDropTarget(null);
      if (drag.moved) {
        suppressClickRef.current = true;
        window.setTimeout(() => {
          suppressClickRef.current = false;
        }, 80);
        if (drag.overId !== null && drag.overId !== drag.id && onReorderRef.current) {
          const pinnedList = itemsRef.current
            .filter((it) => it.is_pinned)
            .map((it) => it.id);
          const fromIdx = pinnedList.indexOf(drag.id);
          if (fromIdx !== -1) {
            const [moved] = pinnedList.splice(fromIdx, 1);
            const targetIdx = pinnedList.indexOf(drag.overId);
            if (targetIdx !== -1) {
              const insertAt = drag.position === "after" ? targetIdx + 1 : targetIdx;
              pinnedList.splice(insertAt, 0, moved);
              onReorderRef.current(pinnedList);
            }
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
  }, [allowReorder]);

  useEffect(() => {
    if (activeIndex < 0 || activeIndex >= items.length) return;
    const container = listRef.current;
    if (!container) return;
    const row = container.querySelector<HTMLElement>(`[data-clip-index="${activeIndex}"]`);
    if (row) {
      row.scrollIntoView({ block: "nearest" });
    }
  }, [activeIndex, items.length]);

  if (items.length === 0) {
    return (
      <div
        className="flex flex-col items-center justify-center gap-2 py-10 px-4 text-center select-none"
        style={{ color: "var(--cfw-text-muted)" }}
      >
        <Clipboard size={22} strokeWidth={1.6} aria-hidden="true" />
        <span className="text-[12.5px] font-medium">
          {emptyMessage || "No clips yet"}
        </span>
      </div>
    );
  }

  return (
    <div
      ref={listRef}
      role="listbox"
      aria-label="Clipboard history"
      className="slim-scroll flex flex-col gap-1.5"
    >
      {items.map((item, index) => {
        const isDraggable = allowReorder && item.is_pinned && pinnedIds.length > 1;
        const pinIdx = item.is_pinned ? pinnedIds.indexOf(item.id) : -1;
        const isDragging = draggingId === item.id;
        const showBefore = dropTarget?.id === item.id && dropTarget.position === "before";
        const showAfter = dropTarget?.id === item.id && dropTarget.position === "after";

        return (
          <div
            key={item.id}
            data-clip-index={index}
            data-clip-row-id={item.id}
            data-clip-pinned={item.is_pinned ? "true" : "false"}
            className={`relative rounded-[10px] transition-all duration-100 ${
              isDragging ? "opacity-55 scale-[0.99]" : ""
            }`}
            onPointerDown={(e) => {
              if (!isDraggable || e.button !== 0) return;
              const target = e.target as HTMLElement | null;
              if (target?.closest("button, input, [role='menu']")) return;
              dragRef.current = {
                id: item.id,
                startX: e.clientX,
                startY: e.clientY,
                moved: false,
                overId: item.id,
                position: "before",
              };
            }}
          >
            {showBefore && (
              <div className="pointer-events-none absolute -top-[4px] left-2 right-2 z-30 h-[2.5px] rounded-full bg-[var(--cfw-accent)]" />
            )}
            <ClipRow
              item={item}
              isActive={index === activeIndex}
              assignableCategories={assignableCategories}
              nowTick={nowTick}
              imageHoverDelayMs={imageHoverDelayMs}
              onImageHoverPreview={onImageHoverPreview}
              onImageHoverCancel={onImageHoverCancel}
              showDragHandle={isDraggable}
              canMoveUp={isDraggable && pinIdx > 0}
              canMoveDown={isDraggable && pinIdx !== -1 && pinIdx < pinnedIds.length - 1}
              onMoveUp={() => movePinnedByDelta(item.id, -1)}
              onMoveDown={() => movePinnedByDelta(item.id, 1)}
              onSelect={() => onSelectIndex(index)}
              onPaste={() => {
                if (suppressClickRef.current) return;
                onPaste(item.id);
              }}
              onCopy={() => onCopy(item.id)}
              onTogglePin={() => onTogglePin(item.id)}
              onSetCategory={(slug) => onSetCategory(item.id, slug)}
              onDelete={() => onDelete(item.id)}
            />
            {showAfter && (
              <div className="pointer-events-none absolute -bottom-[4px] left-2 right-2 z-30 h-[2.5px] rounded-full bg-[var(--cfw-accent)]" />
            )}
          </div>
        );
      })}
    </div>
  );
}
