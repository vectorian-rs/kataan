//! How the list pane orders a folder's entries: by name, as the server sends
//! them, or by when each entry last changed, newest or oldest first.
//!
//! What `modified_at` means is decided once, on the server — see
//! `FolderDocumentResponse` and `FolderFileResponse` in kataan-server's
//! `api.rs`. It arrives normalised to UTC, so ordering here is a plain
//! comparison and never a second implementation of the timestamp rules.

import { ArrowDownAZ, CalendarArrowDown, CalendarArrowUp, createElement } from 'lucide';

const CYCLE = ['name', 'date-desc', 'date-asc'] as const;
export type ListOrder = (typeof CYCLE)[number];

const STORAGE_KEY = 'kataan:list-order';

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

const DATE_OPTIONS: Intl.DateTimeFormatOptions = {
  year: 'numeric',
  month: 'short',
  day: 'numeric',
};
/// An instant falls on a different day depending on where the reader is.
const INSTANT_FORMAT = new Intl.DateTimeFormat(undefined, DATE_OPTIONS);
/// A bare date is the same day everywhere. It parses as midnight UTC, so it is
/// formatted in UTC; in the reader's zone it would be the day before anywhere
/// west of Greenwich.
const DAY_FORMAT = new Intl.DateTimeFormat(undefined, { ...DATE_OPTIONS, timeZone: 'UTC' });

export function parseListOrder(value: string | null): ListOrder {
  return CYCLE.find((order) => order === value) ?? 'name';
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
  // Undated is +Infinity whichever the direction, so it sorts last; two undated
  // entries subtract to NaN, which `|| 0` turns into a tie.
  const keyed = entries.map((entry) => {
    const time = Date.parse(entry.modified_at ?? '');
    return { entry, key: Number.isNaN(time) ? Infinity : sign * time };
  });
  return keyed.sort((left, right) => left.key - right.key || 0).map(({ entry }) => entry);
}

/// A row's date, in the reader's locale. An instant is shown in their zone; a
/// bare `YYYY-MM-DD` is shown as that day.
export function formatListDate(iso: string) {
  return (iso.includes('T') ? INSTANT_FORMAT : DAY_FORMAT).format(new Date(iso));
}

export function listOrder(): ListOrder {
  return parseListOrder(localStorage.getItem(STORAGE_KEY));
}

export function advanceListOrder() {
  localStorage.setItem(STORAGE_KEY, nextListOrder(listOrder()));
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
