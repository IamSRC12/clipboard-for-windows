import { forwardRef } from "react";
import { Search, X } from "lucide-react";

export interface SearchBarProps {
  value: string;
  onChange: (value: string) => void;
  placeholder?: string;
}

export const SearchBar = forwardRef<HTMLInputElement, SearchBarProps>(
  function SearchBar(
    { value, onChange, placeholder = "Search (Ctrl+F)" },
    ref,
  ) {
    return (
      <div className="search-shell flex h-[34px] items-center gap-2 rounded-[9px] px-2.5">
        <Search
          size={14.5}
          strokeWidth={1.9}
          className="shrink-0 text-[var(--cfw-text-muted)]"
          aria-hidden="true"
        />
        <input
          ref={ref}
          type="text"
          value={value}
          onChange={(event) => onChange(event.target.value)}
          placeholder={placeholder}
          autoComplete="off"
          autoCorrect="off"
          spellCheck={false}
          aria-label="Search clipboard history"
          className="min-w-0 flex-1 bg-transparent text-[13px] text-[var(--cfw-text-primary)] placeholder:text-[var(--cfw-text-muted)]"
        />
        {value.length > 0 && (
          <button
            type="button"
            onClick={() => onChange("")}
            aria-label="Clear search"
            title="Clear search"
            className="flex h-[20px] w-[20px] shrink-0 items-center justify-center rounded-full text-[var(--cfw-text-muted)] transition-colors hover:bg-[rgba(15,23,42,0.08)] hover:text-[var(--cfw-text-primary)]"
          >
            <X size={12.5} strokeWidth={2} aria-hidden="true" />
          </button>
        )}
      </div>
    );
  },
);
