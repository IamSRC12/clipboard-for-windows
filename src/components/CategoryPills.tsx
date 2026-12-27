import { useEffect, useMemo, useRef, useState } from "react";
import { Plus, X } from "lucide-react";
import type { CategoryItem } from "../types";

export interface CategoryPillsProps {
  categories: CategoryItem[];
  selectedSlug: string;
  onSelect: (slug: string) => void;
  addMenuOpen: boolean;
  onAddMenuOpenChange: (open: boolean) => void;
  onCreateCategory: (name: string) => Promise<void> | void;
  onDeleteCategory: (slug: string) => Promise<void> | void;
}

export function CategoryPills({
  categories,
  selectedSlug,
  onSelect,
  addMenuOpen,
  onAddMenuOpenChange,
  onCreateCategory,
  onDeleteCategory,
}: CategoryPillsProps) {
  const [newName, setNewName] = useState("");
  const [submitting, setSubmitting] = useState(false);
  const scrollRef = useRef<HTMLDivElement>(null);
  const addContainerRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);

  // Render strictly from SQLite categories so deleted prebuilt categories never reappear.
  const pills = useMemo(() => {
    if (categories.length === 0) {
      return [{ slug: "all", name: "All", is_builtin: true }];
    }
    const sorted = [...categories].sort((a, b) => a.sort_order - b.sort_order || a.id - b.id);
    if (!sorted.some((c) => c.slug === "all")) {
      return [{ slug: "all", name: "All", is_builtin: true }, ...sorted];
    }
    return sorted;
  }, [categories]);

  useEffect(() => {
    if (!addMenuOpen) {
      setNewName("");
      return;
    }

    const frame = requestAnimationFrame(() => {
      inputRef.current?.focus();
    });

    const handlePointerDown = (event: MouseEvent) => {
      if (
        addContainerRef.current &&
        !addContainerRef.current.contains(event.target as Node)
      ) {
        onAddMenuOpenChange(false);
      }
    };

    document.addEventListener("mousedown", handlePointerDown);
    return () => {
      cancelAnimationFrame(frame);
      document.removeEventListener("mousedown", handlePointerDown);
    };
  }, [addMenuOpen, onAddMenuOpenChange]);

  const handleWheel = (event: React.WheelEvent<HTMLDivElement>) => {
    const el = scrollRef.current;
    if (!el || el.scrollWidth <= el.clientWidth) return;
    if (Math.abs(event.deltaY) > Math.abs(event.deltaX)) {
      el.scrollLeft += event.deltaY;
    }
  };

  const handleSubmit = async (event?: React.FormEvent) => {
    event?.preventDefault();
    const trimmed = newName.trim();
    if (!trimmed || submitting) return;
    setSubmitting(true);
    try {
      await onCreateCategory(trimmed);
      setNewName("");
      onAddMenuOpenChange(false);
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div className="relative flex items-center gap-1.5">
      <div
        ref={scrollRef}
        onWheel={handleWheel}
        role="tablist"
        aria-label="Filter clips by category"
        className="slim-scroll-x flex min-w-0 flex-1 items-center gap-1.5 overflow-x-auto pb-0.5"
      >
        {pills.map((pill) => {
          const isActive = selectedSlug === pill.slug;
          const canDelete = pill.slug !== "all";
          return (
            <div
              key={pill.slug}
              className={`group relative flex h-[26px] shrink-0 items-center rounded-full border transition-colors ${
                isActive
                  ? "border-[var(--cfw-pill-active-border)] bg-[var(--cfw-pill-active)] text-[var(--cfw-text-primary)]"
                  : "border-[var(--cfw-border)] bg-[var(--cfw-pill-bg)] text-[var(--cfw-text-secondary)] hover:bg-[var(--cfw-pill-hover)] hover:text-[var(--cfw-text-primary)]"
              }`}
            >
              <button
                type="button"
                role="tab"
                aria-selected={isActive}
                onClick={() => onSelect(pill.slug)}
                className={`flex h-full items-center rounded-full text-[12px] font-medium whitespace-nowrap ${
                  canDelete ? "pl-2.5 pr-1" : "px-2.5"
                }`}
              >
                {pill.name}
              </button>
              {canDelete && (
                <button
                  type="button"
                  aria-label={`Remove ${pill.name} category`}
                  title={`Delete ${pill.name}`}
                  onClick={(event) => {
                    event.stopPropagation();
                    void onDeleteCategory(pill.slug);
                  }}
                  className="mr-1 flex h-[16px] w-[16px] items-center justify-center rounded-full text-[var(--cfw-text-muted)] opacity-0 transition-opacity group-hover:opacity-100 group-focus-within:opacity-100 focus-visible:opacity-100 hover:bg-[var(--cfw-danger-soft)] hover:text-[var(--cfw-danger)]"
                >
                  <X size={10.5} strokeWidth={2.2} aria-hidden="true" />
                </button>
              )}
            </div>
          );
        })}
      </div>

      <div ref={addContainerRef} className="relative shrink-0 pb-0.5">
        <button
          type="button"
          onClick={() => onAddMenuOpenChange(!addMenuOpen)}
          aria-label="Add custom category"
          title="Add category"
          aria-expanded={addMenuOpen}
          className={`flex h-[26px] w-[26px] items-center justify-center rounded-full border transition-colors ${
            addMenuOpen
              ? "border-[var(--cfw-pill-active-border)] bg-[var(--cfw-pill-active)] text-[var(--cfw-text-primary)]"
              : "border-[var(--cfw-border)] bg-[var(--cfw-pill-bg)] text-[var(--cfw-text-secondary)] hover:bg-[var(--cfw-pill-hover)] hover:text-[var(--cfw-text-primary)]"
          }`}
        >
          <Plus size={14} strokeWidth={2} aria-hidden="true" />
        </button>

        {addMenuOpen && (
          <form
            onSubmit={(event) => void handleSubmit(event)}
            className="flyout-acrylic absolute right-0 top-[32px] z-50 flex w-[224px] items-center gap-1.5 rounded-[10px] p-2"
          >
            <input
              ref={inputRef}
              type="text"
              data-no-global-nav="true"
              value={newName}
              onChange={(event) => setNewName(event.target.value)}
              onKeyDown={(event) => {
                if (event.key === "Escape") {
                  event.preventDefault();
                  event.stopPropagation();
                  onAddMenuOpenChange(false);
                }
              }}
              maxLength={24}
              autoComplete="off"
              spellCheck={false}
              placeholder="New category"
              aria-label="New category name"
              className="h-[28px] min-w-0 flex-1 rounded-[7px] border border-[var(--cfw-border-strong)] bg-[var(--cfw-flyout-bg)] px-2 text-[12px] text-[var(--cfw-text-primary)] placeholder:text-[var(--cfw-text-muted)] focus:border-[var(--cfw-accent)] focus:outline-none"
            />
            <button
              type="submit"
              disabled={!newName.trim() || submitting}
              className="h-[28px] shrink-0 rounded-[7px] bg-[var(--cfw-accent)] px-2.5 text-[12px] font-medium text-white transition-opacity hover:opacity-90 disabled:opacity-45"
            >
              Add
            </button>
          </form>
        )}
      </div>
    </div>
  );
}
