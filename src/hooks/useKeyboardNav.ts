import { useEffect, useRef } from "react";

export interface UseKeyboardNavOptions {
  itemCount: number;
  activeIndex: number;
  setActiveIndex: (index: number) => void;
  onPasteActive: () => void;
  onCopyActive: () => void;
  onTogglePinActive: () => void;
  onDeleteActive: () => void;
  onFocusSearch: () => void;
  onEscape: () => void;
  enabled?: boolean;
}

function isEditableElement(target: EventTarget | null): target is HTMLElement {
  if (!(target instanceof HTMLElement)) return false;
  const tag = target.tagName;
  return tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || target.isContentEditable;
}

function isInsideNoGlobalNav(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  return target.closest("[data-no-global-nav]") !== null;
}

function isInteractiveControl(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  const tag = target.tagName;
  if (tag === "BUTTON" || tag === "A" || tag === "SELECT") return true;
  const role = target.getAttribute("role");
  return role === "button" || role === "menuitem";
}

function hasTextSelection(target: EventTarget | null): boolean {
  if (target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement) {
    try {
      if (target.selectionStart !== null && target.selectionEnd !== null) {
        return target.selectionStart !== target.selectionEnd;
      }
    } catch {
      // Certain input types do not support selectionStart.
    }
  }
  const sel = window.getSelection();
  return sel !== null && sel.toString().length > 0;
}

export function useKeyboardNav(options: UseKeyboardNavOptions): void {
  const optionsRef = useRef(options);
  optionsRef.current = options;

  const enabled = options.enabled !== false;

  useEffect(() => {
    if (!enabled) return;

    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.defaultPrevented) return;

      const {
        itemCount,
        activeIndex,
        setActiveIndex,
        onPasteActive,
        onCopyActive,
        onTogglePinActive,
        onDeleteActive,
        onFocusSearch,
        onEscape,
      } = optionsRef.current;

      const target = event.target;
      const key = event.key;
      const isMod = event.ctrlKey || event.metaKey;

      // Ctrl+F / Cmd+F always focuses search.
      if (isMod && !event.altKey && key.toLowerCase() === "f") {
        event.preventDefault();
        onFocusSearch();
        return;
      }

      // Escape always triggers onEscape (inline editors stop propagation natively).
      if (key === "Escape") {
        event.preventDefault();
        onEscape();
        return;
      }

      // Let inline editors (pin label edit, add category input, etc.) handle their own keys.
      if (isInsideNoGlobalNav(target)) {
        return;
      }

      // Arrow keys navigate list even while focused in SearchBar.
      if (key === "ArrowDown") {
        if (itemCount <= 0) return;
        event.preventDefault();
        const next = activeIndex < 0 ? 0 : Math.min(itemCount - 1, activeIndex + 1);
        setActiveIndex(next);
        return;
      }

      if (key === "ArrowUp") {
        if (itemCount <= 0) return;
        event.preventDefault();
        const prev = activeIndex <= 0 ? 0 : Math.max(0, activeIndex - 1);
        setActiveIndex(prev);
        return;
      }

      // Enter pastes active clip unless focus is on a button/link/select.
      if (key === "Enter" && !isMod && !event.altKey && !event.shiftKey) {
        if (isInteractiveControl(target)) return;
        if (itemCount <= 0 || activeIndex < 0 || activeIndex >= itemCount) return;
        event.preventDefault();
        onPasteActive();
        return;
      }

      // Ctrl+C / Cmd+C copies active clip when no text is selected.
      if (isMod && !event.altKey && !event.shiftKey && key.toLowerCase() === "c") {
        if (hasTextSelection(target)) return;
        if (itemCount <= 0 || activeIndex < 0 || activeIndex >= itemCount) return;
        event.preventDefault();
        onCopyActive();
        return;
      }

      // P toggles pin on active clip when not typing in an input.
      if (key.toLowerCase() === "p" && !isMod && !event.altKey && !event.shiftKey) {
        if (isEditableElement(target)) return;
        if (itemCount <= 0 || activeIndex < 0 || activeIndex >= itemCount) return;
        event.preventDefault();
        onTogglePinActive();
        return;
      }

      // Delete removes active clip only when not editing text in an input/textarea.
      if (key === "Delete" && !isMod && !event.altKey && !event.shiftKey) {
        if (isEditableElement(target)) return;
        if (itemCount <= 0 || activeIndex < 0 || activeIndex >= itemCount) return;
        event.preventDefault();
        onDeleteActive();
      }
    };

    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [enabled]);
}
