"use client";
import { useRef, useState } from "react";
import { api, text, typeOf, useCollections, type ApiError, type Result } from "@/lib/api";
import { QueryText } from "@/components/query-text";
import { Button, Head, Problem, Table, td, th, useAction } from "@/components/ui";

function examples(name: string | undefined) {
  const c = name ?? "customers";
  return [
    `show all ${c}`,
    `show the last 5 ${c}`,
    `count ${c}`,
    `find ${c} where name contains "ra" sorted by name`,
    `add ${c} with name "Rahul" and city "Sirsa"`,
    `update ${c} where name is "Rahul" set city to "Hisar"`,
    `delete ${c} where name is "Rahul"`,
  ];
}
const box = "col-start-1 row-start-1 min-h-28 w-full whitespace-pre-wrap break-words p-4 font-mono text-[14px] leading-6";

export default function Playground() {
  const list = useCollections();
  const [q, setQ] = useState("");
  const [result, setResult] = useState<Result | null>(null);
  const [raw, setRaw] = useState(false);
  const area = useRef<HTMLTextAreaElement>(null);
  const { busy, error, go, clear } = useAction(async () => {
    setResult(null);
    setResult(await api<Result>("POST", "/query", { query: q }));
    void list.reload();
  });
  const wrong = (error as ApiError | null)?.position;
  return (
    <>
      <Head title="Playground" note="Ask for data in plain words. Queries run on your real data." />
      <div className="grid gap-5">
        <form onSubmit={(e) => { e.preventDefault(); void go(); }} className="overflow-hidden rounded-md border border-edge/60 bg-raised focus-within:border-ink">
          <div className="grid">
            <pre aria-hidden className={box}><QueryText text={q} error={wrong} />{"\n"}</pre>
            <textarea ref={area} aria-label="Query" autoFocus spellCheck={false} autoCapitalize="off" value={q} placeholder="show all customers"
              onChange={(e) => { setQ(e.target.value); if (error) clear(); }}
              onKeyDown={(e) => { if (e.key === "Enter" && !e.shiftKey) { e.preventDefault(); if (q.trim() && !busy) void go(); } }}
              className={`${box} resize-none overflow-hidden bg-transparent text-transparent caret-ink outline-none selection:bg-edge/40 placeholder:text-soft`} />
          </div>
          <div className="flex items-center justify-between border-t border-line px-3 py-2">
            <span className="text-xs text-soft">Enter runs, Shift+Enter adds a line</span>
            <Button type="submit" look="primary" busy={busy} disabled={!q.trim()}>Run</Button>
          </div>
        </form>
        <div aria-live="polite" className="grid gap-3">
          <Problem error={error} />
          {result && <Answer r={result} raw={raw} setRaw={setRaw} />}
        </div>
        <section className="grid gap-2">
          <h2 className="text-[13px] font-medium text-soft">Examples</h2>
          <ul className="divide-y divide-line rounded-md border border-line">
            {examples(list.data?.[0]?.name).map((e) => (
              <li key={e}><button type="button" onClick={() => { setQ(e); clear(); area.current?.focus(); }} className="w-full px-4 py-2 text-left font-mono text-[13px] hover:bg-hover pointer-coarse:py-3"><QueryText text={e} /></button></li>
            ))}
          </ul>
        </section>
      </div>
    </>
  );
}

function Answer({ r, raw, setRaw }: { r: Result; raw: boolean; setRaw: (v: boolean) => void }) {
  const rows = r.records ?? [];
  const n = (r.count ?? rows.length).toLocaleString("en");
  const word = r.count === 1 || (r.count === undefined && rows.length === 1) ? "record" : "records";
  const title = r.kind === "records" ? `${n} ${word}` : r.kind === "count" ? `${n} ${word} match` : `${r.kind[0].toUpperCase()}${r.kind.slice(1)} ${n} ${word}`;
  const columns = [...new Set(rows.flatMap((x) => Object.keys(x)))];
  return (
    <>
      <div className="flex flex-wrap items-center justify-between gap-2">
        <p className="text-[13px]"><span className="font-medium">{title}</span> <span className="text-soft">in {r.ms} ms{r.plan ? `. ${r.plan}, ${r.scanned} read` : ""}{r.hasMore ? ". More are available: add a limit and offset" : ""}</span></p>
        <Button look="quiet" aria-pressed={raw} onClick={() => setRaw(!raw)}>{raw ? "Show table" : "Show JSON"}</Button>
      </div>
      {raw ? <pre tabIndex={0} className="max-h-[60dvh] overflow-auto rounded-md border border-line p-4 font-mono text-xs leading-5">{JSON.stringify(r.ids ?? r.records ?? r, null, 2)}</pre> : rows.length > 0 && (
        <Table label="Results">
          <thead><tr>{columns.map((c) => <th key={c} className={th}>{c}</th>)}</tr></thead>
          <tbody>{rows.map((x, i) => <tr key={i}>{columns.map((c) => <td key={c} title={text(x[c])} className={`${td} max-w-72 truncate ${c === "id" || typeOf(x[c]) === "object" ? "font-mono text-xs" : ""}`}>{text(x[c])}</td>)}</tr>)}</tbody>
        </Table>
      )}
    </>
  );
}
