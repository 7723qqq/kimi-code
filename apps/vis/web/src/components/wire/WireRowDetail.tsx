import { useMemo, useState } from 'react';

import { t } from '../../i18n';
import type { AgentRecord, WireEntry } from '../../types';
import { CopyButton } from '../shared/CopyButton';
import { JsonViewer } from '../shared/JsonViewer';
import { GenericDetail } from './parts';
import { rendererFor } from './renderers';

interface WireRowDetailProps {
  entry: WireEntry;
  onJumpTo?: (lineNo: number) => void;
}

type JsonView = 'none' | 'raw' | 'projected';

export function WireRowDetail({ entry }: WireRowDetailProps) {
  const [view, setView] = useState<JsonView>('none');
  const migrated = useMemo(() => {
    const rawCompact = safeStringify(entry.raw);
    const projectedCompact = safeStringify(entry.data);
    if (rawCompact === null || projectedCompact === null) return true;
    return rawCompact !== projectedCompact;
  }, [entry.raw, entry.data]);
  const rawPretty = useMemo(() => safeStringify(entry.raw, 2) ?? '', [entry.raw]);
  const projectedPretty = useMemo(
    () => (migrated ? (safeStringify(entry.data, 2) ?? '') : ''),
    [entry.data, migrated],
  );

  return (
    <div className="pl-4 md:pl-[120px] pr-2 py-1 font-mono text-[12px]">
      {renderFriendly(entry.data)}
      <div className="mt-2 flex flex-wrap items-center justify-end gap-3">
        <CopyButton value={rawPretty} label={t('wireRowDetail.copyRaw')} />
        {migrated ? (
          <CopyButton value={projectedPretty} label={t('wireRowDetail.copyProjected')} />
        ) : null}
        <button
          onClick={() => {
            setView((v) => (v === 'raw' ? 'none' : 'raw'));
          }}
          className={`font-mono text-[10px] ${
            view === 'raw' ? 'text-fg-0' : 'text-fg-3 hover:text-fg-1'
          }`}
          title={t('wireRowDetail.rawTitle')}
        >
          {view === 'raw' ? t('wireRowDetail.hideRaw') : t('wireRowDetail.showRaw')}
        </button>
        {migrated ? (
          <button
            onClick={() => {
              setView((v) => (v === 'projected' ? 'none' : 'projected'));
            }}
            className={`font-mono text-[10px] ${
              view === 'projected' ? 'text-fg-0' : 'text-fg-3 hover:text-fg-1'
            }`}
            title={t('wireRowDetail.projectedTitle')}
          >
            {view === 'projected'
              ? t('wireRowDetail.hideProjected')
              : t('wireRowDetail.showProjected')}
          </button>
        ) : null}
      </div>
      {view !== 'none' ? (
        <div className="mt-2 border border-border bg-surface-0 p-2">
          <div className="mb-1 font-mono text-[10px] uppercase tracking-[0.08em] text-fg-3">
            {view === 'raw'
              ? t('wireRowDetail.asWrittenOnDisk')
              : t('wireRowDetail.afterVisMigration')}
            {migrated && view === 'raw' ? (
              <span className="ml-2 text-[var(--color-sev-warning)]">
                {t('wireRowDetail.differsFromProjected')}
              </span>
            ) : null}
          </div>
          <JsonViewer value={view === 'raw' ? entry.raw : entry.data} defaultOpenDepth={2} />
        </div>
      ) : null}
    </div>
  );
}

function safeStringify(value: unknown, space?: number): string | null {
  try {
    return JSON.stringify(value, null, space) ?? null;
  } catch {
    return null;
  }
}

function renderFriendly(record: AgentRecord) {
  const renderer = rendererFor(record.type);
  if (renderer?.detail !== undefined) return renderer.detail(record);
  return <GenericDetail value={record} />;
}
