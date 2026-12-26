"use client";
import Link from "next/link";
import { useRouter } from "next/navigation";
import { useState } from "react";
import { api, plural, useCollections } from "@/lib/api";
import { Button, Dialog, Empty, Head, Input, Labelled, Loading, Problem, Tag, useAction } from "@/components/ui";

export default function Collections() {
  const { data, error, loading, reload } = useCollections();
  const [adding, setAdding] = useState(false);
  const create = <Button look="primary" onClick={() => setAdding(true)}>Create collection</Button>;
  return (
    <>
      <Head title="Collections" note="Each collection holds one kind of thing.">{!!data?.length && create}</Head>
      <Problem error={error} retry={reload} />
      {!data && loading && <Loading />}
      {data?.length === 0 && <Empty title="No collections yet" action={create}>Create one here, or write a query such as <code className="font-mono text-ink">add customer with name &quot;Rahul&quot;</code> in the playground.</Empty>}
      {!!data?.length && (
        <ul className="divide-y divide-line rounded-md border border-line">
          {data.map((c) => (
            <li key={c.name}>
              <Link href={`/table?c=${encodeURIComponent(c.name)}`} className="flex flex-wrap items-center justify-between gap-x-6 gap-y-1 px-4 py-3 hover:bg-hover">
                <span className="font-medium">{c.name} {c.strict && <Tag>strict</Tag>}</span>
                <span className="text-[13px] tabular-nums text-soft">{plural(c.records, "record")}, {c.fields.length ? c.fields.map((f) => f.name).slice(0, 5).join(", ") + (c.fields.length > 5 ? ` and ${c.fields.length - 5} more` : "") : "no schema"}</span>
              </Link>
            </li>
          ))}
        </ul>
      )}
      {adding && <Create onClose={() => setAdding(false)} />}
    </>
  );
}

function Create({ onClose }: { onClose: () => void }) {
  const [name, setName] = useState("");
  const router = useRouter();
  const { busy, error, go } = useAction(async () => {
    await api("POST", "/collections", { name: name.trim() });
    router.push(`/table?c=${encodeURIComponent(name.trim())}`);
  });
  return (
    <Dialog title="Create a collection" onClose={onClose}>
      <form className="grid gap-4" onSubmit={(e) => { e.preventDefault(); void go(); }}>
        <Labelled label="Name" note="Usually a plural, such as customers. Letters, numbers, - and _ are allowed.">{(id) => <Input id={id} value={name} onChange={(e) => setName(e.target.value)} autoFocus required />}</Labelled>
        <Problem error={error} />
        <div className="flex justify-end gap-2"><Button onClick={onClose}>Cancel</Button><Button type="submit" look="primary" busy={busy}>Create</Button></div>
      </form>
    </Dialog>
  );
}
