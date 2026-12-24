import { IconArrowDown } from '@tabler/icons-react';
import { useVirtualizer } from '@tanstack/react-virtual';
import { useCallback, useEffect, useRef, useState } from 'react';
import { getForkTurnIndex } from 'shared/fork-turn-index';

import { cn } from '@/lib/utils';
import { useChatStore } from '@/stores';

import { ChatMessage } from './ChatMessage';
import { WelcomeScreen } from './WelcomeScreen';

const STICKY_BOTTOM_THRESHOLD_PX = 64;

function VirtualMessageList() {
  const messages = useChatStore((s) => s.messages);
  const isStreaming = useChatStore((s) => s.isStreaming);
  const sessionId = useChatStore((s) => s.sessionId);
  const scrollRef = useRef<HTMLDivElement>(null);
  const stickyRef = useRef(true);
  const [showScrollButton, setShowScrollButton] = useState(false);

  const virtualizer = useVirtualizer({
    count: messages.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => 140,
    overscan: 6,
    getItemKey: (index) => messages[index]?.id ?? index,
  });

  const updateSticky = useCallback(() => {
    const el = scrollRef.current;
    if (!el) return;
    const distance = el.scrollHeight - el.scrollTop - el.clientHeight;
    const atBottom = distance <= STICKY_BOTTOM_THRESHOLD_PX;
    stickyRef.current = atBottom;
    setShowScrollButton(!atBottom);
  }, []);

  const scrollToBottom = useCallback(() => {
    const el = scrollRef.current;
    if (!el) return;
    stickyRef.current = true;
    setShowScrollButton(false);
    if (messages.length > 0) {
      virtualizer.scrollToIndex(messages.length - 1, { align: 'end' });
    }
    requestAnimationFrame(() => {
      const node = scrollRef.current;
      if (node) node.scrollTop = node.scrollHeight;
    });
  }, [messages.length, virtualizer]);

  useEffect(() => {
    stickyRef.current = true;
    setShowScrollButton(false);
    if (messages.length > 0) {
      virtualizer.scrollToIndex(messages.length - 1, { align: 'end' });
    }
  }, [sessionId]);

  const totalSize = virtualizer.getTotalSize();
  useEffect(() => {
    if (!stickyRef.current) return;
    const el = scrollRef.current;
    if (!el) return;
    el.scrollTop = el.scrollHeight;
  }, [messages.length, totalSize, isStreaming]);

  return (
    <>
      <div
        ref={scrollRef}
        onScroll={updateSticky}
        className="h-full overflow-y-auto overflow-x-hidden"
      >
        <div
          style={{
            height: `${totalSize}px`,
            width: '100%',
            position: 'relative',
          }}
        >
          {virtualizer.getVirtualItems().map((virtualRow) => {
            const idx = virtualRow.index;
            const message = messages[idx]!;
            return (
              <div
                key={virtualRow.key}
                data-index={idx}
                ref={virtualizer.measureElement}
                style={{
                  position: 'absolute',
                  top: 0,
                  left: 0,
                  width: '100%',
                  transform: `translateY(${virtualRow.start}px)`,
                }}
              >
                <ChatMessage
                  message={message}
                  turnIndex={getForkTurnIndex(messages, idx)}
                  isStreaming={isStreaming && idx === messages.length - 1 && message.role === 'assistant'}
                />
              </div>
            );
          })}
        </div>
      </div>
      {showScrollButton && (
        <button
          type="button"
          aria-label="Scroll to bottom"
          onClick={scrollToBottom}
          className={cn(
            'absolute bottom-4 right-4 p-2 rounded-full z-10',
            'bg-blue-400 text-white shadow-lg',
            'hover:bg-blue-600 transition-all',
          )}
        >
          <IconArrowDown className="size-4" />
        </button>
      )}
    </>
  );
}

export function ChatArea() {
  const messageCount = useChatStore((s) => s.messages.length);

  if (messageCount === 0) {
    return (
      <div className="h-full flex items-center justify-center relative">
        <WelcomeScreen />
      </div>
    );
  }

  return (
    <div className="h-full relative">
      <VirtualMessageList />
    </div>
  );
}
