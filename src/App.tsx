import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import {
  applyCategoryRulesNow,
  copyClip,
  createCategory,
  deleteAll,
  deleteCategory,
  deleteClip,
  deleteUnpinned,
  getClipFullImage,
  getSettings,
  getStateSnapshot,
  hideWindow,
  openDataFolder,
  pasteClip,
  reorderPinned,
  resetWindowBounds,
  restoreDefaultCategories,
  restoreMsClipboard,
  setClipCategory,
  togglePin,
  updatePinLabel,
  updateSettings,
} from "./api";
import { CategoryPills } from "./components/CategoryPills";
import { ClipList } from "./components/ClipList";
import { PinnedStrip } from "./components/PinnedStrip";
import { ResizeHandles } from "./components/ResizeHandles";
import { SearchBar } from "./components/SearchBar";
import { SettingsPanel } from "./components/SettingsPanel";
import { TitleBar } from "./components/TitleBar";
import { useKeyboardNav } from "./hooks/useKeyboardNav";
import type { AppSettings, CategoryItem, ClipItem } from "./types";

const DEFAULT_SETTINGS: AppSettings = {
  theme: "translucent",
  dark_mode: false,
  glass_blur: false,
  accent_color: "#2563eb",
  translucency: 42,
  winv_enabled: true,
  start_with_windows: false,
  max_history_items: 5000,
  image_hover_delay_ms: 5000,
  category_rules: [],
};

