"use client";
import Link from "next/link";
import { useState } from "react";
import { plural, useCollections } from "@/lib/api";
import { NewTable } from "@/components/new-table";
import { Button, Empty, Head, Loading, Problem, Tag } from "@/components/ui";

export default function Collections() {
  const { data, error, loading, reload } = useCollections();
  const [adding, setAdding] = useState(false);
  const create = <Button look="primary" onClick={() => setAdding(true)}>New table</Button>;
  return (
    <>
      <Head title="Tables" note="Each table holds one kind of thing, such as customers. In queries and code a table is called a collection.">{!!data?.length && create}</Head>
      <Problem error={error} retry={reload} />
      {!data && loading && <Loading />}
      {data?.length === 0 && <Empty title="No tables yet" action={create}>Create one here, or write a query such as <code className="font-mono text-ink">add customer with name &quot;Rahul&quot;</code> in the playground.</Empty>}
      {!!data?.length && (
        <ul className="divide-y divide-line rounded-md border border-line">
          {data.map((c) => (
            <li key={c.name}>
              <Link href={`/table?c=${encodeURIComponent(c.name)}`} className="flex flex-wrap items-center justify-between gap-x-6 gap-y-1 px-4 py-3 hover:bg-hover">
                <span className="font-medium">{c.name} {c.strict && <Tag>strict</Tag>}</span>
                <span className="text-[13px] tabular-nums text-soft">{plural(c.records, "row")}, {c.fields.length ? c.fields.map((f) => f.name).slice(0, 5).join(", ") + (c.fields.length > 5 ? ` and ${c.fields.length - 5} more` : "") : "any columns"}</span>
              </Link>
            </li>
          ))}
        </ul>
      )}
      {adding && <NewTable onClose={() => setAdding(false)} />}
    </>
  );
}
