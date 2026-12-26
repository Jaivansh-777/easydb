"use client";
import { ArrowDown, ArrowUp, ChevronLeft, ChevronRight, PanelRight, RefreshCw, X } from "lucide-react";
import Link from "next/link";
import { useRouter, useSearchParams } from "next/navigation";
import { Suspense, useEffect, useState } from "react";
import { api, at, parse, plural, text, typeOf, useData, type Collection, type FieldType, type Json, type Result, type Row } from "@/lib/api";
import { RecordPanel, ValueInput } from "@/components/record";
import { SchemaEditor } from "@/components/schema";
import { Button, Confirm, cx, Empty, Head, IconButton, Input, Loading, Problem, Select, Tag, td, useAction, useNote } from "@/components/ui";

const SIZE = 50;
const ops = ["is", "is not", "contains", "starts with", ">", ">=", "<", "<=", "is empty", "is not empty"] as const;
type Filter = { field: string; op: (typeof ops)[number]; value: string };

export default function Page() {
  return <Suspense fallback={<Loading />}><Opened /></Suspense>;
}

function Opened() {
  const name = useSearchParams().get("c") ?? "";
  const [tab, setTab] = useState<"records" | "schema">("records");
  const [dropping, setDropping] = useState(false);
  const router = useRouter();
  const info = useData(() => api<Collection>("GET", at(name)), [name]);
  const c = info.data;
  if (!c) return info.error ? <div className="grid gap-4"><Problem error={info.error} retry={info.reload} /><Link href="/collections" className="text-[13px] underline underline-offset-4">All collections</Link></div> : <Loading />;
  return (
    <>
      <Head title={c.name} note={plural(c.records, "record")}>
        <div role="tablist" aria-label="View" className="flex rounded-md border border-line p-0.5">
          {(["records", "schema"] as const).map((t) => (
            <button key={t} type="button" role="tab" aria-selected={tab === t} onClick={() => setTab(t)} className={cx("h-7 rounded px-3 text-[13px] capitalize pointer-coarse:h-11", tab === t ? "bg-hover font-medium" : "text-soft hover:text-ink")}>{t}</button>
          ))}
        </div>
        {tab === "schema" && <Button look="danger" onClick={() => setDropping(true)}>Delete collection</Button>}
      </Head>
      {tab === "records" ? <Records key={c.name} collection={c} changed={info.reload} /> : <SchemaEditor collection={c} changed={info.reload} />}
      {dropping && (
        <Confirm title={`Delete ${c.name}?`} action="Delete collection" word={c.name} onClose={() => setDropping(false)} run={async () => { await api("DELETE", at(c.name)); router.push("/collections"); }}>
          This deletes {plural(c.records, "record")} and the schema. Only a backup can bring them back.
        </Confirm>
      )}
    </>
  );
}

