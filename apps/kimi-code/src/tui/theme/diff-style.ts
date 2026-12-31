export const DIFF_STYLES = ['plain', 'tinted'] as const;

export type DiffStyle = (typeof DIFF_STYLES)[number];
