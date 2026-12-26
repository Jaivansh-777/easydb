"use client";
import type { ReactNode } from "react";

const words = new Set(
  ("show get find list fetch count how many add insert create update delete remove all every first last from where and or not is are was " +
    "contains contain starts ends with than greater more less at least most above below over under before after between one of in empty missing " +
    "exists does sorted sort ordered order by ascending asc descending desc then limit offset skip set to true false null date").split(" "),
);
const pattern = /("(?:\\.|[^"\\])*"?|'(?:\\.|[^'\\])*'?)|(`[^`]*`?)|(:[A-Za-z_]\w*)|(-?\d[\w.]*)|([\p{L}_][\p{L}\p{N}_-]*)|(\s+|.)/gu;

/** Colours EasyQuery by weight and tone, and underlines the part an error points at. */
export function QueryText({ text, error }: { text: string; error?: { start: number; length: number } }) {
  const out: ReactNode[] = [];
  // Positions from the server count characters, not UTF-16 units.
  let at = 0;
  for (const m of text.matchAll(pattern)) {
    const size = [...m[0]].length;
    const wrong = error && error.length > 0 && at < error.start + error.length && at + size > error.start;
    const look = m[1] ? "text-good" : m[3] ? "text-warn" : m[4] ? "text-warn" : m[5] && words.has(m[5].toLowerCase()) ? "font-semibold" : m[5] || m[2] ? "" : "text-soft";
    out.push(<span key={at} className={wrong ? `${look} underline decoration-bad decoration-wavy underline-offset-4` : look}>{m[0]}</span>);
    at += size;
  }
  return <>{out}</>;
}
