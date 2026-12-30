/**
 * Optional local App Lock (PIN / passcode) stored as a salted SHA-256 hash
 * in localStorage. Never synced.
 */

export const APP_LOCK_STORAGE_KEY = "weft.appLock";

export type AutoLockMinutes = 0 | 1 | 5 | 15 | 30;

export interface AppLockConfig {
  salt: string;
  hash: string;
  autoLockMinutes: AutoLockMinutes;
}

function toHex(bytes: Uint8Array): string {
  return Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
}

function randomSalt(): string {
  const bytes = new Uint8Array(16);
  if (typeof crypto !== "undefined" && typeof crypto.getRandomValues === "function") {
    crypto.getRandomValues(bytes);
  } else {
    for (let i = 0; i < bytes.length; i++) bytes[i] = Math.floor(Math.random() * 256);
  }
  return toHex(bytes);
}

async function hashPin(pin: string, salt: string): Promise<string> {
  const data = new TextEncoder().encode(`${salt}:${pin}`);
  if (typeof crypto !== "undefined" && crypto.subtle) {
    const digest = await crypto.subtle.digest("SHA-256", data);
    return toHex(new Uint8Array(digest));
  }
  // Fallback for non-secure test environments without crypto.subtle.
  let h = 2166136261;
  for (let i = 0; i < data.length; i++) {
    h ^= data[i];
    h = Math.imul(h, 16777619);
  }
  return (h >>> 0).toString(16).padStart(8, "0");
}

export function readAppLockConfig(): AppLockConfig | null {
  try {
    const raw = window.localStorage.getItem(APP_LOCK_STORAGE_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(raw) as Partial<AppLockConfig>;
    if (typeof parsed.salt !== "string" || typeof parsed.hash !== "string") return null;
    const mins = parsed.autoLockMinutes;
    const autoLockMinutes: AutoLockMinutes =
      mins === 1 || mins === 5 || mins === 15 || mins === 30 ? mins : 0;
    return { salt: parsed.salt, hash: parsed.hash, autoLockMinutes };
  } catch {
    return null;
  }
}

export function isAppLockEnabled(): boolean {
  return readAppLockConfig() !== null;
}

export async function setAppLockPin(
  pin: string,
  autoLockMinutes: AutoLockMinutes = 5
): Promise<AppLockConfig> {
  const salt = randomSalt();
  const hash = await hashPin(pin, salt);
  const config: AppLockConfig = { salt, hash, autoLockMinutes };
  window.localStorage.setItem(APP_LOCK_STORAGE_KEY, JSON.stringify(config));
  return config;
}

export async function verifyAppLockPin(pin: string): Promise<boolean> {
  const config = readAppLockConfig();
  if (!config) return true;
  const candidate = await hashPin(pin, config.salt);
  return candidate === config.hash;
}

export function setAutoLockMinutes(autoLockMinutes: AutoLockMinutes): void {
  const config = readAppLockConfig();
  if (!config) return;
  window.localStorage.setItem(
    APP_LOCK_STORAGE_KEY,
    JSON.stringify({ ...config, autoLockMinutes })
  );
}

export function disableAppLock(): void {
  window.localStorage.removeItem(APP_LOCK_STORAGE_KEY);
}
