import { IconX, IconPhoto } from '@tabler/icons-react';
import { useState, useLayoutEffect, useCallback } from 'react';

import { t } from '@/i18n';
import { getMediaTypeFromDataUri } from '@/lib/media-utils';

const IMG_HEIGHT = 128;
const MAX_CACHE_ENTRIES = 128;
const MAX_CACHE_KEY_LENGTH = 200_000;
const VIDEO_EXT_RE = /\.(mp4|webm|ogg|mov|m4v)(?:[?#]|$)/i;
const dimensionCache = new Map<string, number>();

function cacheDimension(src: string, w: number): void {
  if (src.length > MAX_CACHE_KEY_LENGTH) return;
  if (dimensionCache.size >= MAX_CACHE_ENTRIES) {
    const oldest = dimensionCache.keys().next().value;
    if (oldest !== undefined) dimensionCache.delete(oldest);
  }
  dimensionCache.set(src, w);
}

function isVideoSrc(src: string): boolean {
  if (src.startsWith('data:')) return getMediaTypeFromDataUri(src) === 'video';
  return VIDEO_EXT_RE.test(src);
}

export function ImagePlaceholder() {
  return (
    <span
      className="inline-flex items-center justify-center bg-muted rounded my-2 max-w-full"
      style={{ width: 192, height: IMG_HEIGHT }}
    >
      <IconPhoto className="size-6 text-muted-foreground animate-pulse" />
    </span>
  );
}

export function ImageLoadFail({ path }: { path: string }) {
  return (
    <span
      className="flex flex-col items-center justify-center bg-muted rounded my-2 px-2 gap-1 overflow-hidden max-w-full"
      style={{ width: 192, height: IMG_HEIGHT }}
      title={path}
    >
      <IconPhoto className="size-6 text-red-400 shrink-0" />
      <span className="text-xs text-muted-foreground truncate max-w-full">{path}</span>
    </span>
  );
}

export interface StreamImagePreviewProps {
  src: string;
  alt?: string;
  onPreview: (uri: string) => void;
}

export function StreamImagePreview({ src, alt, onPreview }: StreamImagePreviewProps) {
  const [width, setWidth] = useState<number | null>(() =>
    src.length <= MAX_CACHE_KEY_LENGTH ? (dimensionCache.get(src) ?? null) : null,
  );
  const [failed, setFailed] = useState(false);

  useLayoutEffect(() => {
    let cancelled = false;
    setFailed(false);
    const cached = src.length <= MAX_CACHE_KEY_LENGTH ? dimensionCache.get(src) : undefined;
    if (cached !== undefined) {
      setWidth(cached);
      return;
    }
    setWidth(null);
    const img = new Image();
    img.onload = () => {
      if (cancelled) return;
      const w =
        img.naturalHeight > 0 && img.naturalWidth > 0
          ? Math.round(IMG_HEIGHT * (img.naturalWidth / img.naturalHeight))
          : 192;
      cacheDimension(src, w);
      setWidth(w);
    };
    img.onerror = () => {
      if (cancelled) return;
      setFailed(true);
    };
    img.src = src;
    return () => {
      cancelled = true;
    };
  }, [src]);

  if (failed) {
    const label = alt || (src.startsWith('data:') ? 'image' : src);
    return <ImageLoadFail path={label} />;
  }
  if (width === null) return <ImagePlaceholder />;

  return (
    <img
      src={src}
      alt={alt || ''}
      style={{ width, maxHeight: IMG_HEIGHT }}
      className="max-w-full h-auto rounded my-2 cursor-pointer hover:opacity-90 transition-opacity object-contain"
      onClick={() => onPreview(src)}
      onError={() => setFailed(true)}
    />
  );
}

interface MediaPreviewModalProps {
  src: string | null;
  onClose: () => void;
}

export function MediaPreviewModal({ src, onClose }: MediaPreviewModalProps) {
  const handleKeyDown = useCallback(
    (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
    },
    [onClose],
  );

  useLayoutEffect(() => {
    if (src) {
      document.addEventListener('keydown', handleKeyDown);
      return () => document.removeEventListener('keydown', handleKeyDown);
    }
  }, [src, handleKeyDown]);

  if (!src) return null;

  const isVideo = isVideoSrc(src);

  return (
    <div
      role="dialog"
      aria-modal="true"
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/80"
      onClick={onClose}
    >
      <button
        type="button"
        aria-label={t('common.close')}
        onClick={onClose}
        className="absolute top-4 right-4 p-2 rounded-full bg-black/50 text-white hover:bg-black/70 transition-colors"
      >
        <IconX className="size-5" />
      </button>
      {isVideo ? (
        <video
          src={src}
          className="max-w-[90vw] max-h-[90vh] rounded-lg"
          controls
          autoPlay
          onClick={(e) => e.stopPropagation()}
        />
      ) : (
        <img
          src={src}
          alt="Preview"
          className="max-w-[90vw] max-h-[90vh] object-contain rounded-lg"
          onClick={(e) => e.stopPropagation()}
        />
      )}
    </div>
  );
}
