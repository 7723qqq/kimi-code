import { useEffect, useRef, useState } from 'react';

import { t } from '../../i18n';

interface CopyButtonProps {
  value: string;
  label?: string;
  className?: string;
}

export function CopyButton({ value, label, className = '' }: CopyButtonProps) {
  const defaultLabel = t('shared.copy');
  const [state, setState] = useState<'idle' | 'ok' | 'err'>('idle');
  const timerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  useEffect(() => {
    return () => {
      if (timerRef.current !== null) clearTimeout(timerRef.current);
    };
  }, []);

  const titleValue = value.length > 200 ? `${value.slice(0, 200)}…` : value;

  return (
    <button
      type="button"
      onClick={(e) => {
        e.stopPropagation();
        const resetLater = () => {
          if (timerRef.current !== null) clearTimeout(timerRef.current);
          timerRef.current = setTimeout(() => {
            timerRef.current = null;
            setState('idle');
          }, 1200);
        };
        if (!navigator.clipboard?.writeText) {
          setState('err');
          resetLater();
          return;
        }
        try {
          navigator.clipboard
            .writeText(value)
            .then(() => {
              setState('ok');
            })
            .catch(() => {
              setState('err');
            })
            .finally(resetLater);
        } catch {
          setState('err');
          resetLater();
        }
      }}
      className={`font-mono text-[10px] text-fg-3 transition-colors hover:text-fg-1 ${className}`}
      title={t('shared.copyTitle', { value: titleValue })}
    >
      {state === 'idle'
        ? (label ?? defaultLabel)
        : state === 'ok'
          ? t('shared.copied')
          : t('shared.copyErr')}
    </button>
  );
}
