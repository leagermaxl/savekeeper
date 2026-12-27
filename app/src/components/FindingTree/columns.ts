/** Heights of the rows in px (SPEC-11 §4.11). */
export const GROUP_HEIGHT = 36;
export const ITEM_HEIGHT = 32;
export const HEADER_HEIGHT = 32;

/**
 * Checkbox, title, reason, size, date, score, marks. The date is not shown in a window narrower
 * than 1200 px (SPEC-11 §4.11). When Windows zooms the page the reasons give way to the titles.
 */
export const GRID =
  "grid items-center grid-cols-[2.25rem_minmax(11rem,1fr)_minmax(0,17rem)_5.5rem_5.5rem_4.5rem] min-[1200px]:grid-cols-[2.25rem_minmax(11rem,1fr)_minmax(0,17rem)_5.5rem_7rem_5.5rem_4.5rem]";

/** A cell of the date. */
export const WIDE_ONLY = "hidden min-[1200px]:block";
