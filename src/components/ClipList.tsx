import { useEffect, useRef } from "react";
import { Clipboard } from "lucide-react";
import type { ClipItem } from "../types";
import { ClipRow } from "./ClipRow";

export interface ClipListProps {
  items: ClipItem[];
  activeIndex: number;
  onSelectIndex: (index: number) => void;
  onPaste: (id: number) => void;
  onCopy: (id: number) => void;
  onTogglePin: (id: number) => void;
  onDelete: (id: number) => void;
  emptyMessage?: string;
}

export function ClipList({
  items,
  activeIndex,
  onSelectIndex,
  onPaste,
  onCopy,
  onTogglePin,
  onDelete,
  emptyMessage,
}: ClipListProps): JSX.Element {
  const listRef = useRef<HTMLDivElement | null>(null);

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
      {items.map((item, index) => (
        <div key={item.id} data-clip-index={index}>
          <ClipRow
            item={item}
            isActive={index === activeIndex}
            onSelect={() => onSelectIndex(index)}
            onPaste={() => onPaste(item.id)}
            onCopy={() => onCopy(item.id)}
            onTogglePin={() => onTogglePin(item.id)}
            onDelete={() => onDelete(item.id)}
          />
        </div>
      ))}
    </div>
  );
}
