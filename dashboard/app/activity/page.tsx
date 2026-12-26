"use client";
import { api, bytes, useData, when, type Status } from "@/lib/api";
import { Button, Empty, Head, Loading, Problem, Table, Tag, td, th, useAction } from "@/components/ui";
import { useState } from "react";

type Request = { at: string; who: string; method: string; path: string; status: number; ms: number; error: string | null };
type Event = { id: string; at: string; who: string; what: string };
type Check = { ok: boolean; problem?: string; records: number; indexEntries: number; pages: number; ms: number };

export default function ActivityPage() {
  const log = useData(() => api<{ requests: Request[]; events: Event[] }>("GET", "/activity"), []);
  const status = useData(() => api<Status>("GET", "/status"), []);
  const [check, setCheck] = useState<Check | null>(null);
  const run = useAction(async () => { setCheck(null); setCheck(await api<Check>("POST", "/check")); });
  const s = status.data;
  return (
    <>
      <Head title="Activity and diagnostics"><Button busy={log.loading} onClick={() => { void log.reload(); void status.reload(); }}>Refresh</Button></Head>
      <div className="grid gap-8">
        <Problem error={log.error ?? status.error} retry={log.reload} />
        <section className="grid gap-3">
          <h2 className="text-[15px] font-semibold">Storage health</h2>
          {s && (
            <dl className="grid gap-x-10 gap-y-1.5 text-[13px] sm:grid-cols-2">
              {[
                ["Data file", bytes(s.dataBytes)], ["Waiting in the log", bytes(s.walBytes)], ["Commits since start", s.commits.toLocaleString("en")],
                ["Checkpoints since start", s.checkpoints.toLocaleString("en")], ["Commits recovered at start", s.recoveredCommits.toLocaleString("en")], ["Folder", s.dataDir],
              ].map(([k, v]) => <div key={k} className="flex justify-between gap-4 border-b border-line py-1.5"><dt className="text-soft">{k}</dt><dd className="break-all text-right tabular-nums">{v}</dd></div>)}
            </dl>
          )}
          <div className="flex flex-wrap items-center gap-3">
            <Button busy={run.busy} onClick={() => void run.go()}>Check all data</Button>
            <p role="status" className="text-[13px] text-soft">
              {run.busy ? "Reading every page, record and index" : check?.ok ? `No problems in ${check.pages.toLocaleString("en")} pages, ${check.records.toLocaleString("en")} records and ${check.indexEntries.toLocaleString("en")} index entries (${check.ms} ms)` : ""}
            </p>
          </div>
          <Problem error={run.error} />
          {check && !check.ok && <Problem error={{ message: check.problem, hint: "Restore your latest backup" }} />}
        </section>
        <section className="grid gap-3">
          <h2 className="text-[15px] font-semibold">Recent requests</h2>
          {!log.data && log.loading && <Loading />}
          {log.data?.requests.length === 0 && <Empty title="No requests since EasyDB started" />}
          {!!log.data?.requests.length && (
            <Table label="Recent requests">
              <thead><tr><th className={th}>Time</th><th className={th}>From</th><th className={th}>Request</th><th className={th}>Result</th><th className={th}>Duration</th></tr></thead>
              <tbody>
                {log.data.requests.slice(0, 100).map((r, i) => (
                  <tr key={i}>
                    <td className={`${td} whitespace-nowrap text-soft`}>{when(r.at)}</td><td className={td}>{r.who}</td><td className={`${td} font-mono text-xs`}>{r.method} {r.path}</td>
                    <td className={td}><Tag tone={r.status < 400 ? undefined : "bad"}>{r.status}</Tag> {r.error && <span className="text-xs text-soft">{r.error}</span>}</td><td className={`${td} whitespace-nowrap tabular-nums`}>{r.ms} ms</td>
                  </tr>
                ))}
              </tbody>
            </Table>
          )}
          <p className="text-xs text-soft">The last 300 requests, kept in memory until EasyDB stops. Refreshing this dashboard is not listed.</p>
        </section>
        <section className="grid gap-3">
          <h2 className="text-[15px] font-semibold">Administrative changes</h2>
          {log.data && (
            <Table label="Administrative changes">
              <thead><tr><th className={th}>Time</th><th className={th}>By</th><th className={th}>Change</th></tr></thead>
              <tbody>{log.data.events.map((e) => <tr key={e.id}><td className={`${td} whitespace-nowrap text-soft`}>{when(e.at)}</td><td className={td}>{e.who}</td><td className={td}>{e.what}</td></tr>)}</tbody>
            </Table>
          )}
        </section>
      </div>
    </>
  );
}