function Records({ collection: c, changed }: { collection: Collection; changed: () => void }) {
  const [typed, setTyped] = useState("");
  const [search, setSearch] = useState("");
  const [filters, setFilters] = useState<Filter[]>([]);
  const [sort, setSort] = useState<{ field: string; direction: "asc" | "desc" } | null>(null);
  const [offset, setOffset] = useState(0);
  const [open, setOpen] = useState<Row | "new" | null>(null);
  const [seen, setSeen] = useState<Record<string, FieldType>>({});
  const note = useNote();

  useEffect(() => {
    const t = setTimeout(() => { setSearch(typed.trim()); setOffset(0); }, 250);
    return () => clearTimeout(t);
  }, [typed]);

  const columns = ["id", ...c.fields.map((f) => f.name), ...Object.keys(seen).filter((k) => !c.fields.some((f) => f.name === k))];
  const kind = (name: string): FieldType => {
    const f = c.fields.find((x) => x.name === name);
    return name === "id" ? "string" : f && f.type !== "any" ? f.type : (seen[name] ?? "string");
  };

  const page = useData(async () => {
    const where: Json[] = filters.map((f) =>
      f.op === "is empty" ? { field: f.field, op: "is", value: null }
        : f.op === "is not empty" ? { field: f.field, op: "is not", value: null }
          : { field: f.field, op: f.op, value: f.op === "contains" && kind(f.field) === "array" ? f.value : f.op === "contains" || f.op === "starts with" ? f.value : parse(f.value, kind(f.field)) });
    if (search) where.push({ or: columns.filter((k) => kind(k) === "string").map((field) => ({ field, op: "contains", value: search })) });
    const [rows, total] = await Promise.all([
      api<Result>("POST", at(c.name, "/query"), { where, sort: sort ? [sort] : [], limit: SIZE, offset, typedDates: true }),
      api<Result>("POST", at(c.name, "/count"), { where }),
    ]);
    // Fields outside the schema become columns once a record that has them is seen.
    setSeen((old) => {
      const next = { ...old };
      for (const r of rows.records!) for (const [k, v] of Object.entries(r)) {
        const t = typeOf(v);
        if (k !== "id" && (!(k in next) || t !== "null")) next[k] = t === "null" ? "string" : t;
      }
      return JSON.stringify(next) === JSON.stringify(old) ? old : next;
    });
    return { rows: rows.records!, total: total.count!, plan: rows.plan!, ms: rows.ms };
  }, [c.name, filters, search, sort, offset]);

  const refresh = (message?: string) => {
    if (message) note(message);
    setOpen(null);
    void page.reload();
    changed();
  };
  const flip = (field: string) => {
    setOffset(0);
    setSort(sort?.field !== field ? { field, direction: "asc" } : sort.direction === "asc" ? { field, direction: "desc" } : null);
  };
  const d = page.data;
  const narrowed = !!search || filters.length > 0;

  return (
    <div className="grid gap-3">
      <div className="flex flex-wrap items-center gap-2">
        <Input type="search" aria-label="Search text fields" placeholder="Search text" className="w-52!" value={typed} onChange={(e) => setTyped(e.target.value)} />
        <AddFilter columns={columns} kind={kind} add={(f) => { setFilters([...filters, f]); setOffset(0); }} />
        <span className="flex-1" />
        <IconButton label="Refresh" onClick={() => refresh()}><RefreshCw size={15} className={page.loading ? "animate-spin" : ""} /></IconButton>
        <Button look="primary" onClick={() => setOpen("new")}>Add record</Button>
      </div>
      {filters.length > 0 && (
        <ul aria-label="Active filters" className="flex flex-wrap gap-2">
          {filters.map((f, i) => (
            <li key={i} className="flex items-center gap-1 rounded-md border border-line pl-2.5 text-[13px]">
              {f.field} <span className="text-soft">{f.op}</span> {f.op.endsWith("empty") ? "" : f.value}
              <IconButton label={`Remove filter on ${f.field}`} className="size-7!" onClick={() => { setFilters(filters.filter((_, j) => j !== i)); setOffset(0); }}><X size={13} /></IconButton>
            </li>
          ))}
        </ul>
      )}
      <Problem error={page.error} retry={page.reload} />
      {!d && page.loading && <Loading rows={8} />}
      {d && d.total === 0 && (narrowed
        ? <Empty title="No records match" action={<Button onClick={() => { setTyped(""); setSearch(""); setFilters([]); }}>Clear search and filters</Button>} />
        : <Empty title="No records yet" action={<Button look="primary" onClick={() => setOpen("new")}>Add the first record</Button>}>Records can also arrive from your website through the JavaScript SDK.</Empty>)}
      {d && d.total > 0 && (
        <>
          <div tabIndex={0} role="region" aria-label={`Records in ${c.name}`} className="relative max-h-[70dvh] overflow-auto rounded-md border border-line">
            <table className="w-full border-separate border-spacing-0 [&_tbody_tr:last-child_td]:border-b-0">
              <thead className="sticky top-0 z-10">
                <tr>
                  <th className="w-9 border-b border-line bg-side"><span className="sr-only">Open</span></th>
                  {columns.map((k) => (
                    <th key={k} aria-sort={sort?.field === k ? (sort.direction === "asc" ? "ascending" : "descending") : "none"} className="border-b border-line bg-side p-0 text-left text-xs font-medium">
                      <button type="button" onClick={() => flip(k)} className="flex h-9 w-full items-center gap-2 whitespace-nowrap px-3 hover:bg-hover">
                        {k} <span className="font-mono text-[11px] font-normal text-soft">{kind(k)}</span>
                        {sort?.field === k && (sort.direction === "asc" ? <ArrowUp size={12} /> : <ArrowDown size={12} />)}
                      </button>
                    </th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {d.rows.map((r) => (
                  <tr key={String(r.id)} className="group hover:bg-hover">
                    <td className="border-b border-line px-0.5"><IconButton label={`Open record ${String(r.id)}`} onClick={() => setOpen(r)}><PanelRight size={14} /></IconButton></td>
                    {columns.map((k) => <Cell key={k} collection={c.name} record={r} field={k} type={kind(k)} saved={() => refresh("Saved")} />)}
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          <div className="flex flex-wrap items-center justify-between gap-2 text-xs text-soft">
            <span className="tabular-nums">{offset + 1} to {offset + d.rows.length} of {d.total.toLocaleString("en")}. {d.plan} in {d.ms} ms. Double-click a value to edit it.</span>
            <span className="flex">
              <IconButton label="Previous page" disabled={offset === 0} onClick={() => setOffset(Math.max(0, offset - SIZE))}><ChevronLeft size={16} /></IconButton>
              <IconButton label="Next page" disabled={offset + d.rows.length >= d.total} onClick={() => setOffset(offset + SIZE)}><ChevronRight size={16} /></IconButton>
            </span>
          </div>
        </>
      )}
      {open && <RecordPanel collection={c} record={open === "new" ? null : open} onClose={() => setOpen(null)} saved={refresh} />}
    </div>
  );
}

function AddFilter({ columns, kind, add }: { columns: string[]; kind: (c: string) => FieldType; add: (f: Filter) => void }) {
  const [f, set] = useState<Filter | null>(null);
  if (!f) return <Button onClick={() => set({ field: columns[1] ?? "id", op: "is", value: "" })}>Filter</Button>;
  const type = kind(f.field);
  const needs = !f.op.endsWith("empty");
  return (
    <form className="flex flex-wrap items-center gap-2" onSubmit={(e) => { e.preventDefault(); add(f); set(null); }}>
      <Select aria-label="Field" className="w-32!" value={f.field} onChange={(e) => set({ ...f, field: e.target.value, value: "" })}>{columns.map((c) => <option key={c}>{c}</option>)}</Select>
      <Select aria-label="Comparison" className="w-28!" value={f.op} onChange={(e) => set({ ...f, op: e.target.value as Filter["op"] })}>{ops.map((o) => <option key={o}>{o}</option>)}</Select>
      {needs && <span className="w-36"><ValueInput autoFocus label="Value" type={type === "array" || type === "object" ? "string" : type} value={f.value} onChange={(value) => set({ ...f, value })} /></span>}
      <Button type="submit" disabled={needs && f.value === ""}>Apply</Button>
      <IconButton label="Cancel filter" onClick={() => set(null)}><X size={14} /></IconButton>
    </form>
  );
}

function Cell({ collection, record, field, type, saved }: { collection: string; record: Row; field: string; type: FieldType; saved: () => void }) {
  const [input, setInput] = useState<string | null>(null);
  const v = record[field];
  const actual = typeOf(v);
  const use = actual === "null" ? type : actual;
  const { busy, error, go, clear } = useAction(async () => {
    if (input === null || input === text(v)) return setInput(null);
    await api("PATCH", at(collection, `/records/${encodeURIComponent(String(record.id))}`), { set: { [field]: parse(input, use) } });
    setInput(null);
    saved();
  });
  const cancel = () => { setInput(null); clear(); };
  if (input !== null) {
    return (
      <td className="min-w-48 border-b border-line p-1 align-top">
        <div aria-busy={busy} className="flex items-start gap-1" onKeyDown={(e) => { if (e.key === "Escape") cancel(); if (e.key === "Enter" && !(e.target instanceof HTMLTextAreaElement && e.shiftKey)) { e.preventDefault(); void go(); } }}>
          <ValueInput autoFocus type={use} label={`${field}`} value={input} onChange={setInput} />
          <Button look="primary" busy={busy} onClick={() => void go()}>Save</Button>
          <IconButton label="Cancel" onClick={cancel}><X size={14} /></IconButton>
        </div>
        {error !== null && <p role="alert" className="max-w-72 px-1 pt-1 text-xs text-bad">{(error as Error).message}</p>}
      </td>
    );
  }
  const fixed = field === "id";
  return (
    <td className={cx(td, "max-w-72 truncate", (fixed || use === "array" || use === "object") && "font-mono text-xs", use === "number" && "tabular-nums")} title={text(v)}
      tabIndex={fixed ? undefined : 0} aria-label={fixed ? undefined : `${field}: ${text(v) || "empty"}. Press Enter to edit`}
      onDoubleClick={fixed ? undefined : () => setInput(text(v))} onKeyDown={(e) => { if (!fixed && e.key === "Enter") { e.preventDefault(); setInput(text(v)); } }}>
      {v === undefined || v === null ? <span className="text-soft">empty</span> : use === "boolean" ? <Tag>{text(v)}</Tag> : text(v)}
    </td>
  );
}
