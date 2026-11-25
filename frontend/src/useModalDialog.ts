import { useLayoutEffect, useRef } from "react";

function canRestoreFocus(element: Element | null | undefined): element is HTMLElement {
  return element instanceof HTMLElement && element !== document.body
    && element.isConnected && !element.closest("[inert]") && element.getClientRects().length > 0;
}

function onBackdrop(event: { clientX: number; clientY: number; target: EventTarget | null }, dialog: HTMLDialogElement): boolean {
  const rect = dialog.getBoundingClientRect();
  return event.target === dialog && (event.clientX < rect.left || event.clientX > rect.right
    || event.clientY < rect.top || event.clientY > rect.bottom);
}

export function useModalDialog(onClose: () => void, {
  dismissible = true,
  fallbackFocus,
}: { dismissible?: boolean; fallbackFocus?: () => HTMLElement | null } = {}) {
  const ref = useRef<HTMLDialogElement>(null);
  const backdropPress = useRef(false);
  const fallbackRef = useRef(fallbackFocus);
  fallbackRef.current = fallbackFocus;

  useLayoutEffect(() => {
    const dialog = ref.current;
    const opener = document.activeElement;
    dialog?.showModal();
    return () => {
      dialog?.close();
      const target = canRestoreFocus(opener) ? opener : fallbackRef.current?.();
      if (canRestoreFocus(target)) target.focus({ preventScroll: true });
    };
  }, []);

  return {
    ref,
    onKeyDown: (event: React.KeyboardEvent<HTMLDialogElement>) => event.stopPropagation(),
    onCancel: (event: React.SyntheticEvent<HTMLDialogElement>) => {
      event.preventDefault();
      if (dismissible) onClose();
    },
    onPointerDown: (event: React.PointerEvent<HTMLDialogElement>) => {
      backdropPress.current = onBackdrop(event, event.currentTarget);
    },
    onPointerCancel: () => { backdropPress.current = false; },
    onClick: (event: React.MouseEvent<HTMLDialogElement>) => {
      const close = backdropPress.current && onBackdrop(event, event.currentTarget);
      backdropPress.current = false;
      if (dismissible && close) onClose();
    },
  };
}
