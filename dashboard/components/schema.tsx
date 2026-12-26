"use client";
import { useState } from "react";
import { api, at, parse, text, tidy, typeNames, yesNo, type Collection, type Field, type FieldType, type Json } from "@/lib/api";
import { Button, Confirm, Dialog, Empty, Input, Labelled, Problem, Select, Table, Tag, td, th, Tick, useAction, useNote } from "./ui";

export const types: FieldType[] = ["any", "string", "number", "boolean", "date", "array", "object"];

export function SchemaEditor({ collection: c, changed }: { collection: Collection; changed: () => void }) {
  const [edit, setEdit] = useState<Field | "new" | null>(null);
  const [remove, setRemove] = useState<string | null>(null);
  const note = useNote();
  const strict = useAction(async (on: boolean) => {
    await api("PATCH", at(c.name), { strict: on });
    changed();
  });
  return (
    <div className="grid gap-5">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <Tick label="Only accept columns listed here" note="Turn this on once the columns are complete. It catches spelling mistakes from code." checked={c.strict} disabled={strict.busy} onChange={(e) => void strict.go(e.target.checked)} />
        <Button look="primary" onClick={() => setEdit("new")}>Add column</Button>
      </div>
      <Problem error={strict.error} />
      {c.fields.length === 0 ? (
        <Empty title="No fixed columns">Rows can hold anything. Add a column here to give it a type, make it required, or search it faster.</Empty>
      ) : (
        <Table label="Columns">
          <thead><tr><th className={th}>Column</th><th className={th}>Type</th><th className={th}>Rules</th><th className={th}>Default</th><th className={th}><span className="sr-only">Actions</span></th></tr></thead>
          <tbody>
            {c.fields.map((f) => (
              <tr key={f.name}>
                <td className={`${td} font-medium`}>{f.name}</td>
                <td className={td}>{typeNames[f.type]}</td>
                <td className={td}><span className="flex gap-1">{f.required && <Tag>must fill</Tag>}{f.unique ? <Tag>no duplicates</Tag> : f.indexed && <Tag>fast search</Tag>}</span></td>
                <td className={`${td} font-mono text-xs`}>{f.type === "boolean" ? yesNo(text(f.default)) : text(f.default)}</td>
                <td className={`${td} text-right`}><Button look="quiet" onClick={() => setEdit(f)}>Edit</Button><Button look="quiet" onClick={() => setRemove(f.name)}>Remove</Button></td>
              </tr>
            ))}
          </tbody>
        </Table>
      )}
      {edit && <FieldDialog collection={c} field={edit === "new" ? null : edit} onClose={() => setEdit(null)} saved={(name) => { setEdit(null); note(`Saved ${name}`); changed(); }} />}
      {remove && (
        <Confirm title={`Remove the column ${remove}?`} action="Remove column" onClose={() => setRemove(null)} run={async () => { await api("DELETE", at(c.name, `/fields/${encodeURIComponent(remove)}`)); changed(); }}>
          Its type and rules go away. Values already saved in rows are kept and still shown.
        </Confirm>
      )}
    </div>
  );
}

export function FieldDialog({ collection, field, onClose, saved }: { collection: Collection; field: Field | null; onClose: () => void; saved: (name: string) => void }) {
  const [f, set] = useState({ name: field?.name ?? "", type: field?.type ?? ("string" as FieldType), required: field?.required ?? false, unique: field?.unique ?? false, indexed: field?.indexed ?? false, preset: field ? text(field.default) : "" });
  const { busy, error, go } = useAction(async () => {
    if (!field && collection.fields.some((x) => x.name === tidy(f.name))) throw new Error(`There is already a column named ${f.name}`);
    const preset: Json = f.preset === "" ? null : f.type === "date" && f.preset === "now" ? "now" : parse(f.preset, f.type);
    const { name, preset: _, ...rest } = f;
    await api("PUT", at(collection.name, `/fields/${encodeURIComponent(tidy(name))}`), { ...rest, default: preset });
    saved(tidy(name));
  });
  const listy = f.type === "array" || f.type === "object";
  return (
    <Dialog title={field ? `Edit ${field.name}` : "Add a column"} onClose={onClose}>
      <form className="grid gap-4" onSubmit={(e) => { e.preventDefault(); void go(); }}>
        <Labelled label="Name">{(id) => <Input id={id} value={f.name} disabled={!!field} required autoFocus={!field} onChange={(e) => set({ ...f, name: e.target.value })} />}</Labelled>
        <Labelled label="Type">
          {(id) => <Select id={id} value={f.type} onChange={(e) => { const type = e.target.value as FieldType; const l = type === "array" || type === "object"; set({ ...f, type, preset: "", ...(l && { unique: false, indexed: false }) }); }}>{types.map((t) => <option key={t} value={t}>{typeNames[t]}</option>)}</Select>}
        </Labelled>
        <Tick label="Must be filled" note="Rows without it are refused" checked={f.required} onChange={(e) => set({ ...f, required: e.target.checked })} />
        <Tick label="No duplicates" note="No two rows can have the same value, for example an email address" checked={f.unique} disabled={listy} onChange={(e) => set({ ...f, unique: e.target.checked })} />
        <Tick label="Fast search" note="Speeds up filtering and sorting by this column in big tables" checked={f.indexed || f.unique} disabled={listy || f.unique} onChange={(e) => set({ ...f, indexed: e.target.checked })} />
        <Labelled label="Start value (optional)" note={f.type === "date" ? "A date such as 2026-01-31, or now for the time a row is added" : "Used when a new row leaves this column empty"}>
          {(id) => f.type === "boolean"
            ? <Select id={id} value={f.preset} onChange={(e) => set({ ...f, preset: e.target.value })}><option value="">none</option><option value="true">Yes</option><option value="false">No</option></Select>
            : <Input id={id} value={f.preset} onChange={(e) => set({ ...f, preset: e.target.value })} />}
        </Labelled>
        <Problem error={error} />
        <div className="flex justify-end gap-2"><Button onClick={onClose}>Cancel</Button><Button type="submit" look="primary" busy={busy}>Save column</Button></div>
      </form>
    </Dialog>
  );
}
