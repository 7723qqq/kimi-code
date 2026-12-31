import { reactive } from 'vue';

export const sideChatDrafts = reactive(new Map<string, string>());

export function selectionDraftScope(parentId: string, agentId: string): string {
  return `sidechat:selection:${JSON.stringify([parentId, agentId])}`;
}
