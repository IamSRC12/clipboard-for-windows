import { useCallback, useEffect, useRef, useState } from "react";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import {
  copyClip,
  createCategory,
  deleteAll,
  deleteCategory,
  deleteClip,
  deleteUnpinned,
  getStateSnapshot,
  hideWindow,
  pasteClip,
  togglePin,
  updatePinLabel,
} from "./api";
import { CategoryPills } from "./components/CategoryPills";
import { ClipList } from "./components/ClipList";
import { PinnedStrip } from "./components/PinnedStrip";
import { SearchBar } from "./components/SearchBar";
import { TitleBar } from "./components/TitleBar";
import { useKeyboardNav } from "./hooks/useKeyboardNav";
import type { CategoryItem, ClipItem } from "./types";

interface ToastState {
  id: number;
  message: string;
  tone: "neutral" | "error";
}

function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

function getErrorMessage(error: unknown): string {
  if (error instanceof Error && error.message) return error.message;
  if (typeof error === "string" && error.trim()) return error;
  return "Action failed";
}

export default function App() {
  const [clips, setClips] = useState<ClipItem[]>([]);
  const [pinned, setPinned] = useState<ClipItem[]>([]);
  const [categories, setCategories] = useState<CategoryItem[]>([]);
  const [search, setSearch] = useState("");
  const [selectedCategory, setSelectedCategory] = useState("all");
  const [activeIndex, setActiveIndex] = useState(0);
  const [clearMenuOpen, setClearMenuOpen] = useState(false);
  const [addMenuOpen, setAddMenuOpen] = useState(false);
  const [toast, setToast] = useState<ToastState | null>(null);

  const searchInputRef = useRef<HTMLInputElement>(null);
  const ignoreBlurUntilRef = useRef<number>(0);
  const toastTimerRef = useRef<number | null>(null);
  const requestIdRef = useRef<number>(0);
  const queryRef = useRef({ search: "", category: "all" });
  const menuOpenRef = useRef(false);

  queryRef.current = { search, category: selectedCategory };
  menuOpenRef.current = clearMenuOpen || addMenuOpen;

  const extendBlurGuard = useCallback((ms = 250) => {
    ignoreBlurUntilRef.current = Math.max(
      ignoreBlurUntilRef.current,
      Date.now() + ms,
    );
  }, []);

  const showToast = useCallback(
    (message: string, tone: "neutral" | "error" = "neutral") => {
      if (toastTimerRef.current !== null) {
        window.clearTimeout(toastTimerRef.current);
      }
      setToast({ id: Date.now(), message, tone });
      toastTimerRef.current = window.setTimeout(() => {
        setToast(null);
        toastTimerRef.current = null;
      }, 2000);
    },
    [],
  );

  useEffect(() => {
    return () => {
      if (toastTimerRef.current !== null) {
        window.clearTimeout(toastTimerRef.current);
      }
    };
  }, []);

  const refreshSnapshot = useCallback(
    async (overrideSearch?: string, overrideCategory?: string) => {
      if (!isTauriRuntime()) return;
      const reqId = ++requestIdRef.current;
      const rawSearch = overrideSearch ?? queryRef.current.search;
      const rawCategory = overrideCategory ?? queryRef.current.category;
      const trimmed = rawSearch.trim();
      try {
        const snapshot = await getStateSnapshot({
          search: trimmed.length > 0 ? trimmed : null,
          category: rawCategory === "all" ? null : rawCategory,
        });
        if (reqId !== requestIdRef.current) return;
        setClips(snapshot.clips);
        setPinned(snapshot.pinned);
        setCategories(snapshot.categories);
        setActiveIndex((prev) => {
          if (snapshot.clips.length === 0) return 0;
          return Math.min(prev, snapshot.clips.length - 1);
        });
      } catch (error) {
        if (reqId !== requestIdRef.current) return;
        showToast(getErrorMessage(error), "error");
      }
    },
    [showToast],
  );

  // Initial load + query change sync (debounced for typing)
  useEffect(() => {
    if (!isTauriRuntime()) return;
    const delay = search.length > 0 ? 85 : 0;
    const timer = window.setTimeout(() => {
      void refreshSnapshot(search, selectedCategory);
    }, delay);
    return () => window.clearTimeout(timer);
  }, [search, selectedCategory, refreshSnapshot]);

  // Tauri window & clipboard events
  useEffect(() => {
    if (!isTauriRuntime()) return;
    const unlisteners: UnlistenFn[] = [];
    let cancelled = false;

    const register = async () => {
      const u1 = await listen("clipboard-updated", () => {
        void refreshSnapshot();
      });
      if (cancelled) {
        u1();
        return;
      }
      unlisteners.push(u1);

      const u2 = await listen("popup-shown", () => {
        extendBlurGuard(250);
        setClearMenuOpen(false);
        setAddMenuOpen(false);
        setActiveIndex(0);
        void refreshSnapshot();
        requestAnimationFrame(() => {
          searchInputRef.current?.focus({ preventScroll: true });
        });
      });
      if (cancelled) {
        u2();
        return;
      }
      unlisteners.push(u2);

      const u3 = await listen("popup-hidden", () => {
        setClearMenuOpen(false);
        setAddMenuOpen(false);
      });
      if (cancelled) {
        u3();
        return;
      }
      unlisteners.push(u3);
    };

    void register().catch((error) => {
      showToast(getErrorMessage(error), "error");
    });

    return () => {
      cancelled = true;
      for (const unlisten of unlisteners) {
        unlisten();
      }
    };
  }, [extendBlurGuard, refreshSnapshot, showToast]);

  // Hide popup on true focus loss (guarded during internal popovers/focus switches)
  useEffect(() => {
    if (!isTauriRuntime()) return;
    const handleBlur = () => {
      if (Date.now() < ignoreBlurUntilRef.current) return;
      if (document.visibilityState !== "visible") return;
      if (menuOpenRef.current) return;
      void hideWindow().catch(() => {
        // Ignore hide failures when window is already hidden
      });
    };

    window.addEventListener("blur", handleBlur);
    return () => window.removeEventListener("blur", handleBlur);
  }, []);

  const handleClose = useCallback(() => {
    setClearMenuOpen(false);
    setAddMenuOpen(false);
    if (!isTauriRuntime()) return;
    void hideWindow().catch((error) => {
      showToast(getErrorMessage(error), "error");
    });
  }, [showToast]);

  const handleClearMenuOpenChange = useCallback(
    (open: boolean) => {
      extendBlurGuard(250);
      if (open) setAddMenuOpen(false);
      setClearMenuOpen(open);
    },
    [extendBlurGuard],
  );

  const handleAddMenuOpenChange = useCallback(
    (open: boolean) => {
      extendBlurGuard(250);
      if (open) setClearMenuOpen(false);
      setAddMenuOpen(open);
    },
    [extendBlurGuard],
  );

  const handleSelectCategory = useCallback((slug: string) => {
    setSelectedCategory(slug);
    setActiveIndex(0);
  }, []);

  const handlePaste = useCallback(
    (id: number) => {
      if (!isTauriRuntime()) return;
      void pasteClip(id).catch((error) => {
        showToast(getErrorMessage(error), "error");
      });
    },
    [showToast],
  );

  const handleCopy = useCallback(
    (id: number) => {
      if (!isTauriRuntime()) {
        showToast("Copied");
        return;
      }
      void copyClip(id)
        .then(() => showToast("Copied"))
        .catch((error) => showToast(getErrorMessage(error), "error"));
    },
    [showToast],
  );

  const handleTogglePin = useCallback(
    (id: number) => {
      if (!isTauriRuntime()) return;
      void togglePin(id)
        .then(() => refreshSnapshot())
        .catch((error) => showToast(getErrorMessage(error), "error"));
    },
    [refreshSnapshot, showToast],
  );

  const handleEditPinLabel = useCallback(
    (id: number, label: string | null) => {
      if (!isTauriRuntime()) return;
      extendBlurGuard(250);
      void updatePinLabel(id, label)
        .then(() => refreshSnapshot())
        .catch((error) => showToast(getErrorMessage(error), "error"));
    },
    [extendBlurGuard, refreshSnapshot, showToast],
  );

  const handleDelete = useCallback(
    (id: number) => {
      if (!isTauriRuntime()) return;
      void deleteClip(id)
        .then(() => refreshSnapshot())
        .catch((error) => showToast(getErrorMessage(error), "error"));
    },
    [refreshSnapshot, showToast],
  );

  const handleDeleteUnpinned = useCallback(async () => {
    extendBlurGuard(250);
    if (!isTauriRuntime()) return;
    try {
      const removed = await deleteUnpinned();
      showToast(
        `Deleted ${removed} unpinned ${removed === 1 ? "clip" : "clips"}`,
      );
      await refreshSnapshot();
    } catch (error) {
      showToast(getErrorMessage(error), "error");
    }
  }, [extendBlurGuard, refreshSnapshot, showToast]);

  const handleDeleteAll = useCallback(async () => {
    extendBlurGuard(250);
    if (!isTauriRuntime()) return;
    try {
      const removed = await deleteAll();
      showToast(`Deleted ${removed} ${removed === 1 ? "clip" : "clips"}`);
      setActiveIndex(0);
      await refreshSnapshot();
    } catch (error) {
      showToast(getErrorMessage(error), "error");
    }
  }, [extendBlurGuard, refreshSnapshot, showToast]);

  const handleCreateCategory = useCallback(
    async (name: string) => {
      extendBlurGuard(250);
      if (!isTauriRuntime()) return;
      try {
        const created = await createCategory(name);
        setSelectedCategory(created.slug);
        setActiveIndex(0);
        showToast(`Added "${created.name}"`);
        await refreshSnapshot(search, created.slug);
      } catch (error) {
        showToast(getErrorMessage(error), "error");
      }
    },
    [extendBlurGuard, refreshSnapshot, search, showToast],
  );

  const handleDeleteCategory = useCallback(
    async (slug: string) => {
      extendBlurGuard(250);
      if (!isTauriRuntime()) return;
      try {
        await deleteCategory(slug);
        const nextCategory = selectedCategory === slug ? "all" : selectedCategory;
        if (selectedCategory === slug) {
          setSelectedCategory("all");
          setActiveIndex(0);
        }
        await refreshSnapshot(search, nextCategory);
      } catch (error) {
        showToast(getErrorMessage(error), "error");
      }
    },
    [extendBlurGuard, refreshSnapshot, search, selectedCategory, showToast],
  );

  const handleFocusSearch = useCallback(() => {
    extendBlurGuard(250);
    searchInputRef.current?.focus();
    searchInputRef.current?.select();
  }, [extendBlurGuard]);

  const handleEscape = useCallback(() => {
    if (clearMenuOpen) {
      setClearMenuOpen(false);
      return;
    }
    if (addMenuOpen) {
      setAddMenuOpen(false);
      return;
    }
    if (search.length > 0) {
      setSearch("");
      setActiveIndex(0);
      return;
    }
    handleClose();
  }, [addMenuOpen, clearMenuOpen, handleClose, search]);

  useKeyboardNav({
    itemCount: clips.length,
    activeIndex,
    setActiveIndex,
    onPasteActive: () => {
      if (clearMenuOpen || addMenuOpen) return;
      const active = clips[activeIndex];
      if (active) handlePaste(active.id);
    },
    onCopyActive: () => {
      if (clearMenuOpen || addMenuOpen) return;
      const active = clips[activeIndex];
      if (active) handleCopy(active.id);
    },
    onDeleteActive: () => {
      if (clearMenuOpen || addMenuOpen) return;
      const active = clips[activeIndex];
      if (active) handleDelete(active.id);
    },
    onFocusSearch: handleFocusSearch,
    onEscape: handleEscape,
    enabled: true,
  });

  const emptyMessage =
    search.trim().length > 0
      ? "No clips match your search"
      : selectedCategory === "pinned"
        ? "No pinned clips yet"
        : "No clips yet";

  return (
    <div className="app-shell relative">
      <TitleBar
        open={clearMenuOpen}
        onOpenChange={handleClearMenuOpenChange}
        onDeleteUnpinned={handleDeleteUnpinned}
        onDeleteAll={handleDeleteAll}
        onClose={handleClose}
      />

      <div className="shrink-0 px-3.5 pb-2">
        <SearchBar
          ref={searchInputRef}
          value={search}
          onChange={(value) => {
            setSearch(value);
            setActiveIndex(0);
          }}
        />
      </div>

      <div className="shrink-0 border-b border-[var(--cfw-border)] px-3.5 pb-2">
        <CategoryPills
          categories={categories}
          selectedSlug={selectedCategory}
          onSelect={handleSelectCategory}
          addMenuOpen={addMenuOpen}
          onAddMenuOpenChange={handleAddMenuOpenChange}
          onCreateCategory={handleCreateCategory}
          onDeleteCategory={handleDeleteCategory}
        />
      </div>

      {pinned.length > 0 && (
        <div className="shrink-0 border-b border-[var(--cfw-border)] px-3.5 py-2">
          <PinnedStrip
            items={pinned}
            onPaste={handlePaste}
            onUnpin={handleTogglePin}
            onEditLabel={handleEditPinLabel}
          />
        </div>
      )}

      <main className="slim-scroll flex-1 min-h-0 overflow-y-auto px-3.5 py-2">
        <ClipList
          items={clips}
          activeIndex={activeIndex}
          onSelectIndex={setActiveIndex}
          onPaste={handlePaste}
          onCopy={handleCopy}
          onTogglePin={handleTogglePin}
          onDelete={handleDelete}
          emptyMessage={emptyMessage}
        />
      </main>

      {toast && (
        <div
          key={toast.id}
          role="status"
          aria-live="polite"
          className={`flyout-acrylic pointer-events-none absolute bottom-2.5 left-1/2 z-50 -translate-x-1/2 rounded-full px-3 py-1 text-[11.5px] font-medium whitespace-nowrap ${
            toast.tone === "error"
              ? "border-[rgba(220,38,38,0.28)] text-[#b91c1c]"
              : "text-[var(--cfw-text-primary)]"
          }`}
        >
          {toast.message}
        </div>
      )}
    </div>
  );
}
