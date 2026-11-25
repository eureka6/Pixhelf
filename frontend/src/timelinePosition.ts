import { useLayoutEffect, useState } from "react";

export type TimelinePosition = { date: string; offset: number };
let current: TimelinePosition | null = null;
const listeners = new Set<(position: TimelinePosition) => void>();

// Scroll frames update the small timeline without re-rendering the whole app.
export function updateTimelinePosition(position: TimelinePosition) {
  if (current?.date === position.date && Math.abs(current.offset - position.offset) < .001) return;
  current = position;
  for (const listener of listeners) listener(position);
}

export function useTimelinePosition() {
  const [position, setPosition] = useState(current);
  useLayoutEffect(() => {
    if (current) setPosition(current);
    listeners.add(setPosition);
    return () => { listeners.delete(setPosition); };
  }, []);
  return position;
}
