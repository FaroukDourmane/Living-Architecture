import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { api } from "./api";
import type { SearchHit } from "./types";
import { KIND_LABEL, tone } from "./words";

const WAIT_MS = 120;

export function Search({ onPick }: { onPick: (hit: SearchHit) => void }) {
  const [query, setQuery] = useState("");
  const [found, setFound] = useState<{ for: string; list: SearchHit[] } | null>(null);
  const [at, setAt] = useState(0);
  const input = useRef<HTMLInputElement>(null);

  useEffect(() => {
    const focus = (e: globalThis.KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        input.current?.focus();
        input.current?.select();
      }
    };
    window.addEventListener("keydown", focus);
    return () => window.removeEventListener("keydown", focus);
  }, []);

  useEffect(() => {
    if (query.trim().length < 2) {
      setFound(null);
      return;
    }
    let current = true;
    const timer = setTimeout(() => {
      api.search(query).then((h) => { if (current) { setFound({ for: query, list: h }); setAt(0); } }).catch(() => current && setFound({ for: query, list: [] }));
    }, WAIT_MS);
    return () => { current = false; clearTimeout(timer); };
  }, [query]);

  const hits = found?.list ?? null;
  const pick = (hit: SearchHit) => {
    onPick(hit);
    setQuery("");
    input.current?.blur();
  };
  const key = (e: KeyboardEvent) => {
    if (e.key === "Escape") { setQuery(""); input.current?.blur(); }
    if (!hits?.length) return;
    if (e.key === "ArrowDown") { e.preventDefault(); setAt((i) => Math.min(i + 1, hits.length - 1)); }
    if (e.key === "ArrowUp") { e.preventDefault(); setAt((i) => Math.max(i - 1, 0)); }
    // Results for what was typed before must not be opened by mistake.
    if (e.key === "Enter" && found?.for === query) pick(hits[at]!);
  };

  return (
    <div className="search">
      <input ref={input} value={query} onChange={(e) => setQuery(e.target.value)} onKeyDown={key} onBlur={() => setQuery("")} placeholder="Search components, files, tables, rules" aria-label="Search" role="combobox" aria-expanded={!!hits} aria-controls="search-hits" aria-activedescendant={hits?.length ? `hit-${at}` : undefined} />
      <kbd>Ctrl K</kbd>
      {hits && (
        <ul id="search-hits" role="listbox">
          {hits.length === 0 && <li className="quiet">Nothing matches “{query}”.</li>}
          {hits.map((h, i) => (
            <li key={`${h.what}:${h.id}`} id={`hit-${i}`} role="option" aria-selected={i === at} ref={(el) => { if (i === at) el?.scrollIntoView({ block: "nearest" }); }} onPointerDown={(e) => { e.preventDefault(); pick(h); }}>
              <i className={`dot ${h.kind ? tone(h.kind) : "tone-rule"}`} />
              <span className="hit-name">{h.name}</span>
              <span className="hit-kind">{h.kind ? KIND_LABEL[h.kind] : h.what === "flow" ? "Flow" : "Rule"}</span>
              <span className="hit-detail">{h.detail}</span>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
