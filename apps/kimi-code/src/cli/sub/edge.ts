import { type Command, InvalidArgumentError } from 'commander';

import { t } from '#/i18n';
import {
  DEFAULT_EDGE_GPU_PORT,
  DEFAULT_EDGE_GUARD_MODE,
  DEFAULT_EDGE_NPU_PORT,
  formatEdgeStackStatus,
  parseEdgeGuardMode,
  probeEdgeStackStatus,
  startEdgeStack,
  stopEdgeStack,
  type EdgeGuardMode,
} from '#/utils/edge-stack';

function parsePort(value: string): number {
  const parsed = Number(value);
  if (!Number.isInteger(parsed) || parsed < 1 || parsed > 65535) {
    throw new InvalidArgumentError(`Invalid port: ${value}`);
  }
  return parsed;
}

function parseModeOption(value: string): EdgeGuardMode {
  const parsed = parseEdgeGuardMode(value);
  if (parsed === undefined) {
    throw new InvalidArgumentError(t('cli.edge.invalidMode', { value }));
  }
  return parsed;
}

export function registerEdgeCommand(parent: Command): void {
  const edge = parent.command('edge').description(t('cli.commandDescriptions.edge'));

  edge
    .command('start')
    .description(t('cli.commandDescriptions.edgeStart'))
    .option('--mode <mode>', t('cli.edge.guardModeOption'), parseModeOption, DEFAULT_EDGE_GUARD_MODE)
    .option('--npu-port <number>', t('cli.edge.npuPortOption'), parsePort, DEFAULT_EDGE_NPU_PORT)
    .option('--gpu-port <number>', t('cli.edge.gpuPortOption'), parsePort, DEFAULT_EDGE_GPU_PORT)
    .option('--build', t('cli.edge.buildOption'), false)
    .action(async (options: { mode: EdgeGuardMode; npuPort: number; gpuPort: number; build: boolean }) => {
      try {
        const status = await startEdgeStack({
          guardMode: options.mode,
          npuPort: options.npuPort,
          gpuPort: options.gpuPort,
          build: options.build,
        });
        process.stdout.write(`${formatEdgeStackStatus(status)}\n`);
      } catch (error) {
        process.stderr.write(`${error instanceof Error ? error.message : String(error)}\n`);
        process.exit(1);
      }
    });

  edge
    .command('stop')
    .description(t('cli.commandDescriptions.edgeStop'))
    .option('--npu-port <number>', t('cli.edge.npuPortOption'), parsePort, DEFAULT_EDGE_NPU_PORT)
    .option('--gpu-port <number>', t('cli.edge.gpuPortOption'), parsePort, DEFAULT_EDGE_GPU_PORT)
    .action(async (options: { npuPort: number; gpuPort: number }) => {
      try {
        const status = await stopEdgeStack({
          npuPort: options.npuPort,
          gpuPort: options.gpuPort,
        });
        process.stdout.write(`${formatEdgeStackStatus(status)}\n`);
      } catch (error) {
        process.stderr.write(`${error instanceof Error ? error.message : String(error)}\n`);
        process.exit(1);
      }
    });

  edge
    .command('status')
    .description(t('cli.commandDescriptions.edgeStatus'))
    .option('--npu-port <number>', t('cli.edge.npuPortOption'), parsePort, DEFAULT_EDGE_NPU_PORT)
    .option('--gpu-port <number>', t('cli.edge.gpuPortOption'), parsePort, DEFAULT_EDGE_GPU_PORT)
    .option('--json', t('cli.edge.outputJsonOption'), false)
    .action(async (options: { npuPort: number; gpuPort: number; json: boolean }) => {
      try {
        const status = await probeEdgeStackStatus({
          npuPort: options.npuPort,
          gpuPort: options.gpuPort,
        });
        if (options.json) {
          process.stdout.write(`${JSON.stringify(status)}\n`);
        } else {
          process.stdout.write(`${formatEdgeStackStatus(status)}\n`);
        }
      } catch (error) {
        process.stderr.write(`${error instanceof Error ? error.message : String(error)}\n`);
        process.exit(1);
      }
    });
}
