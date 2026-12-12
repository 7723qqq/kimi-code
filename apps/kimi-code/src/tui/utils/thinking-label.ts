import { t } from '#/i18n';

const PRO_SUFFIX = 'pro';

export function isProEffort(effort: string): boolean {
  return effort.length > PRO_SUFFIX.length && effort.endsWith(PRO_SUFFIX);
}

export function baseEffortOf(effort: string): string {
  return isProEffort(effort) ? effort.slice(0, -PRO_SUFFIX.length) : effort;
}

export function proEffortOf(effort: string): string {
  return `${effort}${PRO_SUFFIX}`;
}

export function supportsProEffort(effort: string): boolean {
  return effort === 'xhigh' || effort === 'max';
}

export function currentEffortId(effort: string, persistent: boolean): string {
  return persistent && supportsProEffort(effort) ? proEffortOf(effort) : effort;
}

export function effortLabel(effort: string): string {
  const base = baseEffortOf(effort);
  const label = base.length === 0 ? base : base.charAt(0).toUpperCase() + base.slice(1);
  if (!isProEffort(effort)) return label;
  return t('tui.dialogs.effortSelector.proEffort', {
    effort: base === 'xhigh' ? 'XHigh' : label,
  });
}
