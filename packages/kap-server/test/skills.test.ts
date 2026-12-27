import { afterAll, beforeAll, describe, expect, it, spyOn } from 'bun:test';
import { mkdir, mkdtemp, readdir, readFile, realpath, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, sep } from 'node:path';

import {
  Error2,
  ErrorCodes,
  type ContextMessage,
  IAgentContextMemoryService,
  IAgentLifecycleService,
  IAgentSkillService,
  IConfigService,
  SKILLS_SECTION,
  closeSessionById,
  getLiveSessionById,
} from '@moonshot-ai/agent-core-v2';

import {
  activateSkillResultSchema,
  listSkillEntriesResponseSchema,
  listSkillsResponseSchema,
  skillEntrySchema,
  type SkillEntryWire,
} from '../src/protocol/rest-skill';
import { type RunningServer, startServer } from '../src/start';
import { authHeaders } from './helpers/auth';
import { waitForAssertion } from './helpers/waitFor';
import { TEST_HOST_IDENTITY } from './helpers/hostIdentity';

interface Envelope<T> {
  code: number;
  msg: string;
  data: T;
  request_id: string;
}

interface SkillWire {
  name: string;
  description: string;
  path: string;
  source: string;
  type?: string;
  disable_model_invocation?: boolean;
  scopes?: string[];
}

function activationTextItem<T extends { type: string; text?: string }>(items: T[]): T | undefined {
  return items.find(
    (item) => item.type === 'user_message' && item.text?.includes('User activated the skill'),
  );
}

function activationText(item: { text?: string } | undefined): string {
  return item?.text ?? '';
}

function activationContextMessage(messages: readonly ContextMessage[]): ContextMessage | undefined {
  return messages.find(
    (message) =>
      message.role === 'user' && JSON.stringify(message.content).includes('User activated the skill'),
  );
}

function messageContentText(message: ContextMessage): string {
  return message.content.map((part) => (part.type === 'text' ? part.text : '')).join('\n');
}

function userMessageText(item: { text?: string }): string {
  return item.text ?? '';
}

