"use client";
import { Plus, X } from "lucide-react";
import { useRouter } from "next/navigation";
import { useState } from "react";
import { api, tidy, typeNames, type FieldType } from "@/lib/api";
import { Button, cx, Dialog, IconButton, Input, Labelled, Problem, Select, useAction } from "./ui";
import { types } from "./schema";

type Column = { key: number; name: string; type: FieldType; required?: boolean };
/** Starting points. They only fill in this form; everything can be changed before it is created. */
const starts: Record<string, [string, FieldType, boolean?][]> = {
  Empty: [["name", "string"]],
  Customers: [["name", "string", true], ["phone", "string"], ["email", "string"], ["city", "string"], ["notes", "string"]],
  Products: [["name", "string", true], ["price", "number", true], ["stock", "number"], ["available", "boolean"]],
  Orders: [["customer", "string", true], ["item", "string", true], ["amount", "number", true], ["paid", "boolean"], ["date", "date"]],
  Bookings: [["name", "string", true], ["phone", "string"], ["day", "date", true], ["time", "string"], ["guests", "number"]],
};
let next = 0;
const columns = (start: string): Column[] => starts[start].map(([name, type, required]) => ({ key: next++, name, type, required }));

export function NewTable({ onClose }: { onClose: () => void }) {
  const [name, setName] = useState("");
  const [start, setStart] = useState("Empty");
  const [list, setList] = useState(() => columns("Empty"));
  const router = useRouter();
  const change = (key: number, part: Partial<Column>) => setList(list.map((c) => (c.key === key ? { ...c, ...part } : c)));
  const { busy, error, go } = useAction(async () => {
    const table = tidy(name);
    if (!/^[A-Za-z][\w-]{0,63}$/.test(table)) throw new Error("Start the table name with an English letter, then use letters, numbers, - and _");
    const fields = list.filter((c) => c.name.trim()).map(({ name, type, required }) => ({ name: tidy(name), type, required: !!required }));
    const twice = fields.find((f, i) => fields.some((g, j) => j < i && g.name === f.name));
    if (twice) throw new Error(`There are two columns named ${twice.name}`);
    await api("POST", "/collections", { name: table, fields });
    router.push(`/table?c=${encodeURIComponent(table)}`);
  });
  return (
    <Dialog title="New table" onClose={onClose}>
      <form className="grid gap-5" onSubmit={(e) => { e.preventDefault(); void go(); }}>
        <fieldset>
          <legend className="mb-1.5 text-[13px] font-medium">Start from</legend>
          <div className="flex flex-wrap gap-1.5">
            {Object.keys(starts).map((s) => (
              <button key={s} type="button" aria-pressed={start === s} onClick={() => { if (!name || name === start.toLowerCase()) setName(s === "Empty" ? "" : s.toLowerCase()); setStart(s); setList(columns(s)); }}
                className={cx("h-8 rounded-md border px-3 text-[13px] pointer-coarse:h-11", start === s ? "border-ink bg-hover font-medium" : "border-line hover:bg-hover")}>{s}</button>
            ))}
          </div>
        </fieldset>
        <Labelled label="Table name">{(id) => <Input id={id} value={name} onChange={(e) => setName(e.target.value)} placeholder="customers" autoFocus required />}</Labelled>
        <fieldset className="grid gap-2">
          <legend className="mb-1.5 text-[13px] font-medium">Columns</legend>
          {list.map((c, i) => (
            <div key={c.key} className="flex items-center gap-2">
              <Input aria-label={`Column ${i + 1} name`} placeholder="Column name" value={c.name} onChange={(e) => change(c.key, { name: e.target.value })} />
              <Select aria-label={`Column ${i + 1} type`} className="w-32! shrink-0" value={c.type} onChange={(e) => change(c.key, { type: e.target.value as FieldType })}>{types.map((t) => <option key={t} value={t}>{typeNames[t]}</option>)}</Select>
              <label className="flex shrink-0 items-center gap-1.5 text-xs text-soft pointer-coarse:py-3"><input type="checkbox" aria-label={`Column ${i + 1} must be filled`} className="size-4 accent-ink" checked={!!c.required} onChange={(e) => change(c.key, { required: e.target.checked })} />Must fill</label>
              <IconButton label={`Remove column ${i + 1}`} onClick={() => setList(list.filter((x) => x !== c))}><X size={14} /></IconButton>
            </div>
          ))}
          <div><Button look="quiet" className="-ml-2" onClick={() => setList([...list, { key: next++, name: "", type: "string" }])}><Plus size={14} />Add column</Button></div>
        </fieldset>
        <Problem error={error} />
        <div className="flex justify-end gap-2"><Button onClick={onClose}>Cancel</Button><Button type="submit" look="primary" busy={busy}>Create table</Button></div>
      </form>
    </Dialog>
  );
}
