"use client";
import { useState } from "react";
import { api, useData, type Json } from "@/lib/api";
import { Button, control, Head, Input, Labelled, Loading, Problem, useAction, useNote } from "@/components/ui";

type Config = { dataDir: string; host: string; apiPort: number; dashboardPort: number; cacheMb: number; maxBodyMb: number; maxRows: number; queryTimeoutMs: number; rateLimitPerMinute: number; allowedOrigins: string[] };

export default function Settings() {
  const { data, error, loading, reload } = useData(() => api<Config>("GET", "/settings"), []);
  return (
    <>
      <Head title="Settings" />
      <Problem error={error} retry={reload} />
      {!data && loading && <Loading />}
      {data && (
        <div className="grid max-w-2xl gap-10">
          <Live config={data} saved={reload} />
          <section className="grid gap-3">
            <h2 className="text-[15px] font-semibold">Set in easydb.json</h2>
            <p className="text-[13px] text-soft">Edit the file and restart EasyDB to change these.</p>
            <dl className="text-[13px]">
              {([["Address", data.host], ["API port", data.apiPort], ["Dashboard port", data.dashboardPort], ["Data folder", data.dataDir], ["Memory for recently used data", `${data.cacheMb} MB`], ["Largest request", `${data.maxBodyMb} MB`], ["Most records in one answer", data.maxRows], ["Slow queries stop after", `${data.queryTimeoutMs / 1000} seconds`]] as [string, string | number][]).map(([k, v]) => (
                <div key={k} className="flex justify-between gap-6 border-b border-line py-2"><dt className="text-soft">{k}</dt><dd className="break-all text-right">{v}</dd></div>
              ))}
            </dl>
          </section>
        </div>
      )}
    </>
  );
}

function Live({ config, saved }: { config: Config; saved: () => void }) {
  const [rate, setRate] = useState(String(config.rateLimitPerMinute));
  const [origins, setOrigins] = useState(config.allowedOrigins.join("\n"));
  const note = useNote();
  const { busy, error, go } = useAction(async () => {
    const body: Json = { rateLimitPerMinute: Number(rate), allowedOrigins: origins.split("\n").map((o) => o.trim()).filter(Boolean) };
    await api("PATCH", "/settings", body);
    note("Settings saved");
    saved();
  });
  return (
    <form className="grid gap-5" onSubmit={(e) => { e.preventDefault(); void go(); }}>
      <Labelled label="Requests per minute for each key" note="A key that goes over this waits. It protects the database from a runaway script.">{(id) => <Input id={id} type="number" min={1} required className="w-40!" value={rate} onChange={(e) => setRate(e.target.value)} />}</Labelled>
      <Labelled label="Websites that may call the API from a browser" note="One per line, such as https://example.com. Leave this empty when your own server talks to EasyDB, which is safer.">
        {(id) => <textarea id={id} rows={3} spellCheck={false} className={`${control} h-auto! py-2 font-mono`} value={origins} onChange={(e) => setOrigins(e.target.value)} />}
      </Labelled>
      <Problem error={error} />
      <div><Button type="submit" look="primary" busy={busy}>Save settings</Button></div>
    </form>
  );
}
