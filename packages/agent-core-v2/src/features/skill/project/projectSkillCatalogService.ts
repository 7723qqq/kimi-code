import { Disposable } from "#/_base/di/lifecycle";
import { onUnexpectedError } from "#/_base/errors/unexpectedError";
import { IConfigService } from "#/app/config/config";
import { Emitter, type Event } from "#/_base/event";
import type { ILogService } from "#/_base/log/log";
import { IBuiltinSkillSource } from "#/features/skill/catalog/builtinSkillSource";
import { InMemorySkillCatalog } from "#/features/skill/catalog/registry";
import { SkillDisablePolicy } from "#/features/skill/catalog/skillDisablePolicy";
import { realpathOrSelf } from "#/features/skill/catalog/skillRoots";
import type { ISkillSource, SkillContribution } from "#/features/skill/catalog/skillSource";
import type { SkillCatalog } from "#/features/skill/catalog/types";
import { IUserFileSkillSource } from "#/features/skill/catalog/userFileSkillSource";
import { IHostFileSystem } from "#/os/interface/hostFileSystem";
import type { ISessionSkillCatalogData } from "#/features/skill/session/skillCatalogData";
import { defineState } from "#/state/state";
import { IProjectStateService } from "#/project/state/projectState";
import { IExplicitFileSkillSource } from "./explicitFileSkillSource";
import { IExtraFileSkillSource } from "./extraFileSkillSource";
import { IPluginSkillSource } from "./pluginSkillSource";
import { IProjectRootSkillSource } from "./rootFileSkillSource";
import { IProjectSkillCatalog } from "./projectSkillCatalog";
import { hiddenFromModelPatterns, isHiddenFromModel, SKILLS_SECTION, subSkillPatterns, type SkillsConfig } from "#/features/skill/catalog/configSection";

export const workspaceSkillCatalogContributionsKey = defineState<
  Map<string, { readonly c: SkillContribution; readonly priority: number }>
>('workspaceSkillCatalog.contributions', () => new Map());
export const workspaceSkillCatalogMergedKey = defineState<InMemorySkillCatalog>(
  'workspaceSkillCatalog.merged',
  () => new InMemorySkillCatalog(),
);

export class WorkspaceSkillCatalogService extends Disposable implements IProjectSkillCatalog {
  declare readonly _serviceBrand: undefined;

  private readonly sources: readonly ISkillSource[];
  private readonly sourceLoadTails = new Map<ISkillSource, Promise<void>>();
  private readonly changedSources: ISkillSource[] = [];
  private disablePolicy = new SkillDisablePolicy(undefined);
  private policyRefreshTail: Promise<void> = Promise.resolve();
  readonly ready: Promise<void>;
  private readonly onDidChangeEmitter = this._register(new Emitter<string>());
  readonly onDidChange: Event<string> = this.onDidChangeEmitter.event;

  constructor(
    @IBuiltinSkillSource builtin: IBuiltinSkillSource,
    @IUserFileSkillSource user: IUserFileSkillSource,
    @IExplicitFileSkillSource explicit: IExplicitFileSkillSource,
    @IExtraFileSkillSource extra: IExtraFileSkillSource,
    @IProjectRootSkillSource workspace: IProjectRootSkillSource,
    @IPluginSkillSource plugin: IPluginSkillSource,
    @IProjectStateService private readonly states: IProjectStateService,
    @IConfigService private readonly config: IConfigService,
    @IHostFileSystem private readonly hostFs: IHostFileSystem,
    private readonly log?: ILogService,
    managedPlugin?: ISkillSource,
  ) {
    super();
    this.states.contributeState(workspaceSkillCatalogContributionsKey);
    this.states.contributeState(workspaceSkillCatalogMergedKey);
    this._register(
      this.config.onDidSectionChange((event) => {
        if (event.domain !== SKILLS_SECTION) return;
        this.queuePolicyRefresh();
      }),
    );
    this.sources = [
      builtin,
      user,
      explicit,
      extra,
      workspace,
      plugin,
      ...(managedPlugin === undefined ? [] : [managedPlugin]),
    ].toSorted((a, b) => a.priority - b.priority);
    for (const s of this.sources) {
      if (s.onDidChange) this._register(s.onDidChange(() => this.queueSourceChange(s)));
    }
    this._register(
      this.config.onDidSectionChange((event) => {
        if (event.domain !== SKILLS_SECTION) return;
        this.remerge();
        this.onDidChangeEmitter.fire('catalog');
      }),
    );
    this.ready = this.loadAll();
    void this.ready.catch(() => undefined);
  }

  private get contributions(): Map<
    string,
    { readonly c: SkillContribution; readonly priority: number }
  > {
    return this.states.get(workspaceSkillCatalogContributionsKey);
  }

  private get merged(): InMemorySkillCatalog {
    return this.states.get(workspaceSkillCatalogMergedKey);
  }

  private set merged(value: InMemorySkillCatalog) {
    this.states.set(workspaceSkillCatalogMergedKey, value);
  }

  get catalog(): SkillCatalog {
    return this.merged;
  }

