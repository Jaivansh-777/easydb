"use client";
import { ArrowDown, ArrowUp, ChevronLeft, ChevronRight, PanelRight, Plus, RefreshCw, Trash2, X } from "lucide-react";
import Link from "next/link";
import { useRouter, useSearchParams } from "next/navigation";
import { Suspense, useEffect, useRef, useState } from "react";
import { api, at, parse, plural, text, typeNames, typeOf, yesNo, useData, type Collection, type FieldType, type Json, type Result, type Row } from "@/lib/api";
import { RecordPanel, ValueInput } from "@/components/record";
import { FieldDialog, SchemaEditor } from "@/components/schema";
import { Button, Confirm, cx, Empty, Head, IconButton, Input, Loading, Problem, Select, Tag, td, useAction, useNote } from "@/components/ui";

const SIZE = 50;
const ops = ["is", "is not", "contains", "starts with", ">", ">=", "<", "<=", "is empty", "is not empty"] as const;
type Filter = { field: string; op: (typeof ops)[number]; value: string };

export default function Page() {
  return <Suspense fallback={<Loading />}><Opened /></Suspense>;
}

function Opened() {
  const name = useSearchParams().get("c") ?? "";
  const [tab, setTab] = useState<"rows" | "columns">("rows");
  const [dropping, setDropping] = useState(false);
  const router = useRouter();
  const info = useData(() => api<Collection>("GET", at(name)), [name]);
  const c = info.data;
  if (!c) return info.error ? <div className="grid gap-4"><Problem error={info.error} retry={info.reload} /><Link href="/collections" className="text-[13px] underline underline-offset-4">All tables</Link></div> : <Loading />;
  return (
    <>
      <Head title={c.name} note={plural(c.records, "row")}>
        <div role="tablist" aria-label="View" className="flex rounded-md border border-line p-0.5">
          {(["rows", "columns"] as const).map((t) => (
            <button key={t} type="button" role="tab" aria-selected={tab === t} onClick={() => setTab(t)} className={cx("h-7 rounded px-3 text-[13px] capitalize pointer-coarse:h-11", tab === t ? "bg-hover font-medium" : "text-soft hover:text-ink")}>{t}</button>
          ))}
        </div>
        {tab === "columns" && <Button look="danger" onClick={() => setDropping(true)}>Delete table</Button>}
      </Head>
      {tab === "rows" ? <Records key={c.name} collection={c} changed={info.reload} /> : <SchemaEditor collection={c} changed={info.reload} />}
      {dropping && (
        <Confirm title={`Delete ${c.name}?`} action="Delete table" word={c.name} onClose={() => setDropping(false)} run={async () => { await api("DELETE", at(c.name)); router.push("/collections"); }}>
          This deletes {plural(c.records, "row")} and all columns. Only a backup can bring them back.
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
  const [column, setColumn] = useState(false);
  const [remove, setRemove] = useState<Row | null>(null);
  const note = useNote();

  useEffect(() => {
    if (typed.trim() === search) return; // nothing new to look for, so stay on this page
    const t = setTimeout(() => { setSearch(typed.trim()); setOffset(0); }, 250);
    return () => clearTimeout(t);
  }, [typed, search]);

  const columns = [...c.fields.map((f) => f.name), ...Object.keys(seen).filter((k) => !c.fields.some((f) => f.name === k)), "id"];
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
    // The last rows of the last page may have been deleted.
    if (!rows.records!.length && offset > 0) setOffset(Math.max(0, Math.ceil(total.count! / SIZE) - 1) * SIZE);
    return { offset, rows: rows.records!, total: total.count!, plan: rows.plan!, ms: rows.ms };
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
        <Input type="search" aria-label="Search text" placeholder="Search text" className="w-52!" value={typed} onChange={(e) => setTyped(e.target.value)} />
        <AddFilter columns={columns} kind={kind} add={(f) => { setFilters([...filters, f]); setOffset(0); }} />
        <span className="flex-1" />
        <IconButton label="Refresh" onClick={() => refresh()}><RefreshCw size={15} className={page.loading ? "animate-spin" : ""} /></IconButton>
        <Button onClick={() => setColumn(true)}><Plus size={14} />Column</Button>
        <Button look="primary" onClick={() => { const first = document.querySelector<HTMLElement>("[data-new-row] :is(input, select, textarea)"); if (first) first.focus(); else setOpen("new"); }}><Plus size={14} />Row</Button>
      </div>
      {filters.length > 0 && (
        <ul aria-label="Active filters" className="flex flex-wrap gap-2">
          {filters.map((f, i) => (
            <li key={i} className="flex items-center gap-1 rounded-md border border-line pl-2.5 text-[13px]">
              {f.field} <span className="text-soft">{f.op}</span> {f.op.endsWith("empty") ? "" : kind(f.field) === "boolean" ? yesNo(f.value) : f.value}
              <IconButton label={`Remove filter on ${f.field}`} className="size-7!" onClick={() => { setFilters(filters.filter((_, j) => j !== i)); setOffset(0); }}><X size={13} /></IconButton>
            </li>
          ))}
        </ul>
      )}
      <Problem error={page.error} retry={page.reload} />
      {!d && page.loading && <Loading rows={8} />}
      {d && d.total === 0 && (narrowed || !c.fields.length) && (narrowed
        ? <Empty title="No rows match" action={<Button onClick={() => { setTyped(""); setSearch(""); setFilters([]); }}>Clear search and filters</Button>} />
        : <Empty title="This table has no columns yet" action={<Button look="primary" onClick={() => setColumn(true)}>Add a column</Button>}>Add columns such as name and phone, then type rows straight into the table.</Empty>)}
      {d && (d.total > 0 || (!narrowed && c.fields.length > 0)) && (
        <>
          <div tabIndex={0} role="region" aria-label={`Rows in ${c.name}`} className="relative max-h-[70dvh] overflow-auto rounded-md border border-line">
            <table className="w-full border-separate border-spacing-0 [&_tbody_tr:last-child_td]:border-b-0">
              <thead className="sticky top-0 z-10">
                <tr>
                  <th className="w-17 border-b border-line bg-side"><span className="sr-only">Actions</span></th>
                  {columns.map((k) => (
                    <th key={k} aria-sort={sort?.field === k ? (sort.direction === "asc" ? "ascending" : "descending") : "none"} className="border-b border-line bg-side p-0 text-left text-xs font-medium">
                      <button type="button" onClick={() => flip(k)} className="flex h-9 w-full items-center gap-2 whitespace-nowrap px-3 hover:bg-hover">
                        {k} <span className="text-[11px] font-normal text-soft">{typeNames[kind(k)]}</span>
                        {sort?.field === k && (sort.direction === "asc" ? <ArrowUp size={12} /> : <ArrowDown size={12} />)}
                      </button>
                    </th>
                  ))}
                  <th className="w-10 border-b border-line bg-side px-0.5"><IconButton label="Add column" onClick={() => setColumn(true)}><Plus size={15} /></IconButton></th>
                </tr>
              </thead>
              <tbody>
                {d.rows.map((r) => (
                  <tr key={String(r.id)} className="group hover:bg-hover">
                    <td className="border-b border-line px-0.5"><span className="flex"><IconButton label={`Open row ${String(r.id)}`} onClick={() => setOpen(r)}><PanelRight size={14} /></IconButton><IconButton label={`Delete row ${String(r.id)}`} onClick={() => setRemove(r)}><Trash2 size={14} /></IconButton></span></td>
                    {columns.map((k) => <Cell key={k} collection={c.name} record={r} field={k} type={kind(k)} saved={() => refresh("Saved")} />)}
                    <td className="border-b border-line" />
                  </tr>
                ))}
                <NewRow key={c.fields.map((f) => f.name + f.type).join()} collection={c} columns={columns} kind={kind} saved={() => refresh("Row added")} />
              </tbody>
            </table>
          </div>
          <div className="flex flex-wrap items-center justify-between gap-2 text-xs text-soft">
            <span className="tabular-nums">{d.total > 0 && `${d.offset + 1} to ${d.offset + d.rows.length} of ${d.total.toLocaleString("en")}. ${d.plan} in ${d.ms} ms. `}Click a value to change it.</span>
            <span className="flex">
              <IconButton label="Previous page" disabled={page.loading || offset === 0} onClick={() => setOffset(Math.max(0, offset - SIZE))}><ChevronLeft size={16} /></IconButton>
              <IconButton label="Next page" disabled={page.loading || offset + d.rows.length >= d.total} onClick={() => setOffset(offset + SIZE)}><ChevronRight size={16} /></IconButton>
            </span>
          </div>
        </>
      )}
      {column && <FieldDialog collection={c} field={null} onClose={() => setColumn(false)} saved={(name) => { setColumn(false); note(`Added ${name}`); changed(); }} />}
      {remove && (
        <Confirm title="Delete this row?" action="Delete row" onClose={() => setRemove(null)} run={async () => { await api("DELETE", at(c.name, `/records/${encodeURIComponent(String(remove.id))}`)); refresh("Row deleted"); }}>
          {columns.slice(0, -1).map((k) => text(remove[k])).filter(Boolean).slice(0, 3).join(", ") || "This row is empty"}. This cannot be undone.
        </Confirm>
      )}
      {open && <RecordPanel collection={c} record={open === "new" ? null : open} onClose={() => setOpen(null)} saved={refresh} />}
    </div>
  );
}

function AddFilter({ columns, kind, add }: { columns: string[]; kind: (c: string) => FieldType; add: (f: Filter) => void }) {
  const [f, set] = useState<Filter | null>(null);
  if (!f) return <Button onClick={() => set({ field: columns[0], op: "is", value: "" })}>Filter</Button>;
  const type = kind(f.field);
  const needs = !f.op.endsWith("empty");
  return (
    <form className="flex flex-wrap items-center gap-2" onSubmit={(e) => { e.preventDefault(); add(f); set(null); }}>
      <Select aria-label="Column" className="w-32!" value={f.field} onChange={(e) => set({ ...f, field: e.target.value, value: "" })}>{columns.map((c) => <option key={c}>{c}</option>)}</Select>
      <Select aria-label="Comparison" className="w-28!" value={f.op} onChange={(e) => set({ ...f, op: e.target.value as Filter["op"] })}>{ops.map((o) => <option key={o}>{o}</option>)}</Select>
      {needs && <span className="w-36"><ValueInput autoFocus label="Value" type={type === "array" || type === "object" ? "string" : type} value={f.value} onChange={(value) => set({ ...f, value })} /></span>}
      <Button type="submit" disabled={needs && f.value === ""}>Apply</Button>
      <IconButton label="Cancel filter" onClick={() => set(null)}><X size={14} /></IconButton>
    </form>
  );
}

/** The last line of the table is always ready for typing. Enter saves it and starts the next one. */
function NewRow({ collection: c, columns, kind, saved }: { collection: Collection; columns: string[]; kind: (c: string) => FieldType; saved: () => void }) {
  const [input, setInput] = useState<Record<string, string>>({});
  const row = useRef<HTMLTableRowElement>(null);
  const names = columns.slice(0, -1);
  const { busy, error, go } = useAction(async () => {
    const values: Row = {};
    for (const k of names) {
      if (!input[k]) continue; // left empty: the start value applies, or nothing is saved
      try {
        values[k] = parse(input[k], kind(k));
      } catch (e) {
        throw new Error(`${k}: ${(e as Error).message}`);
      }
    }
    if (!Object.keys(values).length) throw new Error("Type something in this row first");
    await api("POST", at(c.name, "/records"), values);
    setInput({});
    row.current?.querySelector<HTMLElement>("input, select, textarea")?.focus();
    saved();
  });
  const failed = error as (Error & { hint?: string }) | null;
  return (
    <>
      <tr ref={row} data-new-row aria-label="New row" aria-busy={busy} className="bg-side"
        onKeyDown={(e) => { if (e.key === "Enter" && !e.nativeEvent.isComposing && !(e.target instanceof HTMLButtonElement) && !(e.target instanceof HTMLTextAreaElement && e.shiftKey)) { e.preventDefault(); if (!busy) void go(); } }}>
        <td className="p-1"><Button look="primary" aria-label="Add row" className="w-full px-1.5!" busy={busy} onClick={() => void go()}>Add</Button></td>
        {names.map((k) => {
          const f = c.fields.find((x) => x.name === k);
          return <td key={k} className="min-w-36 p-1"><ValueInput pick type={kind(k)} label={`New ${k}`} value={input[k] ?? ""} placeholder={f && f.default !== null ? "start value" : f?.required ? "must fill" : undefined} onChange={(v) => setInput({ ...input, [k]: v })} /></td>;
        })}
        <td colSpan={2} />
      </tr>
      {failed && <tr className="bg-side"><td colSpan={columns.length + 2} className="px-2 pb-2 text-xs text-bad"><p role="alert">{failed.message}</p></td></tr>}
    </>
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
          <ValueInput autoFocus pick type={use} label={`${field}`} value={input} onChange={setInput} />
          <Button look="primary" busy={busy} onClick={() => void go()}>Save</Button>
          <IconButton label="Cancel" onClick={cancel}><X size={14} /></IconButton>
        </div>
        {error !== null && <p role="alert" className="max-w-72 px-1 pt-1 text-xs text-bad">{(error as Error).message}</p>}
      </td>
    );
  }
  const fixed = field === "id";
  return (
    <td className={cx(td, "max-w-72 truncate", !fixed && "cursor-text", (fixed || use === "array" || use === "object") && "font-mono text-xs", use === "number" && "tabular-nums")} title={text(v)}
      tabIndex={fixed ? undefined : 0} aria-label={fixed ? undefined : `${field}: ${text(v) || "empty"}. Press Enter to change it`}
      onClick={fixed ? undefined : () => setInput(text(v))} onKeyDown={(e) => { if (!fixed && e.key === "Enter") { e.preventDefault(); setInput(text(v)); } }}>
      {v === undefined || v === null ? <span className="text-soft">empty</span> : use === "boolean" ? <Tag>{yesNo(text(v))}</Tag> : text(v)}
    </td>
  );
}
