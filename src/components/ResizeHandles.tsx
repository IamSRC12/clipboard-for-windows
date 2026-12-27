import React from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";

type ResizeDirection =
  | "East"
  | "North"
  | "NorthEast"
  | "NorthWest"
  | "South"
  | "SouthEast"
  | "SouthWest"
  | "West";

function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

function beginResize(event: React.MouseEvent, direction: ResizeDirection) {
  if (event.button !== 0 || !isTauriRuntime()) return;
  event.preventDefault();
  event.stopPropagation();
  void getCurrentWindow()
    .startResizeDragging(direction)
    .catch(() => {
      // Ignore if window is transitioning
    });
}

export function ResizeHandles(): JSX.Element {
  return (
    <>
      {/* Edge handles */}
      <div
        aria-hidden="true"
        onMouseDown={(e) => beginResize(e, "North")}
        className="no-drag fixed top-0 left-[12px] right-[12px] h-[5px] z-40 cursor-ns-resize"
      />
      <div
        aria-hidden="true"
        onMouseDown={(e) => beginResize(e, "South")}
        className="no-drag fixed bottom-0 left-[12px] right-[12px] h-[5px] z-40 cursor-ns-resize"
      />
      <div
        aria-hidden="true"
        onMouseDown={(e) => beginResize(e, "West")}
        className="no-drag fixed top-[12px] bottom-[12px] left-0 w-[5px] z-40 cursor-ew-resize"
      />
      <div
        aria-hidden="true"
        onMouseDown={(e) => beginResize(e, "East")}
        className="no-drag fixed top-[12px] bottom-[12px] right-0 w-[5px] z-40 cursor-ew-resize"
      />

      {/* Corner handles */}
      <div
        aria-hidden="true"
        onMouseDown={(e) => beginResize(e, "NorthWest")}
        className="no-drag fixed top-0 left-0 w-[12px] h-[12px] z-50 cursor-nwse-resize"
      />
      <div
        aria-hidden="true"
        onMouseDown={(e) => beginResize(e, "NorthEast")}
        className="no-drag fixed top-0 right-0 w-[12px] h-[12px] z-50 cursor-nesw-resize"
      />
      <div
        aria-hidden="true"
        onMouseDown={(e) => beginResize(e, "SouthWest")}
        className="no-drag fixed bottom-0 left-0 w-[12px] h-[12px] z-50 cursor-nesw-resize"
      />
      <div
        aria-hidden="true"
        title="Drag to resize"
        onMouseDown={(e) => beginResize(e, "SouthEast")}
        className="no-drag resize-grip fixed bottom-0 right-0 w-[14px] h-[14px] z-50 cursor-nwse-resize flex items-end justify-end p-[3px]"
      >
        <svg width="8" height="8" viewBox="0 0 8 8" fill="none" aria-hidden="true">
          <path
            d="M7 2.5L2.5 7M7 5.5L5.5 7"
            stroke="currentColor"
            strokeWidth="1.2"
            strokeLinecap="round"
          />
        </svg>
      </div>
    </>
  );
}
