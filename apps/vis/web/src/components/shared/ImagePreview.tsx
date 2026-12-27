import { useEffect, useState } from 'react';

import { t } from '../../i18n';
import { CopyButton } from './CopyButton';

interface ImagePreviewProps {
  url: string;
  label?: string;
}

function safeHostname(url: string): string {
  try {
    return new URL(url, window.location.href).hostname || url.slice(0, 32);
  } catch {
    return t('imagePreview.invalidUrl');
  }
}

const SAFE_BLOB_OPEN_MIMES = new Set([
  'image/png',
  'image/jpeg',
  'image/gif',
  'image/webp',
  'image/avif',
  'image/bmp',
  'image/x-icon',
  'video/mp4',
  'video/webm',
  'video/ogg',
]);

function openMediaUrl(url: string): void {
  if (url.startsWith('data:')) {
    try {
      const comma = url.indexOf(',');
      if (comma === -1) return;
      const meta = url.slice(5, comma);
      const rawMime = (meta.split(';')[0] || '').trim().toLowerCase();
      if (!SAFE_BLOB_OPEN_MIMES.has(rawMime)) return;
      const isB64 = meta.includes(';base64');
      const body = url.slice(comma + 1);
      const bytes = isB64
        ? Uint8Array.from(atob(body), (c) => c.charCodeAt(0))
        : new TextEncoder().encode(decodeURIComponent(body));
      const blobUrl = URL.createObjectURL(new Blob([bytes], { type: rawMime }));
      window.open(blobUrl, '_blank', 'noopener,noreferrer');
      setTimeout(() => URL.revokeObjectURL(blobUrl), 60_000);
      return;
    } catch {
      return;
    }
  }
  if (/^https?:\/\//.test(url) || url.startsWith('/')) {
    window.open(url, '_blank', 'noopener,noreferrer');
  }
}

function canOpenInTab(url: string): boolean {
  if (url.startsWith('data:')) {
    const comma = url.indexOf(',');
    if (comma === -1) return false;
    const rawMime = (url.slice(5, comma).split(';')[0] || '').trim().toLowerCase();
    return SAFE_BLOB_OPEN_MIMES.has(rawMime);
  }
  return /^https?:\/\//.test(url) || url.startsWith('/');
}

export function ImagePreview({ url, label = 'image_url' }: ImagePreviewProps) {
  const [open, setOpen] = useState(false);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    setFailed(false);
  }, [url]);

  const isVideo =
    label === 'video_url' ||
    url.startsWith('data:video/') ||
    /\.(mp4|webm|ogg|mov|m4v)(?:[?#]|$)/i.test(url);
  const supported =
    url.startsWith('data:image/') ||
    url.startsWith('data:video/') ||
    url.startsWith('blob:') ||
    /^https?:\/\//.test(url) ||
    url.startsWith('/');
  const openable = canOpenInTab(url);
  const sizeLabel = url.startsWith('data:')
    ? `${url.length.toLocaleString()} chars`
    : url.startsWith('blob:')
      ? 'blob'
      : safeHostname(url);

  if (!supported) {
    return (
      <div className="border border-border bg-surface-0 p-2">
        <div className="mb-1 font-mono text-[10px] text-fg-3">
          {label} {t('imagePreview.unsupportedScheme')}
        </div>
        <span className="break-all font-mono text-[12px] text-fg-1">
          {url.length > 512 ? `${url.slice(0, 512)}…` : url}
        </span>
      </div>
    );
  }

  return (
    <div className="border border-border bg-surface-0 p-2">
      <div className="mb-1 flex flex-wrap items-center justify-between gap-2">
        <span className="font-mono text-[10px] text-fg-3">
          {label}
          <span className="ml-2 text-fg-3">· {sizeLabel}</span>
        </span>
        <span className="flex items-center gap-2">
          <CopyButton value={url} label={t('imagePreview.copyUrl')} />
          {openable ? (
            <button
              type="button"
              onClick={() => openMediaUrl(url)}
              className="font-mono text-[10px] text-fg-3 hover:text-fg-1"
            >
              {t('imagePreview.openInTab')}
            </button>
          ) : null}
          <button
            type="button"
            onClick={() => {
              setOpen((v) => !v);
            }}
            className="font-mono text-[10px] text-fg-3 hover:text-fg-1"
          >
            {open ? t('imagePreview.shrink') : t('imagePreview.expand')}
          </button>
        </span>
      </div>
      {failed ? (
        <div className="font-mono text-[11px] text-[var(--color-sev-error)]">
          {t('imagePreview.failedToLoad')}
        </div>
      ) : isVideo ? (
        <video
          src={url}
          controls
          preload="metadata"
          onError={() => setFailed(true)}
          className={'block max-w-full object-contain ' + (open ? 'max-h-[80vh]' : 'max-h-[220px]')}
        />
      ) : (
        <img
          src={url}
          alt={t('imagePreview.contentImage')}
          loading="lazy"
          onError={() => {
            setFailed(true);
          }}
          className={'block max-w-full object-contain ' + (open ? 'max-h-[80vh]' : 'max-h-[220px]')}
        />
      )}
    </div>
  );
}
