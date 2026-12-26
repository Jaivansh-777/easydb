import { useCallback, useEffect, useRef, useState } from "react";

export type Json = null | boolean | number | string | Json[] | { [key: string]: Json };
export type Row = { [key: string]: Json };
export type FieldType = "any" | "string" | "number" | "boolean" | "date" | "array" | "object";
export type Field = { name: string; type: FieldType; required: boolean; unique: boolean; indexed: boolean; default: Json };
export type Collection = { name: string; records: number; strict: boolean; createdAt: string; fields: Field[] };
export type Action = "read" | "create" | "update" | "delete";
export type Key = { id: string; name: string; admin: boolean; permissions: Record<string, Action[]>; createdAt: string; lastUsedAt: string | null; secret?: string };
export type Status = {
  name: string; version: string; uptimeSeconds: number; collections: number; records: number; dataBytes: number; freeBytes: number; walBytes: number;
  commits: number; checkpoints: number; recoveredCommits: number; writesStopped: boolean; requests: number; keys: number; dataDir: string;
};
export type Result = {
  kind: "records" | "count" | "added" | "updated" | "deleted";
  records?: Row[]; count?: number; ids?: string[]; hasMore?: boolean; plan?: string; scanned?: number; ms: number;
};

export class ApiError extends Error {
  constructor(message: string, readonly code: string, readonly hint?: string, readonly position?: { start: number; length: number }) {
    super(message);
  }
}

const signedOut = new Set<() => void>();
export function onSignedOut(f: () => void) {
  signedOut.add(f);
  return () => void signedOut.delete(f);
}

export async function request(method: string, path: string, body?: Json | File): Promise<Response> {
  let res: Response;
  try {
    res = await fetch(path, {
      method,
      // The server only accepts the session cookie together with this header.
      headers: { "x-easydb-dashboard": "1", ...(body !== undefined && !(body instanceof File) && { "content-type": "application/json" }) },
      body: body === undefined ? undefined : body instanceof File ? body : JSON.stringify(body),
    });
  } catch {
    throw new ApiError("Cannot reach EasyDB", "OFFLINE", "Check that it is still running, then try again");
  }
  if (res.ok) return res;
  const error = await res.json().then((j) => j.error, () => null);
  if (res.status === 401 && path !== "/session") signedOut.forEach((f) => f());
  throw new ApiError(error?.message ?? `The server answered with HTTP ${res.status}`, error?.code ?? "ERROR", error?.hint, error?.position);
}

export async function api<T>(method: string, path: string, body?: Json | File): Promise<T> {
  return (await request(method, `/v1${path}`, body)).json();
}

export const at = (collection: string, rest = "") => `/collections/${encodeURIComponent(collection)}${rest}`;

/** Loads data, keeps the old answer on screen while refreshing, and ignores answers that arrive late. */
export function useData<T>(load: () => Promise<T>, deps: unknown[]) {
  const [state, set] = useState<{ data?: T; error?: ApiError; loading: boolean }>({ loading: true });
  const turn = useRef(0);
  // eslint-disable-next-line react-hooks/exhaustive-deps
  const reload = useCallback(async () => {
    const mine = ++turn.current;
    set((s) => ({ ...s, loading: true }));
    try {
      const data = await load();
      if (mine === turn.current) set({ data, loading: false });
    } catch (e) {
      if (mine === turn.current) set((s) => ({ data: s.data, error: e as ApiError, loading: false }));
    }
  }, deps);
  useEffect(() => void reload(), [reload]);
  return { ...state, reload };
}

export const useCollections = () => useData(async () => (await api<{ collections: Collection[] }>("GET", "/collections")).collections, []);

export function bytes(n: number) {
  const units = ["bytes", "KB", "MB", "GB", "TB"];
  let i = 0;
  for (; n >= 1024 && i < units.length - 1; i++) n /= 1024;
  return `${i === 0 ? n : n.toFixed(1)} ${units[i]}`;
}
export const plural = (n: number, word: string) => `${n.toLocaleString("en")} ${word}${n === 1 ? "" : "s"}`;
export const when = (iso: string) => new Date(iso).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "medium" });

/** Dates arrive as {"$date": "..."} where types matter. */
export const dateOf = (v: Json | undefined): string | null =>
  v !== null && typeof v === "object" && !Array.isArray(v) && typeof v.$date === "string" ? v.$date : null;

export function typeOf(v: Json | undefined): FieldType | "null" {
  if (v === null || v === undefined) return "null";
  if (dateOf(v)) return "date";
  if (Array.isArray(v)) return "array";
  return typeof v as FieldType;
}

export function text(v: Json | undefined): string {
  if (v === undefined || v === null) return "";
  const d = dateOf(v);
  if (d) return d.endsWith("T00:00:00.000Z") ? d.slice(0, 10) : d.replace("T", " ").replace(/(:00)?\.000Z$/, "Z");
  return typeof v === "object" ? JSON.stringify(v) : String(v);
}

/** The words people see. The API and the query language keep the short names. */
export const typeNames: Record<FieldType, string> = { any: "Anything", string: "Text", number: "Number", boolean: "Yes or no", date: "Date", array: "List", object: "Group" };
export const yesNo = (v: string) => (v === "true" ? "Yes" : v === "false" ? "No" : "");

/** "Phone number" becomes phone_number, a name that also works in queries and code. */
export const tidy = (name: string) => name.trim().replace(/\s+/g, "_");

/** Turns what someone typed into a value of the given type, or explains why it cannot. */
export function parse(input: string, type: FieldType): Json {
  if (type === "string" || type === "any") return input;
  if (input.trim() === "") return null;
  if (type === "number") {
    const n = Number(input);
    if (!Number.isFinite(n)) throw new Error(`"${input}" is not a number`);
    return n;
  }
  if (type === "boolean") return input === "true";
  if (type === "date") return { $date: input.trim() };
  let v: Json;
  try {
    v = JSON.parse(input);
  } catch {
    throw new Error(`This is not valid JSON. Example: ${type === "array" ? '["a", "b"]' : '{"city": "Sirsa"}'}`);
  }
  if (typeOf(v) !== type) throw new Error(`This must be ${type === "array" ? "a list in [ ]" : "an object in { }"}`);
  return v;
}
