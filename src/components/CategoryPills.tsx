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

interface PillDescriptor {
  slug: string;
  name: string;
  isBuiltin: boolean;
}

const DEFAULT_BUILTINS: PillDescriptor[] = [
  { slug: "all", name: "All", isBuiltin: true },
  { slug: "pinned", name: "Pinned", isBuiltin: true },
  { slug: "text", name: "Text", isBuiltin: true },
  { slug: "links", name: "Links", isBuiltin: true },
  { slug: "code", name: "Code", isBuiltin: true },
  { slug: "images", name: "Images", isBuiltin: true },
];

const BUILTIN_SLUGS = new Set(DEFAULT_BUILTINS.map((item) => item.slug));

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

  const pills = useMemo<PillDescriptor[]>(() => {
    const bySlug = new Map<string, PillDescriptor>();
    for (const item of DEFAULT_BUILTINS) {
      bySlug.set(item.slug, item);
    }

    const customs: PillDescriptor[] = [];
    for (const cat of categories) {
      const slug = cat.slug.toLowerCase();
      if (BUILTIN_SLUGS.has(slug)) {
        bySlug.set(slug, { slug, name: cat.name, isBuiltin: true });
      } else if (!cat.is_builtin) {
        customs.push({ slug: cat.slug, name: cat.name, isBuiltin: false });
      } else {
        bySlug.set(slug, { slug: cat.slug, name: cat.name, isBuiltin: true });
      }
    }

    const orderedBuiltins = DEFAULT_BUILTINS.map(
      (b) => bySlug.get(b.slug) ?? b,
    );
    const extraBuiltins = Array.from(bySlug.values()).filter(
      (item) => !BUILTIN_SLUGS.has(item.slug),
    );
    return [...orderedBuiltins, ...extraBuiltins, ...customs];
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
          return (
            <div
              key={pill.slug}
              className={`group relative flex h-[26px] shrink-0 items-center rounded-full border transition-colors ${
                isActive
                  ? "border-[var(--cfw-pill-active-border)] bg-[var(--cfw-pill-active)] text-[var(--cfw-text-primary)]"
                  : "border-[var(--cfw-border)] bg-[rgba(255,255,255,0.38)] text-[var(--cfw-text-secondary)] hover:bg-[rgba(255,255,255,0.72)] hover:text-[var(--cfw-text-primary)]"
              }`}
            >
              <button
                type="button"
                role="tab"
                aria-selected={isActive}
                onClick={() => onSelect(pill.slug)}
                className={`flex h-full items-center rounded-full text-[12px] font-medium whitespace-nowrap ${
                  pill.isBuiltin ? "px-2.5" : "pl-2.5 pr-1"
                }`}
              >
                {pill.name}
              </button>
              {!pill.isBuiltin && (
                <button
                  type="button"
                  aria-label={`Remove ${pill.name} category`}
                  title={`Remove ${pill.name}`}
                  onClick={(event) => {
                    event.stopPropagation();
                    void onDeleteCategory(pill.slug);
                  }}
                  className="mr-1 flex h-[16px] w-[16px] items-center justify-center rounded-full text-[var(--cfw-text-muted)] opacity-0 transition-opacity group-hover:opacity-100 group-focus-within:opacity-100 focus-visible:opacity-100 hover:bg-[rgba(15,23,42,0.1)] hover:text-[var(--cfw-danger)]"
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
              : "border-[var(--cfw-border)] bg-[rgba(255,255,255,0.44)] text-[var(--cfw-text-secondary)] hover:bg-[rgba(255,255,255,0.78)] hover:text-[var(--cfw-text-primary)]"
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
              className="h-[28px] min-w-0 flex-1 rounded-[7px] border border-[var(--cfw-border-strong)] bg-[rgba(255,255,255,0.82)] px-2 text-[12px] text-[var(--cfw-text-primary)] placeholder:text-[var(--cfw-text-muted)] focus:border-[rgba(37,99,235,0.5)] focus:outline-none"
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
