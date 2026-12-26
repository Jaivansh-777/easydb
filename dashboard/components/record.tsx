"use client";
import { Plus, X } from "lucide-react";
import { useState } from "react";
import { api, at, parse, text, typeNames, typeOf, type Collection, type FieldType, type Json, type Row } from "@/lib/api";
import { Button, Confirm, control, Dialog, IconButton, Input, Problem, Select, Tag, useAction } from "./ui";
import { types } from "./schema";

type Line = { key: number; name: string; type: FieldType; input: string; empty: boolean; fixed: boolean; required: boolean; preset: boolean };
const editText = (v: Json | undefined) => (typeOf(v) === "array" || typeOf(v) === "object" ? JSON.stringify(v, null, 2) : text(v));

export function ValueInput({ type, value, onChange, label, pick, ...rest }: { /** Shows a calendar for plain dates. A date with a time needs text. */ pick?: boolean; type: FieldType; value: string; onChange: (v: string) => void; label: string; autoFocus?: boolean; onKeyDown?: React.KeyboardEventHandler; onBlur?: () => void; placeholder?: string }) {
  if (type === "boolean")
    return <Select aria-label={label} value={value} onChange={(e) => onChange(e.target.value)} {...rest}><option value="">empty</option><option value="true">Yes</option><option value="false">No</option></Select>;
  if (type === "array" || type === "object")
    return <textarea aria-label={label} rows={Math.min(8, value.split("\n").length + 1)} spellCheck={false} value={value} onChange={(e) => onChange(e.target.value)} {...rest} className={`${control} h-auto! py-1.5 font-mono text-xs`} />;
  if (type === "date" && pick && /^(\d{4}-\d\d-\d\d)?$/.test(value)) return <Input type="date" aria-label={label} value={value} onChange={(e) => onChange(e.target.value)} {...rest} />;
  return <Input aria-label={label} inputMode={type === "number" ? "decimal" : undefined} placeholder={type === "date" ? "2026-01-31" : undefined} value={value} onChange={(e) => onChange(e.target.value)} {...rest} />;
}

/** Views, edits, creates and deletes one record. Only fields that changed are sent. */
export function RecordPanel({ collection, record, onClose, saved }: { collection: Collection; record: Row | null; onClose: () => void; saved: (message: string) => void }) {
  const [lines, setLines] = useState<Line[]>(() => {
    const extra = Object.keys(record ?? {}).filter((k) => k !== "id" && !collection.fields.some((f) => f.name === k));
    const line = (name: string, i: number): Line => {
      const f = collection.fields.find((x) => x.name === name);
      const v = record?.[name];
      const actual = typeOf(v);
      const type = f && f.type !== "any" ? f.type : actual === "null" ? "string" : actual;
      return { key: i, name, type, input: editText(v), empty: v === undefined || v === null, fixed: !!f && f.type !== "any", required: !!f?.required, preset: !!f && f.default !== null };
    };
    return [...collection.fields.map((f) => f.name), ...extra].map(line);
  });
  const [removed, setRemoved] = useState<string[]>([]);
  const [asking, setAsking] = useState(false);
  const change = (key: number, part: Partial<Line>) => setLines((l) => l.map((x) => (x.key === key ? { ...x, ...part } : x)));

  const save = useAction(async () => {
    const values: Row = {};
    for (const l of lines) {
      const name = l.name.trim();
      if (!name) {
        if (l.empty) continue;
        throw new Error("Give every column a name");
      }
      if (name in values) throw new Error(`${name} is listed twice`);
      if (name === "id") throw new Error("Every row already has an id");
      let v: Json;
      try {
        v = l.empty ? null : parse(l.input, l.type);
      } catch (e) {
        throw new Error(`${name}: ${(e as Error).message}`);
      }
      const before = record?.[name];
      if (record ? JSON.stringify(before ?? null) === JSON.stringify(v) : l.empty) continue;
      values[name] = v;
    }
    if (!record) {
      await api("POST", at(collection.name, "/records"), values);
      return saved("Row added");
    }
    const unset = removed.filter((n) => !(n in values));
    if (Object.keys(values).length || unset.length) await api("PATCH", at(collection.name, `/records/${encodeURIComponent(String(record.id))}`), { set: values, unset });
    saved("Row saved");
  });

  return (
    <>
      <Dialog side title={record ? "Row" : `New row in ${collection.name}`} onClose={onClose}>
        <form className="grid gap-4" onSubmit={(e) => { e.preventDefault(); void save.go(); }}>
          {record && <div className="grid gap-1"><span className="text-xs text-soft">id</span><code className="break-all font-mono text-[13px]">{String(record.id)}</code></div>}
          {lines.map((l) => (
            <div key={l.key} className="grid gap-1.5">
              <div className="flex items-center gap-2">
                {collection.fields.some((f) => f.name === l.name) || (record && l.name in record)
                  ? <span className="flex-1 truncate text-[13px] font-medium">{l.name}{l.required && <span className="font-normal text-soft"> must fill</span>}</span>
                  : <Input aria-label="Column name" placeholder="Column name" value={l.name} onChange={(e) => change(l.key, { name: e.target.value })} />}
                {l.fixed ? <Tag>{typeNames[l.type]}</Tag> : (
                  <Select aria-label={`Type of ${l.name || "new field"}`} className="w-28!" value={l.type} onChange={(e) => change(l.key, { type: e.target.value as FieldType })}>
                    {types.filter((t) => t !== "any").map((t) => <option key={t} value={t}>{typeNames[t]}</option>)}
                  </Select>
                )}
                {!collection.fields.some((f) => f.name === l.name) && (
                  <IconButton label={`Remove ${l.name || "field"}`} onClick={() => { setLines(lines.filter((x) => x !== l)); if (record && l.name in record) setRemoved([...removed, l.name]); }}><X size={14} /></IconButton>
                )}
              </div>
              <ValueInput type={l.type} label={l.name || "Value"} value={l.input} onChange={(input) => change(l.key, { input, empty: input === "" && l.type !== "string" })} placeholder={l.empty ? (!record && l.preset ? "default" : "empty") : undefined} />
            </div>
          ))}
          <div><Button look="quiet" className="-ml-2" onClick={() => setLines([...lines, { key: Math.max(-1, ...lines.map((l) => l.key)) + 1, name: "", type: "string", input: "", empty: true, fixed: false, required: false, preset: false }])}><Plus size={14} />Add another column</Button></div>
          <Problem error={save.error} />
          <div className="flex justify-between gap-2 border-t border-line pt-4">
            {record ? <Button look="danger" onClick={() => setAsking(true)}>Delete</Button> : <span />}
            <Button type="submit" look="primary" busy={save.busy}>{record ? "Save changes" : "Add row"}</Button>
          </div>
        </form>
      </Dialog>
      {asking && record && (
        <Confirm title="Delete this row?" action="Delete row" onClose={() => setAsking(false)} run={async () => { await api("DELETE", at(collection.name, `/records/${encodeURIComponent(String(record.id))}`)); saved("Row deleted"); }}>
          This cannot be undone.
        </Confirm>
      )}
    </>
  );
}
