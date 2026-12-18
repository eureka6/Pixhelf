import { useState } from "react";

import { authentication } from "./auth";

const legacyKey = "pixhelf.search-history";
const storageKey = () => authentication.guest ? legacyKey + ":guest" : legacyKey + ":user:" + (authentication.username ?? "");
const storage = () => authentication.guest ? sessionStorage : localStorage;
const HISTORY_LIMIT = 12;

function readHistory(): string[] {
  try {
    // Old entries have no owner and must never be shown to the next visitor.
    localStorage.removeItem(legacyKey);
    const value: unknown = JSON.parse(storage().getItem(storageKey()) ?? "[]");
    return Array.isArray(value)
      ? [...new Set(value.filter((query): query is string => typeof query === "string").map(query => query.trim()).filter(Boolean))].slice(0, HISTORY_LIMIT)
      : [];
  } catch { return []; }
}

export function useSearchHistory() {
  const [entries, setEntries] = useState(readHistory);
  const update = (next: string[]) => {
    setEntries(next);
    try {
      if (next.length) storage().setItem(storageKey(), JSON.stringify(next));
      else storage().removeItem(storageKey());
    } catch { /* Search remains usable when browser storage is unavailable. */ }
  };
  return {
    entries,
    remember: (value: string) => {
      const query = value.trim();
      if (query) update([query, ...entries.filter(entry => entry.toLocaleLowerCase() !== query.toLocaleLowerCase())].slice(0, HISTORY_LIMIT));
    },
    clear: () => update([]),
  };
}
