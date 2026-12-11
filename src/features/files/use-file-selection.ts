import { useEffect, useRef, useState } from "react";

type FileRow = { id: string };

function emptySelection<Row>(scope: string) {
  return {
    scope,
    selected: new Map<string, Row>(),
    all: false,
    error: false,
    opened: false,
  };
}

export function useFileSelection<Row extends FileRow>(
  scopeKey: string,
  rows: readonly Row[],
  loadAll: (signal: AbortSignal) => Promise<readonly Row[]>,
) {
  const [state, setState] = useState(() => emptySelection<Row>(scopeKey));
  const [loadingScope, setLoadingScope] = useState<string>();
  const request = useRef<AbortController | null>(null);
  const current =
    state.scope === scopeKey ? state : emptySelection<Row>(scopeKey);

  if (state.scope !== scopeKey) setState(current);
  useEffect(() => {
    return () => request.current?.abort();
  }, [scopeKey]);

  function clear() {
    request.current?.abort();
    setState((previous) => ({
      ...emptySelection<Row>(scopeKey),
      opened: previous.opened,
    }));
    setLoadingScope(undefined);
  }

  function remove(ids: readonly string[]) {
    setState((previous) => {
      if (previous.scope !== scopeKey) return previous;
      const selected = new Map(previous.selected);
      for (const id of ids) selected.delete(id);
      return { ...previous, selected, all: false };
    });
  }

  function toggle(row: Row) {
    request.current?.abort();
    setState((previous) => {
      const selected = new Map(previous.selected);
      if (!selected.delete(row.id)) selected.set(row.id, row);
      return { ...previous, selected, all: false, error: false, opened: true };
    });
  }

  async function selectAll() {
    request.current?.abort();
    const controller = new AbortController();
    request.current = controller;
    setLoadingScope(scopeKey);
    setState((previous) => ({ ...previous, error: false }));
    try {
      const all = await loadAll(controller.signal);
      if (!controller.signal.aborted)
        setState((previous) =>
          previous.scope === scopeKey
            ? {
                ...previous,
                all: true,
                opened: all.length > 0 || previous.opened,
                selected: new Map(all.map((row) => [row.id, row])),
              }
            : previous,
        );
    } catch {
      if (!controller.signal.aborted)
        setState((previous) =>
          previous.scope === scopeKey ? { ...previous, error: true } : previous,
        );
    } finally {
      if (request.current === controller) {
        request.current = null;
        setLoadingScope(undefined);
      }
    }
  }

  return {
    selected: current.selected as ReadonlyMap<string, Row>,
    active: current.selected.size > 0,
    opened: current.opened,
    all:
      current.all &&
      current.selected.size > 0 &&
      rows.every((row) => current.selected.has(row.id)),
    busy: loadingScope === scopeKey,
    error: current.error,
    clear,
    remove,
    toggle,
    selectAll,
  };
}
