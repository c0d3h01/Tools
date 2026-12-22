/** 24×24 stroke icons (1.7px, round caps). Inner SVG markup by name. */
export const ICONS = {
  search: '<circle cx="11" cy="11" r="6"/><path d="M16 16l5 5"/>',
  close: '<path d="M5 5l14 14M19 5L5 19"/>',
  chevron: '<path d="M9 6l6 6-6 6"/>',
  check: '<path d="M4 12l5 5L20 6"/>',
  warning: '<path d="M12 3l10 18H2zM12 9v5M12 17h.01"/>',
  sun: '<circle cx="12" cy="12" r="4"/><path d="M12 2v2M12 20v2M2 12h2M20 12h2M5 5l1.5 1.5M17.5 17.5L19 19M19 5l-1.5 1.5M6.5 17.5L5 19"/>',
  moon: '<path d="M20 15A8 8 0 0 1 9 4a8 8 0 1 0 11 11z"/>',
  copy: '<path d="M8 8h12v12H8zM4 16V4h12"/>',
} as const satisfies Record<string, string>;

export type IconName = keyof typeof ICONS;
