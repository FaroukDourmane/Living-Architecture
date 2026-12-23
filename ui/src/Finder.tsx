import { useEffect, useId, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { count } from "./words";

interface Props<T> {
  label: string;
  placeholder: string;
  find: (query: string) => Promise<T[]>;
  keyOf: (item: T) => string;
  show: (item: T) => ReactNode;
  onPick: (item: T) => void;
}

const WAIT_MS = 150;

/** A box to type in and a list to choose from. `find` must not change between renders. */
export function Finder<T>({ label, placeholder, find, keyOf, show, onPick }: Props<T>) {
  const id = useId();
  const [query, setQuery] = useState("");
  const [found, setFound] = useState<{ for: string; list: T[] } | null>(null);
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (query.trim().length < 2) {
      setFound(null);
      return;
    }
    let current = true;
    const timer = setTimeout(() => void find(query).then((list) => current && setFound({ for: query, list })).catch(() => current && setFound({ for: query, list: [] })), WAIT_MS);
    return () => { current = false; clearTimeout(timer); };
  }, [query, find]);
  const pick = (item: T) => { onPick(item); setQuery(""); input.current?.focus(); };
  const onKey = (e: KeyboardEvent) => {
    if (e.key === "Escape") setQuery("");
    if (e.key !== "Enter") return;
    // Enter would otherwise save the whole form.
    e.preventDefault();
    const first = found?.for === query ? found.list[0] : undefined;
    if (first !== undefined) pick(first);
  };
  return (
    <div className="finder">
      <label htmlFor={id}>{label}</label>
      <input id={id} ref={input} value={query} placeholder={placeholder} autoComplete="off" onChange={(e) => setQuery(e.target.value)} onKeyDown={onKey} />
      <p className="quiet" role="status">{found && (found.list.length ? `${count(found.list.length, "match", "matches")}. Enter takes the first.` : `Nothing matches “${found.for}”.`)}</p>
      {found && found.list.length > 0 && (
        <div className="found">
          {found.list.map((item) => <button type="button" key={keyOf(item)} className="row" onClick={() => pick(item)}>{show(item)}</button>)}
        </div>
      )}
    </div>
  );
}
