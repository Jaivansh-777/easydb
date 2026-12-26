"use client";
import { Activity, Archive, BookOpen, Database, KeyRound, LayoutGrid, Menu, Moon, Settings, Sun, TerminalSquare, X } from "lucide-react";
import Link from "next/link";
import { usePathname } from "next/navigation";
import { useEffect, useState, type ReactNode } from "react";
import { api, ApiError, onSignedOut, request, type Status } from "@/lib/api";
import { Button, cx, IconButton, Input, Labelled, NoteProvider, Problem, useAction } from "./ui";

const nav = [
  ["/", "Overview", LayoutGrid],
  ["/collections", "Tables", Database],
  ["/playground", "Playground", TerminalSquare],
  ["/keys", "Keys and access", KeyRound],
  ["/backups", "Backups", Archive],
  ["/activity", "Activity", Activity],
  ["/settings", "Settings", Settings],
  ["/docs", "Documentation", BookOpen],
] as const;

export function Shell({ children }: { children: ReactNode }) {
  const [state, set] = useState<"checking" | "in" | "out" | ApiError>("checking");
  const [open, setOpen] = useState(false);
  const [name, setName] = useState("EasyDB");
  const path = usePathname();
  const check = async () => {
    set("checking");
    // `easydb open` adds a code that signs in once. Remove it from the address before using it.
    const code = /^#code=(\w+)$/.exec(location.hash)?.[1];
    if (code) {
      history.replaceState(null, "", location.pathname);
      // A used or old code is no problem when this browser is already signed in.
      await request("POST", "/session", { code }).catch(() => {});
    }
    api<Status>("GET", "/status").then((s) => { setName(s.name); set("in"); }, (e: ApiError) => set(e.code === "UNAUTHORIZED" ? "out" : e));
  };
  useEffect(() => {
    void check();
    return onSignedOut(() => set("out"));
  }, []);
  useEffect(() => setOpen(false), [path]);

  if (state === "checking") return <p className="p-8 text-[13px] text-soft" role="status">Connecting to EasyDB</p>;
  if (state === "out") return <SignIn done={() => void check()} />;
  if (state !== "in") return <main className="mx-auto mt-[20vh] max-w-md px-5"><Problem error={state} retry={() => void check()} /></main>;
  return (
    <NoteProvider>
      <a href="#main" className="sr-only focus:not-sr-only focus:fixed focus:left-3 focus:top-3 focus:z-50 focus:rounded-md focus:bg-ink focus:px-3 focus:py-2 focus:text-page">Skip to content</a>
      <div className="min-h-dvh md:grid md:grid-cols-[13.5rem_minmax(0,1fr)]">
        <aside className="border-line bg-side max-md:border-b md:sticky md:top-0 md:flex md:h-dvh md:flex-col md:border-r">
          <div className="flex items-center justify-between px-4 py-3">
            <Link href="/" title={name} className="truncate text-[15px] font-semibold tracking-tight">{name}</Link>
            <IconButton label={open ? "Close menu" : "Open menu"} aria-expanded={open} className="md:hidden" onClick={() => setOpen(!open)}>{open ? <X size={18} /> : <Menu size={18} />}</IconButton>
          </div>
          <div className={cx("flex-1 flex-col justify-between px-2 pb-3 md:flex", open ? "flex" : "hidden")}>
            <nav aria-label="Main" className="grid gap-px">
              {nav.map(([href, label, Icon]) => {
                const here = path === href || (href === "/collections" && path === "/table");
                return (
                  <Link key={href} href={href} aria-current={here ? "page" : undefined}
                    className={cx("flex h-8 items-center gap-2.5 rounded-md px-2 text-[13px] pointer-coarse:h-11", here ? "bg-hover font-medium text-ink" : "text-soft hover:bg-hover hover:text-ink")}>
                    <Icon size={15} aria-hidden />{label}
                  </Link>
                );
              })}
            </nav>
            <div className="mt-3 flex items-center justify-between px-1">
              <Button look="quiet" className="px-1" onClick={() => request("DELETE", "/session").finally(() => set("out"))}>Sign out</Button>
              <Theme />
            </div>
          </div>
        </aside>
        <main id="main" tabIndex={-1} className="mx-auto w-full max-w-6xl px-5 py-7 outline-none md:px-8">{children}</main>
      </div>
    </NoteProvider>
  );
}

function Theme() {
  const [dark, setDark] = useState(false);
  useEffect(() => {
    const t = document.documentElement.dataset.theme;
    setDark(t ? t === "dark" : matchMedia("(prefers-color-scheme: dark)").matches);
  }, []);
  const flip = () => {
    const next = dark ? "light" : "dark";
    document.documentElement.dataset.theme = next;
    try {
      localStorage.setItem("easydb-theme", next);
    } catch {
      // Private windows may refuse storage. The theme still changes for this visit.
    }
    setDark(!dark);
  };
  return <IconButton label={dark ? "Use light theme" : "Use dark theme"} onClick={flip}>{dark ? <Sun size={15} /> : <Moon size={15} />}</IconButton>;
}

function SignIn({ done }: { done: () => void }) {
  const [key, setKey] = useState("");
  const { busy, error, go } = useAction(async () => {
    await request("POST", "/session", { key });
    done();
  });
  return (
    <main className="mx-auto mt-[18vh] w-[min(24rem,calc(100vw-2.5rem))]">
      <h1 className="text-2xl font-semibold tracking-tight">Sign in to EasyDB</h1>
      <form className="mt-6 grid gap-4" onSubmit={(e) => { e.preventDefault(); void go(); }}>
        <Labelled label="Admin key" note={<>On your own computer you need no key: run <code className="font-mono">easydb open</code> in the database&apos;s folder. To make a new key, run <code className="font-mono">easydb keys create me --admin</code></>}>
          {(id) => <Input id={id} type="password" name="key" autoComplete="current-password" value={key} onChange={(e) => setKey(e.target.value)} autoFocus required className="font-mono" />}
        </Labelled>
        <Problem error={error} />
        <Button type="submit" look="primary" busy={busy}>Sign in</Button>
      </form>
    </main>
  );
}
