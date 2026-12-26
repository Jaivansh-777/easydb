export interface EasyDBOptions {
  /** Where the API runs, for example `http://localhost:8081`. */
  url: string;
  apiKey: string;
  /** Milliseconds to wait for an answer. Default 15000. */
  timeout?: number;
  fetch?: typeof globalThis.fetch;
}

/** Dates are sent as `Date` and come back as ISO 8601 text. */
export type Stored<T> = T extends Date ? string : T extends (infer U)[] ? Stored<U>[] : T extends object ? { [K in keyof T]: Stored<T[K]> } : T;
export type Saved<T> = Stored<T> & { id: string };
/** Set a field to `undefined` to remove it. Dotted names such as `"address.city"` reach inside objects. */
export type Changes<T> = { [K in keyof T]?: T[K] | null | undefined } & { [path: `${string}.${string}`]: unknown };

export type Comparison =
  | "is" | "=" | "is not" | "!="
  | ">" | "is greater than" | ">=" | "is at least"
  | "<" | "is less than" | "<=" | "is at most"
  | "contains" | "does not contain" | "starts with" | "ends with"
  | "is one of" | "is not one of";

export type Field<T> = (keyof T & string) | "id" | `${string}.${string}`;
export type Condition<T> =
  | { field: Field<T>; op: Comparison; value: unknown }
  | { and: Condition<T>[] }
  | { or: Condition<T>[] }
  | { not: Condition<T> };

export type FieldType = "any" | "string" | "number" | "boolean" | "date" | "array" | "object";
export interface FieldDefinition {
  name: string;
  type?: FieldType;
  required?: boolean;
  unique?: boolean;
  indexed?: boolean;
  /** Use `"now"` on a date field for the time a record is added. */
  default?: unknown;
}
export interface CollectionInfo {
  name: string;
  records: number;
  strict: boolean;
  createdAt: string;
  fields: Required<FieldDefinition>[];
}

export type QueryResult =
  | { kind: "records"; records: Saved<Record<string, any>>[]; hasMore: boolean; plan: string; scanned: number; ms: number }
  | { kind: "count"; count: number; ms: number }
  | { kind: "added" | "updated"; count: number; records: Saved<Record<string, any>>[]; ms: number }
  | { kind: "deleted"; count: number; ids: string[]; ms: number };

export interface Page<T> {
  records: Saved<T>[];
  /** Pass this as `after` to get the next page. `null` on the last page. */
  next: string | number | null;
}

export interface Query<T> {
  where(field: Field<T>, op: Comparison, value: unknown): Query<T>;
  where(condition: Condition<T>): Query<T>;
  sort(field: Field<T>, direction?: "asc" | "desc"): Query<T>;
  select(...fields: Field<T>[]): Query<T>;
  limit(n: number): Query<T>;
  offset(n: number): Query<T>;
  /** Up to `limit` records, or the server's own maximum (1000 unless changed). */
  get(): Promise<Saved<T>[]>;
  /** Every match, fetched in as many requests as needed. */
  all(): Promise<Saved<T>[]>;
  first(): Promise<Saved<T> | null>;
  count(): Promise<number>;
  page(options?: { size?: number; after?: string | number | null }): Promise<Page<T>>;
  /** Changes every match in one step. Returns how many changed. */
  update(changes: Changes<T>): Promise<number>;
  delete(): Promise<number>;
}

export interface Collection<T> {
  readonly name: string;
  add(record: T & { id?: string }): Promise<Saved<T>>;
  /** Adds up to 1000 records: all of them, or none. */
  addMany(records: (T & { id?: string })[]): Promise<Saved<T>[]>;
  find(id: string): {
    get(): Promise<Saved<T> | null>;
    update(changes: Changes<T>): Promise<Saved<T>>;
    delete(): Promise<void>;
  };
  where(field: Field<T>, op: Comparison, value: unknown): Query<T>;
  where(condition: Condition<T>): Query<T>;
  sort(field: Field<T>, direction?: "asc" | "desc"): Query<T>;
  select(...fields: Field<T>[]): Query<T>;
  limit(n: number): Query<T>;
  /** The first records, up to the server's maximum. `all` returns every record. */
  get(): Promise<Saved<T>[]>;
  all(): Promise<Saved<T>[]>;
  first(): Promise<Saved<T> | null>;
  count(): Promise<number>;
  page(options?: { size?: number; after?: string | number | null }): Promise<Page<T>>;
  info(): Promise<CollectionInfo>;
  setField(field: FieldDefinition): Promise<CollectionInfo>;
  removeField(name: string): Promise<CollectionInfo>;
  setStrict(strict: boolean): Promise<CollectionInfo>;
}

export interface Batch {
  collection(name: string): {
    add(record: Record<string, unknown>): void;
    update(id: string, changes: Record<string, unknown>): void;
    delete(id: string): void;
  };
}

export class EasyDB {
  constructor(options: EasyDBOptions);
  collection<T extends object = Record<string, any>>(name: string): Collection<T>;
  collections(): Promise<CollectionInfo[]>;
  createCollection(name: string, options?: { fields?: FieldDefinition[]; strict?: boolean }): Promise<CollectionInfo>;
  dropCollection(name: string): Promise<void>;
  /** Runs an EasyQuery sentence. Put user input in `params`, never in the text. */
  query(text: string, params?: Record<string, unknown>): Promise<QueryResult>;
  /** Runs several changes together: all of them happen, or none do. */
  batch(build: (batch: Batch) => void | Promise<void>): Promise<Omit<QueryResult, "ms">[]>;
  status(): Promise<{ status: string; version: string; [detail: string]: unknown }>;
}

export class EasyDBError extends Error {
  /** A stable name such as `UNIQUE_VIOLATION`, `FORBIDDEN` or `CONNECTION_FAILED`. */
  code: string;
  status?: number;
  hint?: string;
  /** Where a query went wrong, in characters. */
  position?: { start: number; length: number };
}
