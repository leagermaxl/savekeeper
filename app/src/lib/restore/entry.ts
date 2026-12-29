/**
 * Whether the start screen leads to «Restore». Until the restore itself is there it is only in
 * development builds; T-13-12 removes this condition (SPEC-13 §4.7).
 */
export const RESTORE_ENTRY = import.meta.env.DEV;
