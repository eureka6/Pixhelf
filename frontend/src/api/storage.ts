import { postEmpty, postJson, requestJson } from "./request";
export type StorageProvider = "openlist" | "webdav";
export type StorageAuthMode = "password" | "token" | "anonymous";
export interface StorageConfig {
  configured: boolean; provider?: StorageProvider; name: string; url: string; rootPath: string; authMode: StorageAuthMode;
  username: string; hasSecret: boolean; hasDirectoryPassword: boolean;
}
export interface StorageConfigInput {
  provider: StorageProvider; name: string; url: string; rootPath: string; authMode: StorageAuthMode; username: string;
  secret: string; directoryPassword?: string;
}
export interface SyncStatus { running: boolean; scanned: number; ready: number; failed: number; cached: number; skipped?: number; error?: string | null }
const object = (value: unknown): value is Record<string, unknown> => Boolean(value && typeof value === "object");
const isConfig = (value: unknown): value is StorageConfig => object(value)
  && ["configured", "hasSecret", "hasDirectoryPassword"].every(key => typeof value[key] === "boolean")
  && ["name", "url", "rootPath", "username"].every(key => typeof value[key] === "string")
  && (value.provider === undefined || value.provider === "openlist" || value.provider === "webdav")
  && (value.authMode === "password" || value.authMode === "token" || value.authMode === "anonymous");
const isStatus = (value: unknown): value is SyncStatus => object(value) && typeof value.running === "boolean"
  && ["scanned", "ready", "failed", "cached"].every(key => Number.isSafeInteger(value[key]) && (value[key] as number) >= 0)
  && (value.error == null || typeof value.error === "string");
export const storageApi = {
  config: (signal?: AbortSignal) => requestJson("/api/storage/config", isConfig, signal),
  status: (signal?: AbortSignal) => requestJson("/api/storage/status", isStatus, signal),
  save: (input: StorageConfigInput, signal?: AbortSignal) => postJson("/api/storage/config", input, isConfig, signal, 45_000),
  test: (input: StorageConfigInput, signal?: AbortSignal) => postJson("/api/storage/test", input,
    (value): value is { connected: true } => object(value) && value.connected === true, signal, 45_000),
  sync: (signal?: AbortSignal) => postJson("/api/storage/sync", null, isStatus, signal),
  cancel: (signal?: AbortSignal) => postJson("/api/storage/sync/cancel", null,
    (value): value is { ok: true } => object(value) && value.ok === true, signal),
  disconnect: (signal?: AbortSignal) => postEmpty("/api/storage/disconnect", null, signal),
};
