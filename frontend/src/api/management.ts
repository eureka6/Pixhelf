import { requestJson } from "./request";

export type TrashItem = {
  id: string;
  name: string;
  originalPath: string;
  deletedAt: number;
  album: boolean;
  fileCount: number;
  size: number;
};

function isTrashPage(value: unknown): value is { items: TrashItem[] } {
  if (!value || typeof value !== "object" || !("items" in value) || !Array.isArray(value.items)) return false;
  return value.items.every(item => item && typeof item === "object"
    && typeof item.id === "string" && typeof item.name === "string" && typeof item.originalPath === "string"
    && typeof item.album === "boolean"
    && [item.deletedAt, item.fileCount, item.size].every(value => Number.isSafeInteger(value) && value >= 0));
}

export async function getTrashItems(signal?: AbortSignal): Promise<TrashItem[]> {
  return (await requestJson("/api/management/trash", isTrashPage, signal, 30_000)).items;
}