describe('server-v2 /api/v1 skills', () => {
  let server: RunningServer | undefined;
  let home: string | undefined;
  let base: string;

  beforeAll(async () => {
    home = await mkdtemp(join(tmpdir(), 'kimi-server-v2-skills-'));
    server = await startServer({
      hostIdentity: TEST_HOST_IDENTITY,
      host: '127.0.0.1',
      port: 0,
      homeDir: home,
      logLevel: 'silent',
    });
    base = `http://127.0.0.1:${server.port}`;
  });

  afterAll(async () => {
    if (server !== undefined) {
      await server.close();
      server = undefined;
    }
    if (home !== undefined) {
      await rm(home, { recursive: true, force: true, maxRetries: 3, retryDelay: 25 } as never);
      home = undefined;
    }
  });

  async function getJson<T>(path: string): Promise<{ status: number; body: Envelope<T> }> {
    const res = await fetch(`${base}${path}`, {
      headers: authHeaders(server as RunningServer),
    } as never);
    return { status: res.status, body: (await res.json()) as Envelope<T> };
  }

  async function postJson<T>(
    path: string,
    body?: unknown,
  ): Promise<{ status: number; body: Envelope<T> }> {
    const res = await fetch(`${base}${path}`, {
      method: 'POST',
      headers: authHeaders(server as RunningServer, { 'content-type': 'application/json' }),
      body: JSON.stringify(body ?? {}),
    } as never);
    return { status: res.status, body: (await res.json()) as Envelope<T> };
  }

  async function createSession(cwd: string = home as string): Promise<string> {
    const { body } = await postJson<{ id: string }>('/api/v1/sessions', {
      metadata: { cwd },
    });
    expect(body.code).toBe(0);
    return body.data.id;
  }

  async function createMainAgent(sessionId: string): Promise<void> {
    const session = getLiveSessionById(server!.core.accessor, sessionId);
    if (session === undefined) throw new Error(`session ${sessionId} not found`);
    const agents = session.accessor.get(IAgentLifecycleService);
    if (agents.handleOf('main') === undefined) await agents.create({ agentId: 'main' });
  }

  async function registerWorkspace(
    root: string,
    additionalDirs?: readonly string[],
  ): Promise<string> {
    const { body } = await postJson<{ id: string }>('/api/v1/workspaces', {
      root,
      additional_dirs: additionalDirs,
    });
    expect(body.code).toBe(0);
    return body.data.id;
  }

  async function makeWorkspaceDir(): Promise<string> {
    const dir = join(
      home as string,
      `workspace-${Date.now()}-${Math.random().toString(36).slice(2)}`,
    );
    await mkdir(dir, { recursive: true });
    return dir;
  }

  async function seedProjectSkill(root: string, name: string, type?: string): Promise<void> {
    const dir = join(root, '.kimi-code', 'skills', name);
    await mkdir(dir, { recursive: true });
    await writeFile(
      join(dir, 'SKILL.md'),
      `---\nname: ${name}${type === undefined ? '' : `\ntype: ${type}`}\ndescription: e2e test skill ${name}\n---\n\nSay hello to $ARGUMENTS.\n`,
    );
  }

  async function seedExplicitSkill(root: string, name: string): Promise<void> {
    const dir = join(root, name);
    await mkdir(dir, { recursive: true });
    await writeFile(
      join(dir, 'SKILL.md'),
      `---\nname: ${name}\ndescription: explicit skill ${name}\n---\n\nSay hello to $ARGUMENTS.\n`,
    );
  }

  describe('GET /api/v1/sessions/{sid}/skills', () => {
    it('returns 40401 for an unknown session', async () => {
      const { body } = await getJson<null>('/api/v1/sessions/nope/skills');
      expect(body.code).toBe(40401);
      expect(body.msg).toMatch(/does not exist/);
    });

    it('cold-loads a persisted but not live (archived) session and lists skills', async () => {
      const id = await createSession();
      const archived = await postJson<{ archived: boolean }>(`/api/v1/sessions/${id}:archive`);
      expect(archived.body.code).toBe(0);

      const { body } = await getJson<{ skills: SkillWire[] }>(`/api/v1/sessions/${id}/skills`);
      expect(body.code).toBe(0);
      const skills = listSkillsResponseSchema.parse(body.data).skills;
      expect(skills.some((s) => s.name === 'update-config')).toBe(true);
    });

    it('lists builtin skills projected to the wire shape', async () => {
      const id = await createSession();
      const { body } = await getJson<{ skills: SkillWire[] }>(`/api/v1/sessions/${id}/skills`);
      expect(body.code).toBe(0);
      const skills = listSkillsResponseSchema.parse(body.data).skills;

      const updateConfig = skills.find((s) => s.name === 'update-config');
      expect(updateConfig).toBeDefined();
      expect(updateConfig).toMatchObject({ source: 'builtin' });
      expect(updateConfig).not.toHaveProperty('is_sub_skill');
      expect(updateConfig).not.toHaveProperty('isSubSkill');
    });

    it('lists the check-kimi-code-docs builtin skill', async () => {
      const id = await createSession();
      const { body } = await getJson<{ skills: SkillWire[] }>(`/api/v1/sessions/${id}/skills`);
      expect(body.code).toBe(0);
      const skills = listSkillsResponseSchema.parse(body.data).skills;

      const docsSkill = skills.find((s) => s.name === 'check-kimi-code-docs');
      expect(docsSkill).toBeDefined();
      expect(docsSkill).toMatchObject({ source: 'builtin' });
      expect(docsSkill?.description.length).toBeGreaterThan(0);
    });

    it('exposes skill scope restrictions on the wire', async () => {
      const id = await createSession();
      const { body } = await getJson<{ skills: SkillWire[] }>(`/api/v1/sessions/${id}/skills`);
      expect(body.code).toBe(0);
      const skills = listSkillsResponseSchema.parse(body.data).skills;

      const customTheme = skills.find((s) => s.name === 'custom-theme');
      expect(customTheme).toMatchObject({ source: 'builtin', scopes: ['tui'] });

      const updateConfig = skills.find((s) => s.name === 'update-config');
      expect(updateConfig).toBeDefined();
      expect(updateConfig).not.toHaveProperty('scopes');
    });
  });

  describe('POST /api/v1/sessions/{sid}/skills/{name}:activate', () => {
    it('activates a builtin skill and returns the wire envelope', async () => {
      const id = await createSession();
      await createMainAgent(id);

      const { body } = await postJson<{ activated: boolean; skill_name: string; prompt_id: string }>(
        `/api/v1/sessions/${id}/skills/update-config:activate`,
        { args: '--help' },
      );
      expect(body.code).toBe(0);
      expect(activateSkillResultSchema.parse(body.data)).toEqual({
        activated: true,
        skill_name: 'update-config',
        prompt_id: expect.any(String),
      });
    });

    it('pairs the activation with a client-chosen prompt_id', async () => {
      const id = await createSession();
      await createMainAgent(id);

      const activated = await postJson(`/api/v1/sessions/${id}/skills/update-config:activate`, {
        args: '--help',
        prompt_id: 'activation-1',
      });
      expect(activated.body.code).toBe(0);
      const page = await getJson<{
        turns: { items: { type: string; prompt_ids?: string[] }[] }[];
      }>(`/api/v1/sessions/${id}/agents/main/turns`);
      expect(page.body.data.turns[0]?.items[0]).toMatchObject({
        type: 'user_message',
        prompt_ids: ['activation-1'],
      });

      const duplicate = await postJson<null>(`/api/v1/sessions/${id}/skills/update-config:activate`, {
        prompt_id: 'activation-1',
      });
      expect(duplicate.body.code).toBe(40927);
    });

    it('retains rich client metadata and ordered context through a single activation and cold resume', async () => {
      const id = await createSession();
      await createMainAgent(id);
      const metadata = {
        display_text: 'Example skill · Save button',
        kimi_code_composer: {
          version: 1,
          doc: {
            type: 'doc',
            content: [
              { type: 'paragraph', content: [{ type: 'text', text: 'client-only literal' }] },
            ],
          },
          attachments: [],
          attachmentOrder: [],
        },
      };
      const result = await postJson(`/api/v1/sessions/${id}/skills/update-config:activate`, {
        args: 'Example argument',
        attachments: [
          { type: 'text', text: 'Captured page evidence' },
          { type: 'text', text: 'Image association' },
        ],
        metadata,
      });
      expect(result.body.code).toBe(0);
      const page = await getJson<{
        turns: { items: { type: string; text?: string; metadata?: unknown }[] }[];
      }>(`/api/v1/sessions/${id}/agents/main/turns`);
      const items = page.body.data.turns.flatMap((turn) => turn.items);
      const input = activationTextItem(items);
      const modelText = activationText(input);
      expect(modelText).toContain('Captured page evidence');
      expect(modelText.indexOf('Image association')).toBeGreaterThan(
        modelText.indexOf('Captured page evidence'),
      );
      expect(input?.metadata).toEqual(metadata);
      expect(modelText).not.toContain('client-only literal');
      await closeSessionById(server!.core.accessor, id);
      const transcript = await getJson<{
        items: { kind: string; origin?: { payload?: { clientMetadata?: unknown } } }[];
      }>(`/api/v1/sessions/${id}/transcript?agent_id=main`);
      expect(
        transcript.body.data.items.find((item) => item.kind === 'turn')?.origin?.payload
          ?.clientMetadata,
      ).toEqual([metadata]);
      const session = await getJson<{ title: string }>(`/api/v1/sessions/${id}`);
      expect(session.body.data.title).toBe(metadata.display_text);
    });

    it('keeps ordered text parts among activation attachments', async () => {
      const id = await createSession();
      await createMainAgent(id);
      const result = await postJson(`/api/v1/sessions/${id}/skills/update-config:activate`, {
        args: 'Example argument',
        attachments: [
          { type: 'text', text: 'First context block' },
          { type: 'text', text: 'Second context block' },
        ],
      });
      expect(result.body.code).toBe(0);
      const page = await getJson<{
        turns: { items: { type: string; text?: string }[] }[];
      }>(`/api/v1/sessions/${id}/agents/main/turns`);
      const items = page.body.data.turns.flatMap((turn) => turn.items);
      const input = activationTextItem(items);
      const text = activationText(input);
      expect(text).toContain('args="Example argument"');
      expect(text).toContain('First context block');
      expect(text.indexOf('Second context block')).toBeGreaterThan(
        text.indexOf('First context block'),
      );
    });

    it('derives the session title from the first skill activation', async () => {
      const id = await createSession();
      await createMainAgent(id);

      const activated = await postJson<{ activated: boolean; skill_name: string; prompt_id: string }>(
        `/api/v1/sessions/${id}/skills/update-config:activate`,
        { args: '--help' },
      );
      expect(activated.body.code).toBe(0);

      const got = await getJson<{ title: string }>(`/api/v1/sessions/${id}`);
      expect(got.body.code).toBe(0);
      expect(got.body.data.title).toBe('/update-config --help');
    });

    it('returns 40415 for an unknown skill', async () => {
      const id = await createSession();
      await createMainAgent(id);

      const { body } = await postJson<null>(
        `/api/v1/sessions/${id}/skills/does-not-exist:activate`,
      );
      expect(body.code).toBe(40415);
    });

    it('maps an occupied skill activation to 40931', async () => {
      const id = await createSession();
      await createMainAgent(id);
      const handle = getLiveSessionById(server!.core.accessor, id)!;
      const agent = handle.accessor.get(IAgentLifecycleService).handleOf('main')!;
      const activate = spyOn(agent.accessor.get(IAgentSkillService), 'activate').mockRejectedValue(
        new Error2(ErrorCodes.SESSION_OCCUPIED, 'occupied'),
      );

      const result = await postJson(`/api/v1/sessions/${id}/skills/update-config:activate`);

      expect(result.status).toBe(200);
      expect(result.body.code).toBe(40931);
      activate.mockRestore();
    });

    it('reloads a stale session and retries the activation', async () => {
      const id = await createSession();
      await createMainAgent(id);
      const handle = getLiveSessionById(server!.core.accessor, id)!;
      const agent = handle.accessor.get(IAgentLifecycleService).handleOf('main')!;
      const activate = spyOn(agent.accessor.get(IAgentSkillService), 'activate').mockRejectedValue(
        new Error2(ErrorCodes.SESSION_STALE, 'stale'),
      );

      const result = await postJson(`/api/v1/sessions/${id}/skills/update-config:activate`);

      expect(result.body.code).toBe(0);
      expect(activate).toHaveBeenCalledTimes(1);
      const reloaded = getLiveSessionById(server!.core.accessor, id);
      expect(reloaded).toBeDefined();
      expect(reloaded).not.toBe(handle);
    });

    it('returns 40401 for an unknown session', async () => {
      const { body } = await postJson<null>('/api/v1/sessions/nope/skills/update-config:activate');
      expect(body.code).toBe(40401);
      expect(body.msg).toMatch(/does not exist/);
    });

    it('rejects a bare {name} (no action) with 40001', async () => {
      const id = await createSession();
      const { body } = await postJson<null>(`/api/v1/sessions/${id}/skills/update-config`);
      expect(body.code).toBe(40001);
      expect(body.msg).toMatch(/unsupported action/);
    });

    it('rejects an unsupported action with 40001', async () => {
      const id = await createSession();
      const { body } = await postJson<null>(`/api/v1/sessions/${id}/skills/update-config:bogus`);
      expect(body.code).toBe(40001);
      expect(body.msg).toMatch(/unsupported action/);
    });

    it('carries a file attachment into the activation message', async () => {
      const id = await createSession();
      await createMainAgent(id);

      const noteBytes = Buffer.from('hello from the attachment');
      const form = new FormData();
      form.set('file', new Blob([noteBytes], { type: 'text/plain' }), 'note.txt');
      const uploadRes = await fetch(`${base}/api/v1/files`, {
        method: 'POST',
        headers: authHeaders(server as RunningServer),
        body: form,
      } as never);
      const uploaded = (await uploadRes.json()) as Envelope<{ id: string; size: number }>;
      expect(uploaded.code).toBe(0);

      const { body } = await postJson<{ activated: boolean; skill_name: string; prompt_id: string }>(
        `/api/v1/sessions/${id}/skills/update-config:activate`,
        {
          args: '--help',
          attachments: [
            {
              type: 'file',
              file_id: uploaded.data.id,
              name: 'note.txt',
              media_type: 'text/plain',
              size: noteBytes.length,
            },
          ],
        },
      );
      expect(body.code).toBe(0);
      expect(body.data).toEqual({ activated: true, skill_name: 'update-config', prompt_id: expect.any(String) });

      const main = getLiveSessionById(server!.core.accessor, id)!
        .accessor.get(IAgentLifecycleService)
        .handleOf('main')!;
      const userMsg = activationContextMessage(main.accessor.get(IAgentContextMemoryService).get());
      expect(userMsg).toBeDefined();
      const userText = messageContentText(userMsg!);
      expect(userText).toContain('User activated the skill "update-config"');
      expect(userText).toContain('Attached file "note.txt"');
      expect(userText).toContain(`${noteBytes.length} bytes`);
      const attachedPath = /bytes\): (.+) — open it with the Read tool$/.exec(userText)?.[1];
      expect(attachedPath).toBeDefined();
      expect(attachedPath!.split(sep).join('/')).toContain('/attachments/');
      expect(await readFile(attachedPath!)).toEqual(noteBytes);
    });

    it('rejects an activation with a stale attachment file_id (40407)', async () => {
      const id = await createSession();
      await createMainAgent(id);

      const { body } = await postJson<null>(
        `/api/v1/sessions/${id}/skills/update-config:activate`,
        {
          attachments: [
            {
              type: 'file',
              file_id: 'f_does_not_exist',
              name: 'x.txt',
              media_type: 'text/plain',
              size: 1,
            },
          ],
        },
      );
      expect(body.code).toBe(40407);
    });

    it('activates a skill with a server-local file attachment by path', async () => {
      const id = await createSession();
      await createMainAgent(id);
      const noteBytes = Buffer.from('path attachment note');
      const sourcePath = join(home as string, 'note.txt');
      await writeFile(sourcePath, noteBytes);

      const { body } = await postJson<{ activated: boolean; skill_name: string; prompt_id: string }>(
        `/api/v1/sessions/${id}/skills/update-config:activate`,
        { attachments: [{ type: 'file', path: sourcePath }] },
      );
      expect(body.code).toBe(0);
      expect(body.data).toEqual({ activated: true, skill_name: 'update-config', prompt_id: expect.any(String) });

      const main = getLiveSessionById(server!.core.accessor, id)!
        .accessor.get(IAgentLifecycleService)
        .handleOf('main')!;
      const userMsg = activationContextMessage(main.accessor.get(IAgentContextMemoryService).get());
      expect(userMsg).toBeDefined();
      const userText = messageContentText(userMsg!);
      expect(userText).toContain(
        `Attached file "note.txt" (application/octet-stream, ${noteBytes.length} bytes): ${sourcePath} — open it with the Read tool`,
      );

      const transcript = await getJson<{
        items: Array<{ kind: string; attachmentIds?: string[] }>;
        attachments: Array<{
          attachmentId: string;
          mediaType: string;
          name?: string;
          size?: number;
          source?: unknown;
        }>;
      }>(`/api/v1/sessions/${id}/transcript?agent_id=main`);
      const transcriptAttachments = transcript.body.data.attachments;
      expect(transcriptAttachments).toHaveLength(1);
      expect(transcriptAttachments[0]).toMatchObject({
        mediaType: 'application/octet-stream',
        name: 'note.txt',
        size: noteBytes.length,
      });
      expect(transcriptAttachments[0]).not.toHaveProperty('source');
      const turn = transcript.body.data.items.find((item) => item.kind === 'turn');
      expect(turn?.attachmentIds).toEqual([transcriptAttachments[0]!.attachmentId]);
    });

    it('rejects a relative attachment path on skill activation (40001)', async () => {
      const id = await createSession();
      await createMainAgent(id);

      const { body } = await postJson<null>(
        `/api/v1/sessions/${id}/skills/update-config:activate`,
        { attachments: [{ type: 'file', path: 'relative/note.txt' }] },
      );
      expect(body.code).toBe(40001);
    });

    it('rejects a sensitive attachment path on skill activation (40001)', async () => {
      const id = await createSession();
      await createMainAgent(id);
      const secretPath = join(home as string, '.env');
      await writeFile(secretPath, 'TOKEN=secret');

      const { body } = await postJson<null>(
        `/api/v1/sessions/${id}/skills/update-config:activate`,
        { attachments: [{ type: 'file', path: secretPath }] },
      );
      expect(body.code).toBe(40001);
    });

    it('rejects an unknown skill with attachments before materializing them (40415)', async () => {
      const id = await createSession();
      await createMainAgent(id);

      const noteBytes = Buffer.from('must never be materialized');
      const form = new FormData();
      form.set('file', new Blob([noteBytes], { type: 'text/plain' }), 'note.txt');
      const uploadRes = await fetch(`${base}/api/v1/files`, {
        method: 'POST',
        headers: authHeaders(server as RunningServer),
        body: form,
      } as never);
      const uploaded = (await uploadRes.json()) as Envelope<{ id: string }>;
      expect(uploaded.code).toBe(0);

      const { body } = await postJson<null>(
        `/api/v1/sessions/${id}/skills/does-not-exist:activate`,
        {
          attachments: [
            {
              type: 'file',
              file_id: uploaded.data.id,
              name: 'note.txt',
              media_type: 'text/plain',
              size: noteBytes.length,
            },
          ],
        },
      );
      expect(body.code).toBe(40415);

      const sessionTree = await readdir(join(home as string, 'sessions'), { recursive: true });
      expect(
        sessionTree.filter((entry) => entry.includes(id) && entry.includes('attachments')),
      ).toEqual([]);
    });
  });

  describe('GET /api/v1/skills and POST /api/v1/skills:set-enabled', () => {
    async function seedGlobalSkill(name: string): Promise<string> {
      const dir = join(home as string, 'skills', name);
      await mkdir(dir, { recursive: true });
      const path = join(dir, 'SKILL.md');
      await writeFile(path, `---\nname: ${name}\ndescription: global skill ${name}\n---\n\nGlobal.\n`);
      return path;
    }

    async function listEntries(query = ''): Promise<SkillEntryWire[]> {
      const { body } = await getJson<unknown>(`/api/v1/skills${query}`);
      expect(body.code).toBe(0);
      return listSkillEntriesResponseSchema.parse(body.data).skills;
    }

    it('filters by source, scope and project id', async () => {
      const workspaceDir = await makeWorkspaceDir();
      await seedGlobalSkill('e2e-entry-shared');
      await seedProjectSkill(workspaceDir, 'e2e-entry-shared');
      const wid = await registerWorkspace(workspaceDir);
      const shared = (entries: SkillEntryWire[]) =>
        entries
          .filter((entry) => entry.name === 'e2e-entry-shared')
          .map((entry) => [entry.source, entry.scope, entry.project_id ?? null, entry.enabled, entry.toggleable]);

      expect(shared(await listEntries())).toEqual([
        ['custom', 'global', null, true, true],
        ['custom', 'project', wid, true, true],
      ]);
      expect(shared(await listEntries('?source=custom&scope=global'))).toEqual([
        ['custom', 'global', null, true, true],
      ]);
      expect(shared(await listEntries(`?source=custom&scope=project&project_id=${wid}`))).toEqual([
        ['custom', 'project', wid, true, true],
      ]);

      const fixed = await listEntries('?source=plugin&source=builtin');
      expect(fixed.length).toBeGreaterThan(0);
      expect(fixed.every((entry) => entry.source !== 'custom' && entry.scope === 'global')).toBe(true);
      expect(fixed.some((entry) => entry.source === 'builtin' && entry.path === undefined)).toBe(true);

      expect((await getJson<null>('/api/v1/skills?scope=everywhere')).body.code).toBe(40001);
    });

    it('returns 40410 for an unknown project id', async () => {
      const { body } = await getJson<null>('/api/v1/skills?project_id=wd_does-not-exist_000000000000');
      expect(body.code).toBe(40410);
    });

    it('disables a project skill by path, keeps it listed, hides it from the workspace listing, and re-enables it', async () => {
      const workspaceDir = await makeWorkspaceDir();
      await seedProjectSkill(workspaceDir, 'e2e-entry-toggle');
      const wid = await registerWorkspace(workspaceDir);
      const entry = (await listEntries(`?project_id=${wid}`)).find((skill) => skill.name === 'e2e-entry-toggle');
      expect(entry?.path).toBeDefined();
      const config = server!.core.accessor.get(IConfigService);

      try {
        const disabled = await postJson<unknown>('/api/v1/skills:set-enabled', {
          path: entry!.path,
          enabled: false,
        });
        expect(disabled.body.code).toBe(0);
        expect(skillEntrySchema.parse(disabled.body.data)).toMatchObject({
          name: 'e2e-entry-toggle',
          source: 'custom',
          scope: 'project',
          project_id: wid,
          enabled: false,
        });
        expect(await readFile(join(home as string, 'config.toml'), 'utf8')).toContain('[[skills.config]]');
        expect((await listEntries(`?project_id=${wid}`)).find((skill) => skill.name === 'e2e-entry-toggle')?.enabled).toBe(false);
        await waitForAssertion(async () => {
          const { body } = await getJson<{ skills: SkillWire[] }>(`/api/v1/workspaces/${wid}/skills`);
          expect(listSkillsResponseSchema.parse(body.data).skills.map((skill) => skill.name)).not.toContain(
            'e2e-entry-toggle',
          );
        });

        const enabled = await postJson<unknown>('/api/v1/skills:set-enabled', {
          path: entry!.path,
          enabled: true,
        });
        expect(enabled.body.code).toBe(0);
        expect(skillEntrySchema.parse(enabled.body.data).enabled).toBe(true);
        expect(config.get<{ config?: unknown[] } | undefined>(SKILLS_SECTION)?.config ?? []).toEqual([]);
      } finally {
        await config.set(SKILLS_SECTION, undefined);
      }
    });

    it('rejects unknown paths with 40415 and malformed bodies with 40001', async () => {
      const unknown = await postJson<null>('/api/v1/skills:set-enabled', {
        path: join(home as string, 'missing', 'SKILL.md'),
        enabled: false,
      });
      expect(unknown.body.code).toBe(40415);

      const malformed = await postJson<null>('/api/v1/skills:set-enabled', { enabled: false });
      expect(malformed.body.code).toBe(40001);
    });
  });

  describe('GET /api/v1/workspaces/{wid}/skills', () => {
    it('lists skills for a workspace without creating a session', async () => {
      const workspaceDir = await makeWorkspaceDir();
      await seedProjectSkill(workspaceDir, 'e2e-greeting');
      const wid = await registerWorkspace(workspaceDir);

      const { body } = await getJson<{ skills: SkillWire[] }>(`/api/v1/workspaces/${wid}/skills`);
      expect(body.code).toBe(0);
      const skills = listSkillsResponseSchema.parse(body.data).skills;
      const seeded = skills.find((s) => s.name === 'e2e-greeting');
      expect(seeded).toBeDefined();
      expect(seeded?.source).toBe('project');
      expect(seeded?.description).toBe('e2e test skill e2e-greeting');
    });

    it('merges additional-dir skills with the primary winning collisions', async () => {
      const primary = await makeWorkspaceDir();
      const secondary = await makeWorkspaceDir();
      await seedProjectSkill(primary, 'e2e-primary');
      await seedProjectSkill(primary, 'e2e-shared');
      await seedProjectSkill(secondary, 'e2e-secondary');
      await seedProjectSkill(secondary, 'e2e-shared');
      const wid = await registerWorkspace(primary, [secondary]);
      const created = await postJson<{ id: string }>('/api/v1/sessions', { workspace_id: wid });
      expect(created.body.code).toBe(0);
      const sid = created.body.data.id;

      const [wsRes, sessRes] = await Promise.all([
        getJson<{ skills: SkillWire[] }>(`/api/v1/workspaces/${wid}/skills`),
        getJson<{ skills: SkillWire[] }>(`/api/v1/sessions/${sid}/skills`),
      ]);
      const wsSkills = listSkillsResponseSchema.parse(wsRes.body.data).skills;
      const sessSkills = listSkillsResponseSchema.parse(sessRes.body.data).skills;

      expect(wsSkills.some((skill) => skill.name === 'e2e-primary')).toBe(true);
      expect(wsSkills.some((skill) => skill.name === 'e2e-secondary')).toBe(true);
      const primaryRoot = (await realpath(primary)).replaceAll('\\', '/');
      expect(wsSkills.find((skill) => skill.name === 'e2e-shared')?.path).toContain(primaryRoot);

      const names = (xs: readonly { name: string }[]) =>
        [...new Set(xs.map((s) => s.name))].toSorted();
      expect(names(sessSkills)).toEqual(names(wsSkills));
    });

    it('hides skills disabled by skills.config in workspace and session listings and rejects activation', async () => {
      const workspaceDir = await makeWorkspaceDir();
      await seedProjectSkill(workspaceDir, 'e2e-disabled-skill');
      await seedProjectSkill(workspaceDir, 'e2e-kept-skill');
      const wid = await registerWorkspace(workspaceDir);
      const sid = await createSession(workspaceDir);
      await createMainAgent(sid);
      const config = server!.core.accessor.get(IConfigService);
      const listNames = async (path: string): Promise<readonly string[]> => {
        const { body } = await getJson<{ skills: SkillWire[] }>(path);
        expect(body.code).toBe(0);
        return listSkillsResponseSchema.parse(body.data).skills.map((skill) => skill.name);
      };

      try {
        await config.set(SKILLS_SECTION, {
          config: [{ name: 'e2e-disabled-skill', enabled: false }],
        });
        await waitForAssertion(async () => {
          for (const path of [`/api/v1/workspaces/${wid}/skills`, `/api/v1/sessions/${sid}/skills`]) {
            const names = await listNames(path);
            expect(names).not.toContain('e2e-disabled-skill');
            expect(names).toContain('e2e-kept-skill');
          }
        });

        const activated = await postJson<null>(
          `/api/v1/sessions/${sid}/skills/e2e-disabled-skill:activate`,
        );
        expect(activated.body.code).toBe(40415);
        expect(activated.body.msg).toMatch(/Skill "e2e-disabled-skill" is disabled/);

        await config.set(SKILLS_SECTION, {
          config: [
            { name: 'e2e-disabled-skill', enabled: false },
            { path: join(workspaceDir, '.kimi-code', 'skills', 'e2e-disabled-skill', 'SKILL.md'), enabled: true },
            { name: 'e2e-kept-skill', enabled: false },
          ],
        });
        await waitForAssertion(async () => {
          for (const path of [`/api/v1/workspaces/${wid}/skills`, `/api/v1/sessions/${sid}/skills`]) {
            const names = await listNames(path);
            expect(names).toContain('e2e-disabled-skill');
            expect(names).not.toContain('e2e-kept-skill');
          }
        });
      } finally {
        await config.set(SKILLS_SECTION, undefined);
      }
    });

    it('matches the session listing for the same cwd', async () => {
      const workspaceDir = await makeWorkspaceDir();
      await seedProjectSkill(workspaceDir, 'e2e-greeting');
      const wid = await registerWorkspace(workspaceDir);
      const sid = await createSession(workspaceDir);

      const [wsRes, sessRes] = await Promise.all([
        getJson<{ skills: SkillWire[] }>(`/api/v1/workspaces/${wid}/skills`),
        getJson<{ skills: SkillWire[] }>(`/api/v1/sessions/${sid}/skills`),
      ]);
      const wsSkills = listSkillsResponseSchema.parse(wsRes.body.data).skills;
      const sessSkills = listSkillsResponseSchema.parse(sessRes.body.data).skills;
      const names = (xs: readonly { name: string }[]) => xs.map((s) => s.name).toSorted();
      expect(names(wsSkills)).toEqual(names(sessSkills));
    });

    it('lists same-name variants and activates an explicit additional-dir path', async () => {
      const primary = await makeWorkspaceDir();
      const secondary = await makeWorkspaceDir();
      const primaryRoot = (await realpath(primary)).replaceAll('\\', '/');
      const secondaryRoot = (await realpath(secondary)).replaceAll('\\', '/');
      await seedProjectSkill(primary, 'e2e-primary');
      await seedProjectSkill(primary, 'e2e-shared');
      await seedProjectSkill(secondary, 'e2e-secondary');
      await seedProjectSkill(secondary, 'e2e-shared');
      const wid = await registerWorkspace(primary, [secondary]);

      const workspaceResponse = await getJson<{ skills: SkillWire[] }>(
        `/api/v1/workspaces/${wid}/skills`,
      );
      expect(workspaceResponse.body.code).toBe(0);
      const workspaceSkills = listSkillsResponseSchema.parse(workspaceResponse.body.data).skills;
      expect(workspaceSkills.some((skill) => skill.name === 'e2e-primary')).toBe(true);
      expect(workspaceSkills.some((skill) => skill.name === 'e2e-secondary')).toBe(true);
      expect(workspaceSkills.find((skill) => skill.name === 'e2e-shared')?.path).toContain(
        primaryRoot,
      );
      const sharedVariants = workspaceSkills.filter((skill) => skill.name === 'e2e-shared');
      expect(sharedVariants).toHaveLength(2);
      expect(sharedVariants.map((skill) => skill.workspace_dir)).toEqual([
        primaryRoot,
        secondaryRoot,
      ]);
      const secondaryShared = sharedVariants.find(
        (skill) => skill.workspace_dir === secondaryRoot,
      )!;

      const created = await postJson<{ id: string }>('/api/v1/sessions', { workspace_id: wid });
      expect(created.body.code).toBe(0);
      const sid = created.body.data.id;
      const sessionResponse = await getJson<{ skills: SkillWire[] }>(
        `/api/v1/sessions/${sid}/skills`,
      );
      const sessionSkills = listSkillsResponseSchema.parse(sessionResponse.body.data).skills;
      expect(sessionSkills.map((skill) => skill.name)).toEqual(
        workspaceSkills.map((skill) => skill.name),
      );

      await createMainAgent(sid);
      const activated = await postJson<{ activated: boolean; skill_name: string; prompt_id: string }>(
        `/api/v1/sessions/${sid}/skills/e2e-secondary:activate`,
        { args: 'additional args' },
      );
      expect(activated.body.code).toBe(0);
      const sharedActivation = await postJson<{ activated: boolean; skill_name: string; prompt_id: string }>(
        `/api/v1/sessions/${sid}/skills/e2e-shared:activate`,
        { path: secondaryShared.path, args: 'shared-secondary' },
      );
      expect(sharedActivation.body.code).toBe(0);
      const page = await getJson<{
        turns: { items: { type: string; text?: string }[] }[];
      }>(`/api/v1/sessions/${sid}/agents/main/turns`);
      const sharedText = page.body.data.turns
        .flatMap((turn) => turn.items)
        .filter((item) => item.type === 'user_message')
        .map((item) => userMessageText(item))
        .join('\n');
      expect(sharedText).toContain('Say hello to additional args.');
      expect(sharedText).toContain('Say hello to shared-secondary.');
      expect(sharedText).toContain(`dir="${secondaryShared.path.replace(/\/SKILL\.md$/, '')}"`);
    });

    it('validates bundled activation against the selected variant path', async () => {
      const primary = await makeWorkspaceDir();
      const secondary = await makeWorkspaceDir();
      const secondaryRoot = (await realpath(secondary)).replaceAll('\\', '/');
      await seedProjectSkill(primary, 'e2e-preflight', 'reference');
      await seedProjectSkill(secondary, 'e2e-preflight', 'prompt');
      const wid = await registerWorkspace(primary, [secondary]);
      const created = await postJson<{ id: string }>('/api/v1/sessions', { workspace_id: wid });
      const sid = created.body.data.id;
      await createMainAgent(sid);
      const listed = await getJson<{ skills: SkillWire[] }>(`/api/v1/sessions/${sid}/skills`);
      const variants = listSkillsResponseSchema.parse(listed.body.data).skills;
      const selected = variants.find(
        (skill) => skill.name === 'e2e-preflight' && skill.workspace_dir === secondaryRoot,
      )!;

      const submitted = await postJson<{ prompt_id: string }>(`/api/v1/sessions/${sid}/prompts`, {
        content: [{ type: 'text', text: 'Use the secondary variant.' }],
        skills: [{ name: 'e2e-preflight', path: selected.path, args: 'secondary' }],
      });

      expect(submitted.body.code).toBe(0);
      expect(submitted.body.data.prompt_id).toMatch(/^msg_/);
    });

    it('honors explicit skill dirs in workspace preview', async () => {
      const workspaceDir = await makeWorkspaceDir();
      await seedProjectSkill(workspaceDir, 'e2e-explicit');
      const explicitDir = await makeWorkspaceDir();
      await seedExplicitSkill(explicitDir, 'e2e-explicit');

      await server!.close();
      server = undefined;
      server = await startServer({
        hostIdentity: TEST_HOST_IDENTITY,
        host: '127.0.0.1',
        port: 0,
        homeDir: home,
        logLevel: 'silent',
        skillDirs: [explicitDir],
      });
      base = `http://127.0.0.1:${server.port}`;

      const wid = await registerWorkspace(workspaceDir);
      const { body } = await getJson<{ skills: SkillWire[] }>(`/api/v1/workspaces/${wid}/skills`);
      expect(body.code).toBe(0);
      const skills = listSkillsResponseSchema.parse(body.data).skills;
      const seeded = skills.find((s) => s.name === 'e2e-explicit');
      expect(seeded).toBeDefined();
      expect(seeded?.source).toBe('user');
      expect(seeded?.description).toBe('explicit skill e2e-explicit');
    });

    it('returns 40410 for an unknown workspace', async () => {
      const { body } = await getJson<null>(
        '/api/v1/workspaces/wd_does-not-exist_000000000000/skills',
      );
      expect(body.code).toBe(40410);
    });
  });
});
