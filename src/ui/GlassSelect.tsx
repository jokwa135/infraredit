import { useEffect, useId, useRef, useState, type KeyboardEvent } from "react";
import { CategoryGlyph, Check, ChevronDown } from "./remote-icons";
import type { Category } from "../types";

export type SelectOption = {
  value: string;
  label: string;
  detail?: string;
  category?: Category;
  disabled?: boolean;
};

export function GlassSelect({
  label,
  value,
  options,
  onChange,
  disabled = false,
  className = "",
}: {
  label: string;
  value: string;
  options: SelectOption[];
  onChange: (value: string) => void;
  disabled?: boolean;
  className?: string;
}) {
  const id = useId();
  const root = useRef<HTMLDivElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const popup = useRef<HTMLDivElement>(null);
  const [open, setOpen] = useState(false);
  const [active, setActive] = useState(0);
  const search = useRef({ text: "", at: 0 });
  const selected = options.findIndex((item) => item.value === value);
  const item = options[selected];

  useEffect(() => {
    const list = popup.current;
    if (!list) return;
    let timer: number | undefined;
    const place = () => {
      const rect = trigger.current?.getBoundingClientRect();
      if (!rect) return;
      const width = Math.min(Math.max(rect.width, 220), innerWidth - 24);
      list.style.width = `${width}px`;
      const height = Math.min(list.scrollHeight, 320, innerHeight - 32);
      const below = innerHeight - rect.bottom - 10;
      const above = rect.top - 10;
      const up = below < height && above > below;
      const available = Math.max(80, up ? above : below);
      list.style.maxHeight = `${Math.min(height, available)}px`;
      list.style.left = `${Math.max(12, Math.min(rect.left, innerWidth - width - 12))}px`;
      list.style.top = `${up ? Math.max(12, rect.top - Math.min(height, available) - 7) : rect.bottom + 7}px`;
      list.style.transformOrigin = up ? "bottom center" : "top center";
    };
    if (open) {
      if (typeof list.showPopover === "function") list.showPopover();
      else list.dataset.fallback = "true";
      place();
      const outside = (event: PointerEvent) => {
        if (!root.current?.contains(event.target as Node)) setOpen(false);
      };
      const scrolled = (event: Event) => {
        if (!list.contains(event.target as Node)) place();
      };
      document.addEventListener("pointerdown", outside, true);
      window.addEventListener("resize", place);
      document.addEventListener("scroll", scrolled, true);
      return () => {
        document.removeEventListener("pointerdown", outside, true);
        window.removeEventListener("resize", place);
        document.removeEventListener("scroll", scrolled, true);
      };
    }
    if (typeof list.hidePopover === "function" && list.matches(":popover-open")) {
      timer = window.setTimeout(
        () => list.hidePopover(),
        matchMedia("(prefers-reduced-motion: reduce)").matches ? 0 : 160
      );
    }
    return () => window.clearTimeout(timer);
  }, [open]);

  useEffect(() => {
    if (open) {
      popup.current
        ?.querySelector<HTMLElement>(`[data-index="${active}"]`)
        ?.scrollIntoView({ block: "nearest" });
    }
  }, [active, open]);

  const commit = (index: number) => {
    const chosen = options[index];
    if (chosen && !chosen.disabled) onChange(chosen.value);
    setOpen(false);
    trigger.current?.focus({ preventScroll: true });
  };

  const keyDown = (event: KeyboardEvent<HTMLButtonElement>) => {
    const key = event.key;
    if (key === "Tab") {
      setOpen(false);
      return;
    }
    if (key === "Escape") {
      if (open) {
        event.preventDefault();
        event.stopPropagation();
        setOpen(false);
      }
      return;
    }
    if (key === "Enter" || key === " ") {
      event.preventDefault();
      if (open) commit(active);
      else {
        setActive(Math.max(0, selected));
        setOpen(true);
      }
      return;
    }
    if (["ArrowDown", "ArrowUp", "Home", "End"].includes(key)) {
      event.preventDefault();
      setActive(
        key === "Home"
          ? 0
          : key === "End"
            ? options.length - 1
            : open
              ? (active + (key === "ArrowDown" ? 1 : -1) + options.length) % options.length
              : Math.max(0, selected)
      );
      setOpen(true);
      return;
    }
    if (key.length === 1 && !event.ctrlKey && !event.metaKey && !event.altKey) {
      event.preventDefault();
      const now = performance.now();
      const prefix =
        now - search.current.at < 700 ? search.current.text + key.toLowerCase() : key.toLowerCase();
      search.current = { text: prefix, at: now };
      let index = options.findIndex((o) => !o.disabled && o.label.toLowerCase().startsWith(prefix));
      if (index < 0) {
        search.current.text = key.toLowerCase();
        index = options.findIndex(
          (o) => !o.disabled && o.label.toLowerCase().startsWith(key.toLowerCase())
        );
      }
      if (index >= 0) {
        setActive(index);
        setOpen(true);
      }
    }
  };

  return (
    <div
      className={`ir-select ${className}`}
      ref={root}
      onBlur={(event) => {
        if (!event.currentTarget.contains(event.relatedTarget as Node)) setOpen(false);
      }}
    >
      <button
        type="button"
        className="ir-select-trigger"
        ref={trigger}
        role="combobox"
        aria-label={label}
        aria-expanded={open}
        aria-haspopup="listbox"
        aria-controls={`${id}-list`}
        data-value={value}
        aria-activedescendant={open ? `${id}-${active}` : undefined}
        disabled={disabled || options.length === 0}
        onKeyDown={keyDown}
        onClick={() => {
          if (!open) setActive(Math.max(0, selected));
          setOpen(!open);
        }}
      >
        {item?.category && <CategoryGlyph category={item.category} />}
        <span>{item?.label ?? "Select"}</span>
        <ChevronDown className={open ? "is-open" : ""} />
      </button>
      <div
        className="ir-select-menu"
        ref={popup}
        popover="manual"
        id={`${id}-list`}
        role="listbox"
        aria-label={label}
        aria-hidden={!open}
        inert={!open}
        data-open={open}
        onMouseDown={(event) => event.preventDefault()}
      >
        {options.map((option, index) => (
          <div
            key={option.value}
            id={`${id}-${index}`}
            role="option"
            data-index={index}
            data-value={option.value}
            aria-selected={option.value === value}
            aria-disabled={option.disabled || undefined}
            data-active={index === active}
            onPointerMove={() => {
              if (!option.disabled) setActive(index);
            }}
            onClick={() => {
              if (!option.disabled) commit(index);
            }}
          >
            {option.category && (
              <span className="ir-option-icon">
                <CategoryGlyph category={option.category} />
              </span>
            )}
            <span className="ir-option-label">
              <strong>{option.label}</strong>
              {option.detail && <small>{option.detail}</small>}
            </span>
            {option.value === value && <Check className="ir-option-check" />}
          </div>
        ))}
      </div>
    </div>
  );
}
