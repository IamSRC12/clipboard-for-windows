import React, { useEffect, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { AlertTriangle, ClipboardList, Settings, Trash2, X } from "lucide-react";

export interface TitleBarProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  settingsOpen: boolean;
  onToggleSettings: () => void;
  onDeleteUnpinned: () => Promise<void> | void;
  onDeleteAll: () => Promise<void> | void;
  onClose: () => void;
}

function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export function TitleBar({
  open,
  onOpenChange,
  settingsOpen,
  onToggleSettings,
  onDeleteUnpinned,
  onDeleteAll,
  onClose,
}: TitleBarProps) {
  const [confirmDeleteAll, setConfirmDeleteAll] = useState(false);
  const [busy, setBusy] = useState(false);
  const menuContainerRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) {
      setConfirmDeleteAll(false);
      return;
    }

    const handlePointerDown = (event: MouseEvent) => {
      if (
        menuContainerRef.current &&
        !menuContainerRef.current.contains(event.target as Node)
      ) {
        onOpenChange(false);
      }
    };

    document.addEventListener("mousedown", handlePointerDown);
    return () => document.removeEventListener("mousedown", handlePointerDown);
  }, [open, onOpenChange]);

  const handleHeaderMouseDown = (event: React.MouseEvent<HTMLElement>) => {
    if (event.button !== 0 || !isTauriRuntime()) return;
    const target = event.target as HTMLElement | null;
    if (target && target.closest(".no-drag, button, input, [role='menu']")) {
      return;
    }
    void getCurrentWindow()
      .startDragging()
      .catch(() => {
        // Fallback handled by data-tauri-drag-region
      });
  };

  const handleToggleMenu = () => {
    setConfirmDeleteAll(false);
    onOpenChange(!open);
  };

  const handleDeleteUnpinned = async () => {
    if (busy) return;
    setBusy(true);
    try {
      await onDeleteUnpinned();
      onOpenChange(false);
    } finally {
      setBusy(false);
    }
  };

  const handleDeleteAllClick = async () => {
    if (busy) return;
    if (!confirmDeleteAll) {
      setConfirmDeleteAll(true);
      return;
    }
    setBusy(true);
    try {
      await onDeleteAll();
      setConfirmDeleteAll(false);
      onOpenChange(false);
    } finally {
      setBusy(false);
    }
  };

  return (
    <header
      data-tauri-drag-region
      onMouseDown={handleHeaderMouseDown}
      className="relative flex h-[38px] shrink-0 items-center justify-between px-3.5 select-none cursor-grab active:cursor-grabbing"
    >
      <div
        data-tauri-drag-region
        className="flex min-w-0 flex-1 items-center gap-2 pr-2"
      >
        <ClipboardList
          size={15.5}
          strokeWidth={1.9}
          className="shrink-0 text-[var(--cfw-text-secondary)] pointer-events-none"
          aria-hidden="true"
        />
        <span
          data-tauri-drag-region
          className="truncate text-[13px] font-semibold tracking-[-0.01em] text-[var(--cfw-text-primary)]"
        >
          Clipboard for Windows
        </span>
      </div>

      <div className="no-drag flex shrink-0 items-center gap-1 cursor-default">
        <button
          type="button"
          onClick={onToggleSettings}
          aria-label="Settings"
          title="Settings"
          aria-pressed={settingsOpen}
          className={`flex h-[26px] w-[26px] items-center justify-center rounded-[7px] transition-colors ${
            settingsOpen
              ? "bg-[var(--cfw-pill-active)] text-[var(--cfw-accent)]"
              : "text-[var(--cfw-text-secondary)] hover:bg-[var(--cfw-surface-hover)] hover:text-[var(--cfw-text-primary)]"
          }`}
        >
          <Settings size={14} strokeWidth={1.85} aria-hidden="true" />
        </button>

        <div ref={menuContainerRef} className="relative">
          <button
            type="button"
            onClick={handleToggleMenu}
            aria-label="Clear history"
            title="Clear history"
            aria-haspopup="menu"
            aria-expanded={open}
            className={`flex h-[26px] w-[26px] items-center justify-center rounded-[7px] transition-colors ${
              open
                ? "bg-[rgba(15,23,42,0.09)] text-[var(--cfw-text-primary)]"
                : "text-[var(--cfw-text-secondary)] hover:bg-[rgba(15,23,42,0.06)] hover:text-[var(--cfw-text-primary)]"
            }`}
          >
            <Trash2 size={14} strokeWidth={1.85} aria-hidden="true" />
          </button>

          {open && (
            <div
              role="menu"
              aria-label="Clear clipboard history"
              className="flyout-acrylic absolute right-0 top-[32px] z-50 w-[212px] rounded-[10px] p-1.5"
            >
              <button
                type="button"
                role="menuitem"
                disabled={busy}
                onClick={() => void handleDeleteUnpinned()}
                className="flex w-full items-center gap-2 rounded-[7px] px-2.5 py-1.5 text-left text-[12.5px] font-medium text-[var(--cfw-text-primary)] transition-colors hover:bg-[rgba(15,23,42,0.06)] disabled:opacity-60"
              >
                <Trash2
                  size={13.5}
                  strokeWidth={1.85}
                  className="shrink-0 text-[var(--cfw-text-secondary)]"
                  aria-hidden="true"
                />
                <span>Delete Unpinned</span>
              </button>

              <div className="my-1 h-px bg-[var(--cfw-border)]" />

              {!confirmDeleteAll ? (
                <button
                  type="button"
                  role="menuitem"
                  disabled={busy}
                  onClick={() => void handleDeleteAllClick()}
                  className="flex w-full items-center gap-2 rounded-[7px] px-2.5 py-1.5 text-left text-[12.5px] font-medium text-[var(--cfw-danger)] transition-colors hover:bg-[var(--cfw-danger-soft)] disabled:opacity-60"
                >
                  <AlertTriangle
                    size={13.5}
                    strokeWidth={1.9}
                    className="shrink-0"
                    aria-hidden="true"
                  />
                  <span>Delete All</span>
                </button>
              ) : (
                <div className="rounded-[8px] border border-[rgba(220,38,38,0.22)] bg-[rgba(220,38,38,0.08)] p-1.5">
                  <div className="mb-1.5 flex items-center gap-1.5 px-1 text-[11.5px] font-medium text-[#b91c1c]">
                    <AlertTriangle
                      size={12.5}
                      strokeWidth={2}
                      className="shrink-0"
                      aria-hidden="true"
                    />
                    <span>Removes pinned clips too</span>
                  </div>
                  <div className="flex items-center gap-1.5">
                    <button
                      type="button"
                      disabled={busy}
                      onClick={() => void handleDeleteAllClick()}
                      className="flex-1 rounded-[6px] border border-[rgba(220,38,38,0.3)] bg-[rgba(220,38,38,0.14)] px-2 py-1 text-[11.5px] font-semibold text-[#b91c1c] transition-colors hover:bg-[rgba(220,38,38,0.22)] disabled:opacity-60"
                    >
                      Confirm Delete All?
                    </button>
                    <button
                      type="button"
                      disabled={busy}
                      onClick={() => setConfirmDeleteAll(false)}
                      className="rounded-[6px] border border-[var(--cfw-border)] bg-[rgba(255,255,255,0.65)] px-2 py-1 text-[11.5px] font-medium text-[var(--cfw-text-secondary)] transition-colors hover:bg-white hover:text-[var(--cfw-text-primary)] disabled:opacity-60"
                    >
                      Cancel
                    </button>
                  </div>
                </div>
              )}
            </div>
          )}
        </div>

        <button
          type="button"
          onClick={onClose}
          aria-label="Hide clipboard window"
          title="Hide (Esc or Win+V)"
          className="flex h-[26px] w-[26px] items-center justify-center rounded-[7px] text-[var(--cfw-text-secondary)] transition-colors hover:bg-[rgba(15,23,42,0.06)] hover:text-[var(--cfw-text-primary)]"
        >
          <X size={15} strokeWidth={1.9} aria-hidden="true" />
        </button>
      </div>
    </header>
  );
}
