"use client";
import { useState } from "react";
import { api, useCollections, useData, when, type Action, type Key } from "@/lib/api";
import { Button, Confirm, CopyButton, Dialog, Head, Input, Labelled, Loading, Problem, Table, Tag, td, th, Tick, useAction, useNote } from "@/components/ui";

const actions: Action[] = ["read", "create", "update", "delete"];
type Access = Record<string, Action[]>;

export default function Keys() {
  const keys = useData(async () => (await api<{ keys: Key[] }>("GET", "/keys")).keys, []);
  const [open, setOpen] = useState<Key | "new" | null>(null);
  const [revoke, setRevoke] = useState<Key | null>(null);
  const [secret, setSecret] = useState<Key | null>(null);
  const note = useNote();
  return (
    <>
      <Head title="Keys and access" note="Give every website or app its own key, with only the access it needs."><Button look="primary" onClick={() => setOpen("new")}>Create key</Button></Head>
      <div className="grid gap-4">
        <Problem error={keys.error} retry={keys.reload} />
        {!keys.data && keys.loading && <Loading />}
        {keys.data && (
          <Table label="API keys">
            <thead><tr><th className={th}>Name</th><th className={th}>Access</th><th className={th}>Created</th><th className={th}>Last used</th><th className={th}><span className="sr-only">Actions</span></th></tr></thead>
            <tbody>
              {keys.data.map((k) => (
                <tr key={k.id}>
                  <td className={td}><span className="font-medium">{k.name}</span> <span className="font-mono text-xs text-soft">edb_{k.id}</span></td>
                  <td className={`${td} py-2`}>{k.admin ? <Tag tone="warn">admin, full access</Tag> : <span className="grid gap-1">{Object.entries(k.permissions).map(([c, a]) => <span key={c}>{c === "*" ? "every collection" : c} <span className="text-soft">{a.join(", ")}</span></span>)}</span>}</td>
                  <td className={`${td} whitespace-nowrap text-soft`}>{when(k.createdAt)}</td>
                  <td className={`${td} whitespace-nowrap text-soft`}>{k.lastUsedAt ? when(k.lastUsedAt) : "Not since start"}</td>
                  <td className={`${td} whitespace-nowrap text-right`}>{!k.admin && <Button look="quiet" onClick={() => setOpen(k)}>Edit access</Button>}<Button look="quiet" onClick={() => setRevoke(k)}>Revoke</Button></td>
                </tr>
              ))}
            </tbody>
          </Table>
        )}
        <p className="max-w-[65ch] text-[13px] text-soft">An admin key belongs on your own server or computer. EasyDB refuses admin keys that come from a web page, because every visitor can read what is inside a page.</p>
      </div>
      {open && <KeyDialog existing={open === "new" ? null : open} onClose={() => setOpen(null)} saved={(k) => { setOpen(null); void keys.reload(); if (k.secret) setSecret(k); else note("Access changed"); }} />}
      {secret && (
        <Dialog title="Save this key now" onClose={() => setSecret(null)}>
          <p className="text-[13px] text-soft">EasyDB keeps only a fingerprint of the key, so it cannot show it again.</p>
          <code className="select-all break-all rounded-md border border-line bg-side p-3 font-mono text-[13px]">{secret.secret}</code>
          <div className="flex justify-end gap-2"><CopyButton text={secret.secret!} /><Button look="primary" onClick={() => setSecret(null)}>I saved it</Button></div>
        </Dialog>
      )}
      {revoke && (
        <Confirm title={`Revoke ${revoke.name}?`} action="Revoke key" onClose={() => setRevoke(null)} run={async () => { await api("DELETE", `/keys/${revoke.id}`); note("Key revoked"); void keys.reload(); }}>
          Everything that uses this key stops working at once. A revoked key cannot be brought back.
        </Confirm>
      )}
    </>
  );
}

function KeyDialog({ existing, onClose, saved }: { existing: Key | null; onClose: () => void; saved: (k: Key) => void }) {
  const [name, setName] = useState("");
  const [admin, setAdmin] = useState(false);
  const [access, setAccess] = useState<Access>(existing?.permissions ?? {});
  const list = useCollections();
  const rows = ["*", ...new Set([...(list.data ?? []).map((c) => c.name), ...Object.keys(access).filter((c) => c !== "*")])];
  const { busy, error, go } = useAction(async () => {
    const permissions = Object.fromEntries(Object.entries(access).filter(([, a]) => a.length));
    if (!admin && !Object.keys(permissions).length) throw new Error("Tick at least one box");
    saved(existing ? await api("PATCH", `/keys/${existing.id}`, { permissions }) : await api("POST", "/keys", admin ? { name, admin } : { name, permissions }));
  });
  const toggle = (c: string, a: Action) => setAccess((x) => ({ ...x, [c]: x[c]?.includes(a) ? x[c].filter((y) => y !== a) : [...(x[c] ?? []), a] }));
  return (
    <Dialog title={existing ? `Access for ${existing.name}` : "Create a key"} onClose={onClose}>
      <form className="grid gap-4" onSubmit={(e) => { e.preventDefault(); void go(); }}>
        {!existing && <Labelled label="Name" note="Where it will be used, such as contact form">{(id) => <Input id={id} value={name} onChange={(e) => setName(e.target.value)} autoFocus required />}</Labelled>}
        {!admin && (
          <div className="relative max-h-72 overflow-auto rounded-md border border-line">
            <table className="w-full">
              <thead><tr><th className={th}>Collection</th>{actions.map((a) => <th key={a} className={`${th} px-2! text-center! capitalize`}>{a}</th>)}</tr></thead>
              <tbody>
                {rows.map((c) => (
                  <tr key={c}>
                    <th scope="row" className="h-9 max-w-40 truncate border-b border-line px-3 text-left text-[13px] font-normal">{c === "*" ? "Every collection" : c}</th>
                    {actions.map((a) => <td key={a} className="border-b border-line text-center"><input type="checkbox" className="size-4 accent-ink pointer-coarse:size-6" aria-label={`${a} ${c === "*" ? "every collection" : c}`} checked={access[c]?.includes(a) ?? false} onChange={() => toggle(c, a)} /></td>)}
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
        <Problem error={list.error} retry={list.reload} />
        {!existing && <Tick label="Admin key" note="Can read, change and delete everything, including keys and backups" checked={admin} onChange={(e) => setAdmin(e.target.checked)} />}
        <Problem error={error} />
        <div className="flex justify-end gap-2"><Button onClick={onClose}>Cancel</Button><Button type="submit" look="primary" busy={busy}>{existing ? "Save access" : "Create key"}</Button></div>
      </form>
    </Dialog>
  );
}
