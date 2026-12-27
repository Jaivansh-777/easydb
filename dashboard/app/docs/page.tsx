"use client";
import { useState } from "react";
import { QueryText } from "@/components/query-text";
import { CopyButton, Head } from "@/components/ui";
import { useCollections } from "@/lib/api";

const queries: [string, string[]][] = [
  ["Read", ["show all customers", "show the first 10 orders", "show name and city from customers", "count orders where paid is true"]],
  ["Filter", ['find customers where city is "Sirsa"', "find customers where age is between 18 and 30", 'find customers where name starts with "ra" or tags contains "vip"', "find customers where email is empty", 'find orders where created is after "2026-01-01"']],
  ["Order and page", ["show customers sorted by name", "show orders sorted by total descending limit 20 offset 40"]],
  ["Change", ['add customer with name "Rahul" and city "Sirsa"', 'update customer where id is "123" set status to "active"', 'delete customer where id is "123"', "update all customers set checked to true"]],
];

export default function Docs() {
  const name = useCollections().data?.[0]?.name ?? "customers";
  // The dashboard and the API can sit on different ports, so this is an example to adjust.
  const code = `import { EasyDB } from "@easydb/client";

const db = new EasyDB({
  url: "http://127.0.0.1:8081",
  apiKey: process.env.EASYDB_API_KEY,
});

const ${name.replaceAll("-", "_")} = db.collection("${name}");
await ${name.replaceAll("-", "_")}.add({ name: "Rahul", city: "Sirsa" });
const list = await ${name.replaceAll("-", "_")}.where("city", "is", "Sirsa").get();`;
  return (
    <>
      <Head title="Documentation" note="The short version. The docs folder of the project has the full guides." />
      <div className="grid max-w-3xl gap-10">
        <section className="grid gap-5">
          <h2 className="text-[15px] font-semibold">Asking in plain words</h2>
          {queries.map(([title, list]) => (
            <div key={title} className="grid gap-2">
              <h3 className="text-[13px] font-medium text-soft">{title}</h3>
              <ul className="divide-y divide-line rounded-md border border-line">{list.map((q) => <li key={q} className="break-words px-4 py-2 font-mono text-[13px]"><QueryText text={q} /></li>)}</ul>
            </div>
          ))}
          <p className="text-[13px] text-soft">Text goes in quotes. Numbers, true, false and null do not. <span className="text-ink">customer</span> and <span className="text-ink">customers</span> mean the same collection.</p>
        </section>
        <section className="grid gap-3">
          <div className="flex items-center justify-between"><h2 className="text-[15px] font-semibold">From JavaScript, on your server</h2><CopyButton text={code} /></div>
          <pre tabIndex={0} className="overflow-x-auto rounded-md border border-line bg-side p-4 font-mono text-[13px] leading-6">{code}</pre>
        </section>
        <section className="grid gap-2 text-[13px] leading-6">
          <h2 className="text-[15px] font-semibold">Using EasyDB behind a website</h2>
          <p className="max-w-[65ch]">Visitors talk to your website. Your website&apos;s server talks to EasyDB with a key that can only do what that site needs. A contact form needs a key with <span className="font-mono">create</span> on one collection and nothing else. Never put a key inside a page.</p>
        </section>
      </div>
    </>
  );
}
