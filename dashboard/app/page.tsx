"use client";
import Link from "next/link";
import { api, bytes, plural, useCollections, useData, when, type Status } from "@/lib/api";
import { Empty, Head, Loading, Problem, Table, Tag, td, th } from "@/components/ui";

const uptime = (s: number) => (s < 60 ? `${s} seconds` : s < 3600 ? `${Math.floor(s / 60)} minutes` : s < 86400 ? `${Math.floor(s / 3600)} hours` : `${Math.floor(s / 86400)} days`);

export default function Overview() {
  const status = useData(() => api<Status>("GET", "/status"), []);
  const list = useCollections();
  const s = status.data;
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
              ["Records", s.records.toLocaleString("en"), `in ${plural(s.collections, "collection")}`],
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
          <h2 className="text-[15px] font-semibold">Collections</h2>
          <Problem error={list.error} retry={list.reload} />
          {!list.data && list.loading && <Loading />}
          {list.data?.length === 0 && (
            <Empty title="No collections yet" action={<Link href="/collections" className="inline-flex h-8 items-center rounded-md bg-ink px-3 text-[13px] font-medium text-page">Create a collection</Link>}>
              A collection holds one kind of thing, such as customers or orders.
            </Empty>
          )}
          {!!list.data?.length && (
            <Table label="Collections">
              <thead><tr><th className={th}>Name</th><th className={th}>Records</th><th className={th}>Schema</th><th className={th}>Created</th></tr></thead>
              <tbody>
                {list.data.map((c) => (
                  <tr key={c.name} className="hover:bg-hover">
                    <td className={td}><Link className="font-medium underline-offset-4 hover:underline" href={`/table?c=${encodeURIComponent(c.name)}`}>{c.name}</Link></td>
                    <td className={`${td} tabular-nums`}>{c.records.toLocaleString("en")}</td>
                    <td className={td}>{c.fields.length ? plural(c.fields.length, "field") : <span className="text-soft">Flexible</span>} {c.strict && <Tag>strict</Tag>}</td>
                    <td className={`${td} whitespace-nowrap text-soft`}>{when(c.createdAt)}</td>
                  </tr>
                ))}
              </tbody>
            </Table>
          )}
        </section>
      </div>
    </>
  );
}