  async reload(): Promise<void> {
    await this.loadAll();
    this.onDidChangeEmitter.fire('catalog');
  }

  async reloadSources(ids: readonly string[]): Promise<void> {
    await Promise.all(ids.map((id) => this.reloadSource(id)));
  }

  async load(): Promise<void> {
    await this.ready;
  }

  sessionData(): ISessionSkillCatalogData {
    const currentCatalog = (): SkillCatalog => this.merged;
    const currentPolicy = (): SkillDisablePolicy => this.disablePolicy;
    return {
      _serviceBrand: undefined,
      ready: this.ready,
      onDidChange: this.onDidChange,
      get catalog() {
        return currentCatalog();
      },
      get disablePolicy() {
        return currentPolicy();
      },
    };
  }

  private async loadAll(): Promise<void> {
    for (const s of this.sources) {
      await this.loadSource(s);
    }
    await this.refreshDisablePolicy();
    this.remerge();
  }

  private queuePolicyRefresh(): void {
    void this.refreshDisablePolicy().then(
      () => {
        this.remerge();
        this.onDidChangeEmitter.fire(SKILLS_SECTION);
      },
      (error: unknown) => {
        this.log?.warn(`skills config refresh failed: ${String(error)}`);
      },
    );
  }

  private refreshDisablePolicy(): Promise<void> {
    const run = this.policyRefreshTail.then(async () => {
      const knownPaths: string[] = [];
      for (const { c } of this.contributions.values()) {
        for (const skill of c.skills) knownPaths.push(skill.path);
        for (const skill of c.variants ?? []) knownPaths.push(skill.path);
      }
      this.disablePolicy = await SkillDisablePolicy.create(
        this.config.get<SkillsConfig>(SKILLS_SECTION),
        (path) => realpathOrSelf(this.hostFs, path),
        knownPaths,
      );
    });
    this.policyRefreshTail = run.catch(() => undefined);
    return run;
  }

  private queueSourceChange(source: ISkillSource): void {
    if (this.changedSources.length === 0) {
      queueMicrotask(() => void this.reloadChangedSources().catch(onUnexpectedError));
    }
    this.changedSources.push(source);
  }

  private async reloadChangedSources(): Promise<void> {
    const changed = this.changedSources.splice(0);
    const loaded = new Set<ISkillSource>();
    await Promise.all(
      [...new Set(changed)].map(async (source) => {
        try {
          await this.loadSource(source, false);
          loaded.add(source);
        } catch {
          return;
        }
      }),
    );
    if (loaded.size === 0) return;
    await this.refreshDisablePolicy();
    this.remerge();
    for (const source of changed) {
      if (loaded.has(source)) this.onDidChangeEmitter.fire(source.id);
    }
  }

  private async reloadSource(id: string): Promise<void> {
    const s = this.sources.find((x) => x.id === id);
    if (!s) return;
    await this.loadSource(s, true);
  }

  private loadSource(source: ISkillSource, fireChange = false): Promise<void> {
    const previous = this.sourceLoadTails.get(source) ?? Promise.resolve();
    const current = previous.catch(() => undefined).then(async () => {
      const contribution = await source.load();
      this.contributions.set(source.id, { c: contribution, priority: source.priority });
      if (fireChange) {
        await this.refreshDisablePolicy();
        this.remerge();
        this.onDidChangeEmitter.fire(source.id);
      }
    });
    this.sourceLoadTails.set(source, current);
    const clear = () => {
      if (this.sourceLoadTails.get(source) === current) {
        this.sourceLoadTails.delete(source);
      }
    };
    void current.then(clear, clear);
    return current;
  }

  private remerge(): void {
    const m = new InMemorySkillCatalog(this.disablePolicy);
    const hidden = hiddenFromModelPatterns(this.config);
    const bundled = subSkillPatterns(this.config);
    const apply = <T extends SkillContribution['skills'][number]>(skill: T): T =>
      bundledOf(visibilityOf(skill, hidden), bundled);
    const ordered = [...this.contributions.values()].toSorted((a, b) => a.priority - b.priority);
    for (const { c } of ordered) {
      m.applyContribution({
        ...c,
        skills: c.skills.map(apply),
        variants: (c.variants ?? c.skills).map(apply),
      });
    }
    this.merged = m;
  }
}

function visibilityOf<T extends SkillContribution['skills'][number]>(
  skill: T,
  hidden: readonly string[],
): T {
  if (hidden.length === 0 || skill.metadata.disableModelInvocation === true) return skill;
  if (!isHiddenFromModel(skill.name, hidden)) return skill;
  return { ...skill, metadata: { ...skill.metadata, disableModelInvocation: true } };
}

function bundledOf<T extends SkillContribution['skills'][number]>(
  skill: T,
  bundled: readonly string[],
): T {
  if (bundled.length === 0 || skill.metadata.isSubSkill === true) return skill;
  if (!isHiddenFromModel(skill.name, bundled)) return skill;
  return { ...skill, metadata: { ...skill.metadata, isSubSkill: true } };
}
