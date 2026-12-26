"use client";
import { Check, Copy, X } from "lucide-react";
import { createContext, useContext, useEffect, useId, useRef, useState, type ComponentProps, type ReactNode } from "react";
import { ApiError } from "@/lib/api";

export const cx = (...c: (string | false | null | undefined)[]) => c.filter(Boolean).join(" ");

const looks = {
  primary: "bg-ink text-page border-ink hover:opacity-85",
  plain: "bg-raised border-line hover:bg-hover",
  quiet: "border-transparent hover:bg-hover text-soft hover:text-ink",
  danger: "bg-raised border-line text-bad hover:border-bad",
};
export function Button({ look = "plain", busy, className, children, ...rest }: ComponentProps<"button"> & { look?: keyof typeof looks; busy?: boolean }) {
  return (
    <button
      type="button"
      {...rest}
      disabled={rest.disabled || busy}
      aria-busy={busy || undefined}
      className={cx("inline-flex h-8 shrink-0 items-center justify-center gap-1.5 whitespace-nowrap rounded-md border px-3 text-[13px] font-medium transition-colors disabled:opacity-50 pointer-coarse:h-11", looks[look], className)}
    >
      {children}
    </button>
  );
}

export function IconButton({ label, className, ...rest }: ComponentProps<"button"> & { label: string }) {
  return (
    <button type="button" aria-label={label} title={label} {...rest}
      className={cx("inline-flex size-8 shrink-0 items-center justify-center rounded-md text-soft hover:bg-hover hover:text-ink disabled:opacity-40 pointer-coarse:size-11", className)} />
  );
}

export const control =
  "h-8 w-full min-w-0 rounded-md border border-edge/60 bg-raised px-2.5 text-[13px] placeholder:text-soft hover:border-edge disabled:opacity-60 pointer-coarse:h-11 pointer-coarse:text-base";
export const Input = ({ className, ...rest }: ComponentProps<"input">) => <input autoComplete="off" spellCheck={false} {...rest} className={cx(control, className)} />;
export const Select = ({ className, ...rest }: ComponentProps<"select">) => <select {...rest} className={cx(control, className)} />;

export function Labelled({ label, note, children }: { label: string; note?: ReactNode; children: (id: string) => ReactNode }) {
  const id = useId();
  return (
    <div className="grid gap-1.5">
      <label htmlFor={id} className="text-[13px] font-medium">{label}</label>
      {children(id)}
      {note && <p className="text-xs text-soft">{note}</p>}
    </div>
  );
}
export function Tick({ label, note, ...rest }: ComponentProps<"input"> & { label: string; note?: string }) {
  return (
    <label className="flex items-start gap-2.5 text-[13px] pointer-coarse:py-2">
      <input type="checkbox" {...rest} className="mt-0.5 size-4 accent-ink" />
      <span><span className="font-medium">{label}</span>{note && <span className="block text-xs text-soft">{note}</span>}</span>
    </label>
  );
}

export function Head({ title, note, children }: { title: string; note?: ReactNode; children?: ReactNode }) {
  return (
    <header className="mb-6 flex flex-wrap items-end justify-between gap-3">
      <div className="min-w-0">
        <h1 className="truncate text-xl font-semibold tracking-tight">{title}</h1>
        {note && <p className="mt-1 max-w-[65ch] text-[13px] text-soft">{note}</p>}
      </div>
      {children && <div className="flex flex-wrap gap-2">{children}</div>}
    </header>
  );
}

export function Problem({ error, retry }: { error: unknown; retry?: () => void }) {
  if (!error) return null;
  const e = error as ApiError;
  return (
    <div role="alert" className="flex flex-wrap items-center justify-between gap-3 rounded-md border border-bad/40 bg-bad/5 px-3 py-2.5 text-[13px]">
      <div>
        <p className="font-medium text-bad">{e.message}</p>
        {e.hint && <p className="mt-0.5 text-soft">{e.hint}</p>}
      </div>
      {retry && <Button onClick={retry}>Try again</Button>}
    </div>
  );
}

export function Empty({ title, children, action }: { title: string; children?: ReactNode; action?: ReactNode }) {
  return (
    <div className="grid justify-items-start gap-3 rounded-md border border-dashed border-line px-6 py-10">
      <h2 className="text-[15px] font-medium">{title}</h2>
      {children && <div className="max-w-[60ch] text-[13px] text-soft">{children}</div>}
      {action}
    </div>
  );
}

export function Loading({ rows = 5 }: { rows?: number }) {
  return (
    <div aria-busy="true" aria-label="Loading" className="divide-y divide-line rounded-md border border-line">
      {Array.from({ length: rows }, (_, i) => (
        <div key={i} className="flex h-10 items-center gap-6 px-3">
          <span className="h-3 w-1/5 animate-pulse rounded bg-hover" /><span className="h-3 w-1/3 animate-pulse rounded bg-hover" />
        </div>
      ))}
    </div>
  );
}

