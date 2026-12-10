//! How the list pane orders a folder's entries: by name, as the server sends
//! them, or by when each entry last changed, newest or oldest first.
//!
//! The server normalises `modified_at` to UTC (a document's `updated_at`, else
//! `created_at`; a file's mtime), so ordering here is a plain comparison and
//! never a second implementation of the timestamp rules.

import { ArrowDownAZ, CalendarArrowDown, CalendarArrowUp, createElement } from 'lucide';

export type ListOrder = 'name' | 'date-desc' | 'date-asc';

const STORAGE_KEY = 'kataan:list-order';
const CYCLE: readonly ListOrder[] = ['name', 'date-desc', 'date-asc'];

const VIEWS: Record<ListOrder, { icon: typeof ArrowDownAZ; label: string; aria: string }> = {
  name: { icon: ArrowDownAZ, label: 'Name', aria: 'Ordered by name. Order newest first' },
  'date-desc': {
    icon: CalendarArrowDown,
    label: 'Newest',
    aria: 'Ordered newest first. Order oldest first',
  },
  'date-asc': {
    icon: CalendarArrowUp,
    label: 'Oldest',
    aria: 'Ordered oldest first. Order by name',
  },
};

export function parseListOrder(value: string | null): ListOrder {
  return CYCLE.includes(value as ListOrder) ? (value as ListOrder) : 'name';
}

export function nextListOrder(order: ListOrder): ListOrder {
  return CYCLE[(CYCLE.indexOf(order) + 1) % CYCLE.length];
}

/// `entries` in `order`, as a new array. `name` keeps the server's order, which
/// is already by name. Undated entries go last in both directions, as the query
/// API's ordering does, and ties keep server order because the sort is stable.
export function orderEntries<T extends { modified_at?: string }>(
  entries: readonly T[],
  order: ListOrder,
): T[] {
  if (order === 'name') return [...entries];
  const sign = order === 'date-desc' ? -1 : 1;
  const time = (entry: T) => (entry.modified_at ? Date.parse(entry.modified_at) : NaN);
  return [...entries].sort((left, right) => {
    const [leftTime, rightTime] = [time(left), time(right)];
    const [leftMissing, rightMissing] = [Number.isNaN(leftTime), Number.isNaN(rightTime)];
    if (leftMissing || rightMissing) return Number(leftMissing) - Number(rightMissing);
    return sign * (leftTime - rightTime);
  });
}

/// A row's date, in the reader's locale and zone.
export function formatListDate(iso: string) {
  return new Date(iso).toLocaleDateString(undefined, {
    year: 'numeric',
    month: 'short',
    day: 'numeric',
  });
}

// Read lazily rather than at module load, so the pure functions above can be
// imported where there is no storage.
let current: ListOrder | undefined;

export function listOrder(): ListOrder {
  current ??= parseListOrder(localStorage.getItem(STORAGE_KEY));
  return current;
}

export function advanceListOrder(): ListOrder {
  current = nextListOrder(listOrder());
  localStorage.setItem(STORAGE_KEY, current);
  return current;
}

export function renderListOrderButton(button: HTMLButtonElement) {
  const view = VIEWS[listOrder()];
  button.setAttribute('aria-label', view.aria);
  button.title = view.aria;
  const label = document.createElement('span');
  label.textContent = view.label;
  button.replaceChildren(
    createElement(view.icon, { width: 16, height: 16, 'stroke-width': 2 }),
    label,
  );
}
