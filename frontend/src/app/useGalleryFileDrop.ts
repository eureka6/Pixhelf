import { useEffect, useState } from "react";

export function useGalleryFileDrop(enabled: boolean, onDrop: (transfer: DataTransfer) => void) {
  const [dragging, setDragging] = useState(false);

  useEffect(() => {
    const canAccept = () => enabled && !document.querySelector("dialog[open]");
    const reset = () => setDragging(false);
    const allowDrop = (event: DragEvent) => {
      const transfer = event.dataTransfer;
      if (event.defaultPrevented || !transfer?.types.includes("Files")) return;
      event.preventDefault();
      const accepting = canAccept();
      transfer.dropEffect = accepting ? "copy" : "none";
      setDragging(accepting);
    };
    const leave = (event: DragEvent) => {
      if (!(event.relatedTarget instanceof Node && document.contains(event.relatedTarget))) reset();
    };
    const drop = (event: DragEvent) => {
      const transfer = event.dataTransfer;
      if (!transfer?.types.includes("Files")) return;
      reset();
      if (event.defaultPrevented) return;
      event.preventDefault();
      if (canAccept()) onDrop(transfer);
    };

    window.addEventListener("dragenter", allowDrop);
    window.addEventListener("dragover", allowDrop);
    window.addEventListener("dragleave", leave);
    window.addEventListener("drop", drop);
    window.addEventListener("dragend", reset);
    window.addEventListener("blur", reset);
    return () => {
      window.removeEventListener("dragenter", allowDrop);
      window.removeEventListener("dragover", allowDrop);
      window.removeEventListener("dragleave", leave);
      window.removeEventListener("drop", drop);
      window.removeEventListener("dragend", reset);
      window.removeEventListener("blur", reset);
    };
  }, [enabled, onDrop]);

  return enabled && dragging;
}