function applyThemeToDocument(settings: AppSettings): void {
  const root = document.documentElement;
  const effectiveDark =
    settings.theme === "dark" ||
    (settings.theme === "translucent" && settings.dark_mode);
  root.setAttribute("data-theme", settings.theme);
  root.setAttribute("data-mode", effectiveDark ? "dark" : "light");
  root.style.setProperty("--cfw-accent", settings.accent_color);

  const raw = Math.min(0.96, Math.max(0.08, settings.translucency / 100));
  // When Windows Acrylic blur is enabled, keep CSS alpha lower so blur shows through cleanly.
  const shellAlpha = settings.glass_blur ? Math.max(0.06, raw * 0.52) : raw;
  const surfaceAlpha = Math.min(0.92, Math.max(0.14, raw * 0.85));
  const surfaceHoverAlpha = Math.min(0.96, surfaceAlpha + 0.18);

  root.style.setProperty("--cfw-shell-alpha", shellAlpha.toFixed(3));
  root.style.setProperty("--cfw-surface-alpha", surfaceAlpha.toFixed(3));
  root.style.setProperty("--cfw-surface-hover-alpha", surfaceHoverAlpha.toFixed(3));
}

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
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [settings, setSettings] = useState<AppSettings>(DEFAULT_SETTINGS);
  const [previewImage, setPreviewImage] = useState<{
    item: ClipItem;
    dataUrl: string;
  } | null>(null);
  const [toast, setToast] = useState<ToastState | null>(null);
  const [nowTick, setNowTick] = useState<number>(() => Date.now());

  const searchInputRef = useRef<HTMLInputElement>(null);
  const toastTimerRef = useRef<number | null>(null);
  const requestIdRef = useRef<number>(0);
  const previewReqRef = useRef<number>(0);
  const queryRef = useRef({ search: "", category: "all" });

  queryRef.current = { search, category: selectedCategory };

  const assignableCategories = useMemo(
    () => categories.filter((c) => c.slug !== "all" && c.slug !== "pinned"),
    [categories],
  );

  useEffect(() => {
    const interval = window.setInterval(() => {
      setNowTick(Date.now());
    }, 30_000);
    return () => window.clearInterval(interval);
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

  useEffect(() => {
    applyThemeToDocument(settings);
  }, [settings]);

  useEffect(() => {
    if (!isTauriRuntime()) return;
    void getSettings()
      .then((loaded) => {
        setSettings(loaded);
        applyThemeToDocument(loaded);
      })
      .catch(() => {});
  }, []);

  useEffect(() => {
    if (!isTauriRuntime()) return;
    const delay = search.length > 0 ? 85 : 0;
    const timer = window.setTimeout(() => {
      void refreshSnapshot(search, selectedCategory);
    }, delay);
    return () => window.clearTimeout(timer);
  }, [search, selectedCategory, refreshSnapshot]);

  useEffect(() => {
    if (!isTauriRuntime()) return;
    const unlisteners: UnlistenFn[] = [];
    let cancelled = false;

    const register = async () => {
      const u1 = await listen("clipboard-updated", () => {
        setNowTick(Date.now());
        void refreshSnapshot();
      });
      if (cancelled) {
        u1();
        return;
      }
      unlisteners.push(u1);

      const u2 = await listen("popup-shown", () => {
        setNowTick(Date.now());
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
        previewReqRef.current++;
        setClearMenuOpen(false);
        setAddMenuOpen(false);
        setSettingsOpen(false);
        setPreviewImage(null);
        setSearch("");
      });
      if (cancelled) {
        u3();
        return;
      }
      unlisteners.push(u3);

      const u4 = await listen<AppSettings>("settings-updated", (event) => {
        if (event.payload) {
          setSettings(event.payload);
          applyThemeToDocument(event.payload);
        }
      });
      if (cancelled) {
        u4();
        return;
      }
      unlisteners.push(u4);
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
  }, [refreshSnapshot, showToast]);

  const handleClose = useCallback(() => {
    previewReqRef.current++;
    setClearMenuOpen(false);
    setAddMenuOpen(false);
    setSettingsOpen(false);
    setPreviewImage(null);
    if (!isTauriRuntime()) return;
    void hideWindow().catch((error) => {
      showToast(getErrorMessage(error), "error");
    });
  }, [showToast]);

  const handleToggleSettings = useCallback(() => {
    setClearMenuOpen(false);
    setAddMenuOpen(false);
    setSettingsOpen((prev) => !prev);
  }, []);

  const handleUpdateSettings = useCallback(
    (next: AppSettings) => {
      setSettings(next);
      applyThemeToDocument(next);
      if (!isTauriRuntime()) return;
      void updateSettings(next).catch((error) => {
        showToast(getErrorMessage(error), "error");
      });
    },
    [showToast],
  );

  const handleResetBounds = useCallback(() => {
    if (!isTauriRuntime()) return;
    void resetWindowBounds()
      .then(() => showToast("Window size & position reset"))
      .catch((error) => showToast(getErrorMessage(error), "error"));
  }, [showToast]);

  const handleOpenDataFolder = useCallback(() => {
    if (!isTauriRuntime()) return;
    void openDataFolder().catch((error) =>
      showToast(getErrorMessage(error), "error"),
    );
  }, [showToast]);

  const handleRestoreMsClipboard = useCallback(() => {
    if (!isTauriRuntime()) return;
    void restoreMsClipboard()
      .then(() => showToast("Microsoft Clipboard History re-enabled"))
      .catch((error) => showToast(getErrorMessage(error), "error"));
  }, [showToast]);

  const handleApplyRulesNow = useCallback(async () => {
    if (!isTauriRuntime()) return;
    try {
      const updated = await applyCategoryRulesNow();
      showToast(
        `Applied rules — updated ${updated} ${updated === 1 ? "clip" : "clips"}`,
      );
      await refreshSnapshot();
    } catch (error) {
      showToast(getErrorMessage(error), "error");
    }
  }, [refreshSnapshot, showToast]);

  const handleImageHoverCancel = useCallback(() => {
    previewReqRef.current++;
  }, []);

  const handleImageHoverPreview = useCallback((item: ClipItem) => {
    const reqToken = ++previewReqRef.current;
    if (!isTauriRuntime()) {
      if (item.thumb_data_url) {
        setPreviewImage({ item, dataUrl: item.thumb_data_url });
      }
      return;
    }
    void getClipFullImage(item.id)
      .then((fullUrl) => {
        if (reqToken !== previewReqRef.current) return;
        const url = fullUrl || item.thumb_data_url;
        if (url) {
          setPreviewImage({ item, dataUrl: url });
        }
      })
      .catch(() => {
        if (reqToken !== previewReqRef.current) return;
        if (item.thumb_data_url) {
          setPreviewImage({ item, dataUrl: item.thumb_data_url });
        }
      });
  }, []);

  const handleClearMenuOpenChange = useCallback((open: boolean) => {
    if (open) setAddMenuOpen(false);
    setClearMenuOpen(open);
  }, []);

  const handleAddMenuOpenChange = useCallback((open: boolean) => {
    if (open) setClearMenuOpen(false);
    setAddMenuOpen(open);
  }, []);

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

  const handleReorderPinned = useCallback(
    (orderedIds: number[]) => {
      const orderMap = new Map(orderedIds.map((id, idx) => [id, idx]));
      setPinned((prev) =>
        [...prev].sort(
          (a, b) =>
            (orderMap.get(a.id) ?? 999_999) - (orderMap.get(b.id) ?? 999_999),
        ),
      );
      setClips((prev) => {
        const pinnedPart = prev
          .filter((c) => c.is_pinned)
          .sort(
            (a, b) =>
              (orderMap.get(a.id) ?? 999_999) - (orderMap.get(b.id) ?? 999_999),
          );
        const unpinnedPart = prev.filter((c) => !c.is_pinned);
        return [...pinnedPart, ...unpinnedPart];
      });
      if (!isTauriRuntime()) return;
      void reorderPinned(orderedIds).catch((error) => {
        showToast(getErrorMessage(error), "error");
        void refreshSnapshot();
      });
    },
    [refreshSnapshot, showToast],
  );

  const handleSetCategory = useCallback(
    (id: number, categorySlug: string) => {
      if (!isTauriRuntime()) return;
      void setClipCategory(id, categorySlug)
        .then(() => {
          showToast("Category updated");
          return refreshSnapshot();
        })
        .catch((error) => showToast(getErrorMessage(error), "error"));
    },
    [refreshSnapshot, showToast],
  );

  const handleEditPinLabel = useCallback(
    (id: number, label: string | null) => {
      if (!isTauriRuntime()) return;
      void updatePinLabel(id, label)
        .then(() => refreshSnapshot())
        .catch((error) => showToast(getErrorMessage(error), "error"));
    },
    [refreshSnapshot, showToast],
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
  }, [refreshSnapshot, showToast]);

  const handleDeleteAll = useCallback(async () => {
    if (!isTauriRuntime()) return;
    try {
      const removed = await deleteAll();
      showToast(`Deleted ${removed} ${removed === 1 ? "clip" : "clips"}`);
      setActiveIndex(0);
      await refreshSnapshot();
    } catch (error) {
      showToast(getErrorMessage(error), "error");
    }
  }, [refreshSnapshot, showToast]);

  const handleCreateCategory = useCallback(
    async (name: string) => {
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
    [refreshSnapshot, search, showToast],
  );

  const handleDeleteCategory = useCallback(
    async (slug: string) => {
      if (!isTauriRuntime()) return;
      try {
        await deleteCategory(slug);
        const nextCategory = selectedCategory === slug ? "all" : selectedCategory;
        if (selectedCategory === slug) {
          setSelectedCategory("all");
          setActiveIndex(0);
        }
        showToast("Category deleted");
        await refreshSnapshot(search, nextCategory);
      } catch (error) {
        showToast(getErrorMessage(error), "error");
      }
    },
    [refreshSnapshot, search, selectedCategory, showToast],
  );

  const handleRestoreDefaultCategories = useCallback(async () => {
    if (!isTauriRuntime()) return;
    try {
      await restoreDefaultCategories();
      showToast("Default categories restored");
      await refreshSnapshot();
    } catch (error) {
      showToast(getErrorMessage(error), "error");
    }
  }, [refreshSnapshot, showToast]);

  const handleFocusSearch = useCallback(() => {
    searchInputRef.current?.focus();
    searchInputRef.current?.select();
  }, []);

  const handleEscape = useCallback(() => {
    if (previewImage) {
      previewReqRef.current++;
      setPreviewImage(null);
      return;
    }
    if (clearMenuOpen) {
      setClearMenuOpen(false);
      return;
    }
    if (addMenuOpen) {
      setAddMenuOpen(false);
      return;
    }
    if (settingsOpen) {
      setSettingsOpen(false);
      return;
    }
    handleClose();
  }, [previewImage, addMenuOpen, clearMenuOpen, settingsOpen, handleClose]);

  useKeyboardNav({
    itemCount: clips.length,
    activeIndex,
    setActiveIndex,
    onPasteActive: () => {
      if (clearMenuOpen || addMenuOpen || settingsOpen) return;
      const active = clips[activeIndex];
      if (active) handlePaste(active.id);
    },
    onCopyActive: () => {
      if (clearMenuOpen || addMenuOpen || settingsOpen) return;
      const active = clips[activeIndex];
      if (active) handleCopy(active.id);
    },
    onTogglePinActive: () => {
      if (clearMenuOpen || addMenuOpen || settingsOpen) return;
      const active = clips[activeIndex];
      if (active) handleTogglePin(active.id);
    },
    onDeleteActive: () => {
      if (clearMenuOpen || addMenuOpen || settingsOpen) return;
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
      <ResizeHandles />

      <TitleBar
        open={clearMenuOpen}
        onOpenChange={handleClearMenuOpenChange}
        settingsOpen={settingsOpen}
        onToggleSettings={handleToggleSettings}
        onDeleteUnpinned={handleDeleteUnpinned}
        onDeleteAll={handleDeleteAll}
        onClose={handleClose}
      />

      {settingsOpen ? (
        <SettingsPanel
          settings={settings}
          categories={categories}
          onChange={handleUpdateSettings}
          onClose={() => setSettingsOpen(false)}
          onCreateCategory={handleCreateCategory}
          onDeleteCategory={handleDeleteCategory}
          onRestoreDefaultCategories={handleRestoreDefaultCategories}
          onApplyRulesNow={handleApplyRulesNow}
          onResetBounds={handleResetBounds}
          onOpenDataFolder={handleOpenDataFolder}
          onRestoreMsClipboard={handleRestoreMsClipboard}
        />
      ) : (
        <>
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
                imageHoverDelayMs={settings.image_hover_delay_ms}
                onImageHoverPreview={handleImageHoverPreview}
                onImageHoverCancel={handleImageHoverCancel}
                onPaste={handlePaste}
                onUnpin={handleTogglePin}
                onEditLabel={handleEditPinLabel}
                onReorder={handleReorderPinned}
              />
            </div>
          )}

          <main className="slim-scroll flex-1 min-h-0 overflow-y-auto px-3.5 py-2">
            <ClipList
              items={clips}
              assignableCategories={assignableCategories}
              nowTick={nowTick}
              imageHoverDelayMs={settings.image_hover_delay_ms}
              onImageHoverPreview={handleImageHoverPreview}
              onImageHoverCancel={handleImageHoverCancel}
              allowReorder={search.trim().length === 0}
              onReorder={handleReorderPinned}
              activeIndex={activeIndex}
              onSelectIndex={setActiveIndex}
              onPaste={handlePaste}
              onCopy={handleCopy}
              onTogglePin={handleTogglePin}
              onSetCategory={handleSetCategory}
              onDelete={handleDelete}
              emptyMessage={emptyMessage}
            />
          </main>
        </>
      )}

      {previewImage && (
        <div
          role="dialog"
          aria-label="Image preview"
          onClick={() => {
            previewReqRef.current++;
            setPreviewImage(null);
          }}
          className="absolute inset-0 z-50 flex items-center justify-center bg-black/50 p-4 backdrop-blur-sm"
        >
          <div
            onClick={(e) => e.stopPropagation()}
            className="flyout-acrylic flex max-h-full max-w-full flex-col overflow-hidden rounded-[12px] p-2"
          >
            <img
              src={previewImage.dataUrl}
              alt={previewImage.item.preview_text}
              className="max-h-[calc(100vh-110px)] max-w-[calc(100vw-48px)] rounded-[8px] object-contain"
              draggable={false}
            />
            <div className="mt-2 flex items-center justify-between gap-2 px-1 text-[11.5px]">
              <span className="truncate text-[var(--cfw-text-secondary)]">
                {previewImage.item.image_width && previewImage.item.image_height
                  ? `${previewImage.item.image_width} × ${previewImage.item.image_height}`
                  : "Image"}
                {previewImage.item.image_bytes_len
                  ? ` · ${Math.round(previewImage.item.image_bytes_len / 1024)} KB`
                  : ""}
              </span>
              <div className="flex items-center gap-1.5 shrink-0">
                <button
                  type="button"
                  onClick={() => {
                    handleCopy(previewImage.item.id);
                    setPreviewImage(null);
                  }}
                  className="rounded-[6px] border border-[var(--cfw-border-strong)] px-2 py-0.5 font-medium text-[var(--cfw-text-primary)] hover:bg-[var(--cfw-surface-hover)]"
                >
                  Copy
                </button>
                <button
                  type="button"
                  onClick={() => {
                    handlePaste(previewImage.item.id);
                    setPreviewImage(null);
                  }}
                  className="rounded-[6px] bg-[var(--cfw-accent)] px-2 py-0.5 font-medium text-white hover:opacity-90"
                >
                  Paste
                </button>
                <button
                  type="button"
                  onClick={() => {
                    previewReqRef.current++;
                    setPreviewImage(null);
                  }}
                  className="rounded-[6px] border border-[var(--cfw-border)] px-2 py-0.5 text-[var(--cfw-text-secondary)] hover:bg-[var(--cfw-surface-hover)]"
                >
                  Close
                </button>
              </div>
            </div>
          </div>
        </div>
      )}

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
