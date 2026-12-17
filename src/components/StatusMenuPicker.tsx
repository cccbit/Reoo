import { For, createSignal } from "solid-js";

export interface StatusMenuOption {
  id: string;
  label: string;
}

interface StatusMenuPickerProps {
  id: string;
  displayText: string;
  tooltip: string;
  groupLabel: string;
  selectedId: string;
  options: readonly StatusMenuOption[];
  uppercase?: boolean;
  disabled?: boolean;
  onSelect: (id: string) => void;
}

export function StatusMenuPicker(props: StatusMenuPickerProps) {
  const [open, setOpen] = createSignal(false);
  let triggerRef: HTMLButtonElement | undefined;
  let popoverRef: HTMLDivElement | undefined;
  let menuRef: HTMLDivElement | undefined;
  let enterMenuOnOpen = false;

  const triggerId = () => `${props.id}-trigger`;
  const popoverId = () => `${props.id}-popover`;

  const getItems = (): HTMLButtonElement[] => {
    if (!menuRef) return [];
    return Array.from(
      menuRef.querySelectorAll<HTMLButtonElement>('button[role="menuitemradio"]:not(:disabled)')
    );
  };

  const focusPreferredItem = () => {
    const items = getItems();
    if (items.length === 0) return;
    const active = items.find((btn) => btn.getAttribute("aria-checked") === "true");
    (active ?? items[0]).focus({ preventScroll: false });
  };

  const positionFallback = () => {
    const trigger = triggerRef;
    const popover = popoverRef;
    if (!trigger || !popover) return;
    const rect = trigger.getBoundingClientRect();
    const popRect = popover.getBoundingClientRect();
    const width = popRect.width || 168;
    const height = popRect.height || 220;
    const gap = 6;
    const margin = 8;
    let left = rect.right - width;
    if (left < margin) left = margin;
    if (left + width > window.innerWidth - margin) {
      left = Math.max(margin, window.innerWidth - width - margin);
    }
    let top = rect.top - height - gap;
    if (top < margin) {
      top = Math.min(window.innerHeight - height - margin, rect.bottom + gap);
    }
    popover.style.left = `${Math.round(left)}px`;
    popover.style.top = `${Math.round(Math.max(margin, top))}px`;
  };

  const toggleCompat = () => {
    const popover = popoverRef as
      | (HTMLDivElement & {
          togglePopover?: (options?: { source?: HTMLElement }) => void;
        })
      | undefined;
    if (!popover || typeof popover.togglePopover !== "function") return;
    try {
      popover.togglePopover({ source: triggerRef });
    } catch {
      popover.togglePopover();
    }
  };

  const onTriggerClick = () => {
    if (props.disabled) return;
    if (!("commandForElement" in HTMLButtonElement.prototype)) {
      toggleCompat();
    }
  };

  const onTriggerKeyDown = (e: KeyboardEvent) => {
    if (props.disabled) return;
    if (e.key === "ArrowUp" || e.key === "ArrowDown") {
      e.preventDefault();
      if (open()) {
        focusPreferredItem();
      } else {
        enterMenuOnOpen = true;
        triggerRef?.click();
      }
    } else if (e.key === "Enter" || e.key === " ") {
      enterMenuOnOpen = true;
    }
  };

  const onPopoverToggle = (e: Event) => {
    const toggleEvent = e as ToggleEvent;
    const isOpen = toggleEvent.newState === "open";
    setOpen(isOpen);

    if (!isOpen) {
      enterMenuOnOpen = false;
      return;
    }

    if (menuRef && !("focusGroup" in HTMLElement.prototype)) {
      menuRef.setAttribute("role", "menu");
    }

    const supportsPositionArea =
      typeof CSS !== "undefined" && CSS.supports("position-area: block-start");
    if (!supportsPositionArea) {
      positionFallback();
    } else if (
      triggerRef &&
      popoverRef &&
      typeof ToggleEvent !== "undefined" &&
      !("source" in ToggleEvent.prototype)
    ) {
      const anchorId = `--${props.id}-anchor`;
      (triggerRef.style as CSSStyleDeclaration & { anchorName?: string }).anchorName = anchorId;
      (popoverRef.style as CSSStyleDeclaration & { positionAnchor?: string }).positionAnchor =
        anchorId;
    }

    if (enterMenuOnOpen) {
      enterMenuOnOpen = false;
      requestAnimationFrame(() => focusPreferredItem());
    } else {
      requestAnimationFrame(() => {
        const active = menuRef?.querySelector<HTMLButtonElement>('button[aria-checked="true"]');
        active?.scrollIntoView({ block: "nearest" });
      });
    }
  };

  const onMenuKeyDown = (e: KeyboardEvent) => {
    if (e.key === "Tab") {
      popoverRef?.hidePopover?.();
      return;
    }
    const supportsFocusGroup = "focusGroup" in HTMLElement.prototype;
    const isArrow = e.key === "ArrowDown" || e.key === "ArrowUp";
    if (!["Home", "End"].includes(e.key) && !(isArrow && !supportsFocusGroup)) {
      return;
    }
    const items = getItems();
    if (items.length === 0) return;
    const current = items.indexOf(document.activeElement as HTMLButtonElement);
    let next = 0;
    if (e.key === "Home") {
      next = 0;
    } else if (e.key === "End") {
      next = items.length - 1;
    } else if (current < 0) {
      next = e.key === "ArrowUp" ? items.length - 1 : 0;
    } else {
      next = (current + (e.key === "ArrowUp" ? -1 : 1) + items.length) % items.length;
    }
    e.preventDefault();
    e.stopImmediatePropagation();
    items[next].focus({ preventScroll: false });
  };

  const handleSelect = (optionId: string) => {
    popoverRef?.hidePopover?.();
    props.onSelect(optionId);
  };

  return (
    <>
      <button
        ref={triggerRef}
        id={triggerId()}
        type="button"
        disabled={props.disabled}
        class={`status-btn status-picker-btn${props.uppercase ? " uppercase" : ""}`}
        aria-haspopup="menu"
        aria-expanded={open() ? "true" : "false"}
        title={props.tooltip}
        aria-label={props.tooltip}
        {...({
          commandfor: popoverId(),
          command: "toggle-popover",
        } as Record<string, string>)}
        onPointerDown={() => {
          enterMenuOnOpen = false;
        }}
        onClick={onTriggerClick}
        onKeyDown={onTriggerKeyDown}
      >
        {props.displayText}
      </button>
      <div
        ref={popoverRef}
        id={popoverId()}
        popover="auto"
        class="status-popover"
        onToggle={onPopoverToggle}
      >
        <div
          ref={menuRef}
          {...({ focusgroup: "menu nomemory" } as Record<string, string>)}
          aria-labelledby={triggerId()}
          class="status-menu scroller"
          onKeyDown={onMenuKeyDown}
        >
          <div role="group" aria-label={props.groupLabel}>
            <For each={props.options}>
              {(opt) => (
                <button
                  type="button"
                  role="menuitemradio"
                  aria-checked={props.selectedId === opt.id ? "true" : "false"}
                  class="status-menu-item"
                  onPointerMove={(e) => {
                    e.currentTarget.focus({ preventScroll: true });
                  }}
                  onClick={() => handleSelect(opt.id)}
                >
                  <span>{opt.label}</span>
                </button>
              )}
            </For>
          </div>
        </div>
      </div>
    </>
  );
}
