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
    .command('path')
    .description(t('cli.commandDescriptions.doctorPath'))
    .argument('[shell-command]', t('cli.optionDescriptions.doctorPathShellCommand'))
    .argument('[shell-backup]', t('cli.optionDescriptions.doctorPathShellBackup'))
    .option('--fix', t('cli.optionDescriptions.doctorPathFix'))
    .action(
      async (
        shellCommand: string | undefined,
        shellBackup: string | undefined,
        opts: { fix?: boolean },
      ) => {
        const stdout = deps?.stdout ?? process.stdout;
        const stderr = deps?.stderr ?? process.stderr;
        const exit = deps?.exit ?? ((code: number): never => process.exit(code));
        try {
          const { checkKimiPath } = await import('./doctor-path');
          const message = await checkKimiPath(
            process.argv[1],
            process.env['PATH'] ?? '',
            opts.fix === true,
            shellCommand,
            shellBackup,
          );
          stdout.write(message + '\n');
        } catch (error) {
          stderr.write((error instanceof Error ? error.message : String(error)) + '\n');
          exit(1);
        }
      },
    );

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
