import { useEffect, useRef, useState } from "react";
import { Clipboard } from "lucide-react";
import type { CategoryItem, ClipItem } from "../types";
import { ClipRow } from "./ClipRow";

export interface ClipListProps {
  items: ClipItem[];
  customCategories: CategoryItem[];
  nowTick: number;
  imageHoverDelayMs?: number;
  onImageHoverPreview?: (item: ClipItem) => void;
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
  customCategories,
  nowTick,
  imageHoverDelayMs,
  onImageHoverPreview,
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
      const el = document.elementFromPoint(e.clientX, e.clientY);
      const row = el?.closest<HTMLElement>("[data-clip-row-id]");
      const targetId = row ? Number(row.dataset.clipRowId) : null;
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
        const isDragging = draggingId === item.id;
        const isOver =
          overId === item.id && draggingId !== null && draggingId !== item.id;
        return (
          <div
            key={item.id}
            data-clip-index={index}
            data-clip-row-id={item.id}
            className={`relative rounded-[10px] transition-all duration-100 ${
              isDragging ? "opacity-55 scale-[0.99]" : ""
            } ${isOver ? "ring-2 ring-[var(--cfw-accent)]" : ""}`}
            onPointerDown={(e) => {
              if (!allowReorder || e.button !== 0) return;
              const target = e.target as HTMLElement | null;
              if (target?.closest("button, input, [role='menu']")) return;
              dragRef.current = {
                id: item.id,
                startX: e.clientX,
                startY: e.clientY,
                moved: false,
                overId: item.id,
              };
            }}
          >
            <ClipRow
              item={item}
              isActive={index === activeIndex}
              customCategories={customCategories}
              nowTick={nowTick}
              imageHoverDelayMs={imageHoverDelayMs}
              onImageHoverPreview={onImageHoverPreview}
              showDragHandle={allowReorder && item.is_pinned}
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
          </div>
        );
      })}
    </div>
  );
}
