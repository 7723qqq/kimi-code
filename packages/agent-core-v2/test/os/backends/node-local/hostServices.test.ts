import { describe, expect, it, spyOn } from 'bun:test';

import { SyncDescriptor } from '#/_base/di/descriptors';
import { HostEnvironmentService } from '#/os/backends/node-local/hostEnvironmentService';
import { HostProcessService } from '#/os/backends/node-local/hostProcessService';
import { windowsBashRuntimeSeed } from '#/os/backends/node-local/hostServices';
import { IHostEnvironment } from '#/os/interface/hostEnvironment';
import { IHostProcessService } from '#/os/interface/hostProcess';

describe('windowsBashRuntimeSeed', () => {
  it('seeds the host environment with the scoped shell path', () => {
    const shellPath = 'D:\\Kimi\\windows-bash\\usr\\bin\\bash.exe';
    const seeds = windowsBashRuntimeSeed({ KIMI_SHELL_PATH: shellPath });
    expect(seeds).toHaveLength(1);
    const [id, descriptor] = seeds[0]!;
    expect(id).toBe(IHostEnvironment);
    expect(descriptor).toBeInstanceOf(SyncDescriptor);
    const hostDescriptor = descriptor as SyncDescriptor<HostEnvironmentService>;
    expect(hostDescriptor.ctor).toBe(HostEnvironmentService);
    expect(hostDescriptor.staticArguments).toEqual([shellPath]);
  });

  it('merges shell environment only for commands spawned through the scoped shell', async () => {
    const shellPath = 'D:\\Kimi\\windows-bash\\usr\\bin\\bash.exe';
    const spawn = spyOn(HostProcessService.prototype, 'spawn').mockResolvedValue(undefined as never);
    try {
      const seeds = windowsBashRuntimeSeed({
        KIMI_SHELL_PATH: shellPath,
        PATH: 'D:\\Kimi\\windows-bash\\usr\\bin;C:\\Windows\\System32',
        HOME: 'D:\\Users\\me',
      });
      expect(seeds).toHaveLength(2);
      const [id, processesValue] = seeds[1]!;
      expect(id).toBe(IHostProcessService);
      const processes = processesValue as IHostProcessService;
      await processes.spawn(shellPath, ['-c', 'pwd'], { env: { KEEP: '1' } });
      expect(spawn).toHaveBeenLastCalledWith(shellPath, ['-c', 'pwd'], {
        env: {
          PATH: 'D:\\Kimi\\windows-bash\\usr\\bin;C:\\Windows\\System32',
          HOME: 'D:\\Users\\me',
          KEEP: '1',
        },
      });
      await processes.spawn('git', ['status'], undefined);
      expect(spawn).toHaveBeenLastCalledWith('git', ['status'], undefined);
    } finally {
      spawn.mockRestore();
    }
  });
});
