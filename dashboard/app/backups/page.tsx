"use client";
import { useRef, useState } from "react";
import { api, bytes, plural, request, useData, when } from "@/lib/api";
import { Button, Confirm, Empty, Head, Loading, Problem, Table, td, th, useAction, useNote } from "@/components/ui";

type Backup = { name: string; bytes: number; createdAt: string };

export default function Backups() {
  const list = useData(async () => (await api<{ backups: Backup[] }>("GET", "/backups")).backups, []);
  const [restore, setRestore] = useState<Backup | null>(null);
  const [remove, setRemove] = useState<Backup | null>(null);
  const file = useRef<HTMLInputElement>(null);
  const note = useNote();
  const create = useAction(async () => { await api("POST", "/backups"); note("Backup created"); await list.reload(); });
  const upload = useAction(async (f: File) => { await api("POST", "/backups/upload", f); note("File uploaded. Restore it when you are ready"); await list.reload(); });
  const download = useAction(async (b: Backup) => {
    const url = URL.createObjectURL(await (await request("GET", `/v1/backups/${b.name}`)).blob());
    const a = Object.assign(document.createElement("a"), { href: url, download: b.name });
    a.click();
    setTimeout(() => URL.revokeObjectURL(url), 60_000);
  });
  return (
    <>
      <Head title="Backups" note="A backup is one file with all collections. It does not contain API keys.">
        <input ref={file} type="file" accept=".easydb" className="hidden" aria-label="Backup file" onChange={(e) => { const f = e.target.files?.[0]; if (f) void upload.go(f); e.target.value = ""; }} />
        <Button busy={upload.busy} onClick={() => file.current?.click()}>Upload a backup</Button>
        <Button look="primary" busy={create.busy} onClick={() => void create.go()}>Back up now</Button>
      </Head>
      <div className="grid gap-4">
        <Problem error={list.error ?? create.error ?? upload.error ?? download.error} />
        {!list.data && list.loading && <Loading rows={3} />}
        {list.data?.length === 0 && <Empty title="No backups yet">Backups are kept in the data folder on this machine. Download a copy and keep it somewhere else, so a broken disk cannot take both.</Empty>}
        {!!list.data?.length && (
          <Table label="Backups">
            <thead><tr><th className={th}>File</th><th className={th}>Created</th><th className={th}>Size</th><th className={th}><span className="sr-only">Actions</span></th></tr></thead>
            <tbody>
              {list.data.map((b) => (
                <tr key={b.name}>
                  <td className={`${td} font-mono text-xs`}>{b.name}</td>
                  <td className={`${td} whitespace-nowrap text-soft`}>{when(b.createdAt)}</td>
                  <td className={`${td} whitespace-nowrap tabular-nums`}>{bytes(b.bytes)}</td>
                  <td className={`${td} whitespace-nowrap text-right`}><Button look="quiet" busy={download.busy} onClick={() => void download.go(b)}>Download</Button><Button look="quiet" onClick={() => setRestore(b)}>Restore</Button><Button look="quiet" onClick={() => setRemove(b)}>Delete</Button></td>
                </tr>
              ))}
            </tbody>
          </Table>
        )}
      </div>
      {restore && (
        <Confirm title="Restore this backup?" action="Replace all data" word="restore" onClose={() => setRestore(null)}
          run={async () => { const r = await api<{ records: number }>("POST", `/backups/${restore.name}/restore`); note(`Restored ${plural(r.records, "record")}`); await list.reload(); }}>
          All current data is replaced with the data from {when(restore.createdAt)}. EasyDB saves the current data as a new backup first.
        </Confirm>
      )}
      {remove && <Confirm title="Delete this backup?" action="Delete backup" onClose={() => setRemove(null)} run={async () => { await api("DELETE", `/backups/${remove.name}`); await list.reload(); }}>The file {remove.name} is removed from this machine. This cannot be undone.</Confirm>}
    </>
  );
}
