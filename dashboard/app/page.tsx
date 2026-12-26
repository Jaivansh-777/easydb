"use client";
import Link from "next/link";
import { useState } from "react";
import { NewTable } from "@/components/new-table";
import { api, bytes, plural, useCollections, useData, when, type Status } from "@/lib/api";
import { Button, Empty, Head, Loading, Problem, Table, Tag, td, th } from "@/components/ui";

const uptime = (s: number) => (s < 60 ? `${s} seconds` : s < 3600 ? `${Math.floor(s / 60)} minutes` : s < 86400 ? `${Math.floor(s / 3600)} hours` : `${Math.floor(s / 86400)} days`);

export default function Overview() {
  const status = useData(() => api<Status>("GET", "/status"), []);
  const list = useCollections();
  const s = status.data;
  const [adding, setAdding] = useState(false);
  return (
    <>
      <Head title="Overview" />
      <div className="grid gap-8">
        <Problem error={status.error} retry={status.reload} />
        {s?.writesStopped && <Problem error={{ message: "A disk error stopped all writes", hint: "Reading still works. Check the disk, then restart EasyDB" }} />}
        {!s && status.loading && <Loading rows={2} />}
        {s && (
          <dl className="grid grid-cols-2 gap-px overflow-hidden rounded-md border border-line bg-line lg:grid-cols-4">
            {[
              ["Rows", s.records.toLocaleString("en"), `in ${plural(s.collections, "table")}`],
              ["Data on disk", bytes(s.dataBytes), `${bytes(s.freeBytes)} free for reuse`],
              ["Requests", s.requests.toLocaleString("en"), `since start, ${uptime(s.uptimeSeconds)} ago`],
              ["API keys", String(s.keys), `EasyDB ${s.version}`],
            ].map(([label, value, note]) => (
              <div key={label} className="bg-raised px-4 py-3.5">
                <dt className="text-xs text-soft">{label}</dt>
                <dd className="mt-1 text-xl font-semibold tabular-nums tracking-tight">{value}</dd>
                <dd className="text-xs text-soft">{note}</dd>
              </div>
            ))}
          </dl>
        )}
        <section className="grid gap-3">
          <div className="flex items-center justify-between"><h2 className="text-[15px] font-semibold">Tables</h2>{!!list.data?.length && <Button onClick={() => setAdding(true)}>New table</Button>}</div>
          <Problem error={list.error} retry={list.reload} />
          {!list.data && list.loading && <Loading />}
          {list.data?.length === 0 && (
            <Empty title="Create your first table" action={<Button look="primary" onClick={() => setAdding(true)}>New table</Button>}>
              A table holds one kind of thing, such as customers or orders. Pick a ready-made one or choose your own columns.
            </Empty>
          )}
          {!!list.data?.length && (
            <Table label="Tables">
              <thead><tr><th className={th}>Name</th><th className={th}>Rows</th><th className={th}>Columns</th><th className={th}>Created</th></tr></thead>
              <tbody>
                {list.data.map((c) => (
                  <tr key={c.name} className="hover:bg-hover">
                    <td className={td}><Link className="font-medium underline-offset-4 hover:underline" href={`/table?c=${encodeURIComponent(c.name)}`}>{c.name}</Link></td>
                    <td className={`${td} tabular-nums`}>{c.records.toLocaleString("en")}</td>
                    <td className={td}>{c.fields.length ? plural(c.fields.length, "column") : <span className="text-soft">Flexible</span>} {c.strict && <Tag>strict</Tag>}</td>
                    <td className={`${td} whitespace-nowrap text-soft`}>{when(c.createdAt)}</td>
                  </tr>
                ))}
              </tbody>
            </Table>
          )}
        </section>
      </div>
      {adding && <NewTable onClose={() => setAdding(false)} />}
    </>
  );
}
