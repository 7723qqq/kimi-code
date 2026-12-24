import type { DisplayBlock, ApprovalResponse } from 'shared/legacy-sdk';
import { create } from 'zustand';

import { bridge } from '@/services';

export interface ApprovalRequest {
  id: string;
  tool_call_id: string;
  sender: string;
  action: string;
  description: string;
  display: DisplayBlock[];
  error?: string;
}

interface ApprovalState {
  pending: ApprovalRequest[];
  respondingIds: Record<string, boolean>;
  addRequest: (request: ApprovalRequest) => void;
  removeRequest: (id: string) => void;
  respondToRequest: (id: string, response: ApprovalResponse) => Promise<void>;
  clearRequests: () => void;
}

export const useApprovalStore = create<ApprovalState>((set, get) => ({
  pending: [],
  respondingIds: {},

  addRequest: (request) => {
    set((s) =>
      s.pending.some((r) => r.id === request.id)
        ? s
        : { pending: [...s.pending, request] },
    );
  },

  removeRequest: (id) => {
    set((s) => {
      const { [id]: _, ...rest } = s.respondingIds;
      return {
        pending: s.pending.filter((r) => r.id !== id),
        respondingIds: rest,
      };
    });
  },

  respondToRequest: async (id, response) => {
    if (get().respondingIds[id]) return;
    set((s) => ({ respondingIds: { ...s.respondingIds, [id]: true } }));
    try {
      await bridge.respondApproval(id, response);
    } catch (error) {
      // The engine is still waiting for this answer, so the request stays in
      // the queue — marked with the failure — instead of silently vanishing.
      const detail = error instanceof Error ? error.message : String(error);
      set((s) => {
        const { [id]: _, ...rest } = s.respondingIds;
        return {
          pending: s.pending.map((r) => (r.id === id ? { ...r, error: detail } : r)),
          respondingIds: rest,
        };
      });
      return;
    }
    get().removeRequest(id);
  },

  clearRequests: () => {
    set({ pending: [], respondingIds: {} });
  },
}));
