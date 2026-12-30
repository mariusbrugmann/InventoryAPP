// Line icons on one 20-unit grid, drawn at 16 px with a 1.5 px stroke.
const PATHS = {
  search: "M9 15.5a6.5 6.5 0 1 0 0-13 6.5 6.5 0 0 0 0 13Zm4.7-1.8 4 4",
  plus: "M10 4v12M4 10h12",
  minus: "M4 10h12",
  close: "m5 5 10 10M15 5 5 15",
  phone: "M6.5 2.5h7a1.5 1.5 0 0 1 1.5 1.5v12a1.5 1.5 0 0 1-1.5 1.5h-7A1.5 1.5 0 0 1 5 16V4a1.5 1.5 0 0 1 1.5-1.5ZM9 14.7h2",
  check: "m4 10.5 4 4 8-9",
  back: "M12.5 4.5 7 10l5.5 5.5",
} as const;

export function Icon({ name }: { name: keyof typeof PATHS }) {
  return (
    <svg class="icon" viewBox="0 0 20 20" aria-hidden="true">
      <path d={PATHS[name]} />
    </svg>
  );
}

/** The four-point spark. Marks the app and the current selection, nothing else. */
export function Mark({ size }: { size: number }) {
  return (
    <svg class="mark" viewBox="8 8 240 240" width={size} height={size} aria-hidden="true">
      <defs>
        <linearGradient id="mark" x1="8" y1="8" x2="248" y2="248" gradientUnits="userSpaceOnUse">
          <stop offset="0" stop-color="var(--mark-from)" />
          <stop offset="1" stop-color="var(--mark-to)" />
        </linearGradient>
      </defs>
      <path d="M128 8 Q152 104 248 128 Q152 152 128 248 Q104 152 8 128 Q104 104 128 8Z" fill="url(#mark)" />
    </svg>
  );
}
