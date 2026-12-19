import type { Command } from 'commander';

import { t } from '#/i18n';

import type { DoctorDeps } from './doctor';

export function registerDoctorCommand(parent: Command, deps?: Partial<DoctorDeps>): void {
  const doctor = parent
    .command('doctor')
    .description(t('cli.commandDescriptions.doctor'))
    .action(async () => {
      const { runDoctorCli } = await import('./doctor');
      await runDoctorCli({}, deps);
    });

  doctor
    .command('config')
    .description(t('cli.commandDescriptions.doctorConfig'))
    .argument('[path]', t('cli.optionDescriptions.doctorConfigPath'))
    .action(async (path: string | undefined) => {
      const { runDoctorCli } = await import('./doctor');
      await runDoctorCli({ target: 'config', path }, deps);
    });

  doctor
    .command('tui')
    .description(t('cli.commandDescriptions.doctorTui'))
    .argument('[path]', t('cli.optionDescriptions.doctorTuiPath'))
    .action(async (path: string | undefined) => {
      const { runDoctorCli } = await import('./doctor');
      await runDoctorCli({ target: 'tui', path }, deps);
    });

  doctor
    .command('guard')
    .description(t('cli.commandDescriptions.doctorGuard'))
    .argument('[path]', t('cli.optionDescriptions.doctorConfigPath'))
    .option('--json', t('cli.optionDescriptions.doctorGuardJson'))
    .option('--export-dataset <file>', t('cli.optionDescriptions.doctorGuardExport'))
    .action(
      async (
        path: string | undefined,
        opts: { json?: boolean; exportDataset?: string },
      ) => {
        const { runDoctorGuardCli } = await import('./doctor-guard');
        await runDoctorGuardCli(
          { configPath: path, json: opts.json, exportDataset: opts.exportDataset },
          deps,
        );
      },
    );
}