export const Tag = ({ children, tone }: { children: ReactNode; tone?: "bad" | "good" | "warn" }) => (
  <span className={cx("inline-flex items-center rounded border px-1.5 font-mono text-[11px] leading-5", tone === "bad" ? "border-bad/40 text-bad" : tone === "good" ? "border-good/40 text-good" : tone === "warn" ? "border-warn/40 text-warn" : "border-line text-soft")}>{children}</span>
);

/** A native dialog keeps focus inside and closes on Escape. */
export function Dialog({ title, onClose, children, side }: { title: string; onClose: () => void; children: ReactNode; side?: boolean }) {
  const ref = useRef<HTMLDialogElement>(null);
  const id = useId();
  useEffect(() => {
    ref.current?.showModal();
  }, []);
  return (
    <dialog ref={ref} aria-labelledby={id} onCancel={(e) => { e.preventDefault(); onClose(); }}
      className={cx("border border-line bg-raised p-0 shadow-xl", side ? "ml-auto mr-0 h-dvh max-h-none w-[min(32rem,100vw)] max-w-none" : "m-auto w-[min(30rem,calc(100vw-2rem))] rounded-lg")}>
      <div className={cx("flex flex-col", side && "h-full")}>
        <div className="flex items-center justify-between border-b border-line py-2.5 pl-5 pr-3">
          <h2 id={id} className="truncate text-[15px] font-semibold">{title}</h2>
          <IconButton label="Close" onClick={onClose}><X size={16} /></IconButton>
        </div>
        <div className={cx("grid content-start gap-4 p-5", side && "min-h-0 flex-1 overflow-y-auto")}>{children}</div>
      </div>
    </dialog>
  );
}

/** Asks before something that is hard to undo. `word` must be typed when it cannot be undone at all. */
export function Confirm({ title, children, action, word, run, onClose }: { title: string; children: ReactNode; action: string; word?: string; run: () => Promise<unknown>; onClose: () => void }) {
  const [typed, setTyped] = useState("");
  const { busy, error, go } = useAction(async () => {
    await run();
    onClose();
  });
  return (
    <Dialog title={title} onClose={onClose}>
      <form className="grid gap-4" onSubmit={(e) => { e.preventDefault(); void go(); }}>
        <div className="text-[13px] text-soft">{children}</div>
        {word && <Labelled label={`Type ${word} to confirm`}>{(id) => <Input id={id} value={typed} onChange={(e) => setTyped(e.target.value)} autoFocus />}</Labelled>}
        <Problem error={error} />
        <div className="flex justify-end gap-2">
          <Button onClick={onClose}>Cancel</Button>
          <Button type="submit" look="danger" busy={busy} disabled={word !== undefined && typed !== word}>{action}</Button>
        </div>
      </form>
    </Dialog>
  );
}

/** Runs one action at a time and keeps its error. */
export function useAction<A extends unknown[]>(f: (...a: A) => Promise<unknown>) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const go = async (...a: A) => {
    setBusy(true);
    setError(null);
    try {
      await f(...a);
    } catch (e) {
      setError(e);
    } finally {
      setBusy(false);
    }
  };
  return { busy, error, go, clear: () => setError(null) };
}

const Notes = createContext<(message: string) => void>(() => {});
export const useNote = () => useContext(Notes);
export function NoteProvider({ children }: { children: ReactNode }) {
  const [note, setNote] = useState<{ text: string; n: number } | null>(null);
  useEffect(() => {
    if (!note) return;
    const t = setTimeout(() => setNote(null), 3500);
    return () => clearTimeout(t);
  }, [note]);
  return (
    <Notes.Provider value={(text) => setNote((n) => ({ text, n: (n?.n ?? 0) + 1 }))}>
      {children}
      <div role="status" className="pointer-events-none fixed inset-x-0 bottom-5 z-50 flex justify-center px-4">
        {note && <p key={note.n} className="rounded-md bg-ink px-3.5 py-2 text-[13px] text-page shadow-lg">{note.text}</p>}
      </div>
    </Notes.Provider>
  );
}

export function CopyButton({ text }: { text: string }) {
  const [state, set] = useState<"idle" | "done" | "failed">("idle");
  return (
    <Button onClick={() => navigator.clipboard.writeText(text).then(() => set("done"), () => set("failed"))}>
      {state === "done" ? <Check size={14} /> : <Copy size={14} />}
      <span aria-live="polite">{state === "done" ? "Copied" : state === "failed" ? "Select and copy it" : "Copy"}</span>
    </Button>
  );
}

export const th = "h-9 whitespace-nowrap border-b border-line bg-side px-3 text-left text-xs font-medium text-soft";
export const td = "h-10 border-b border-line px-3 text-[13px]";
export const Table = ({ children, label }: { children: ReactNode; label: string }) => (
  <div tabIndex={0} role="region" aria-label={label} className="relative overflow-x-auto rounded-md border border-line">
    <table className="w-full border-collapse [&_tbody_tr:last-child_td]:border-b-0">{children}</table>
  </div>
);
