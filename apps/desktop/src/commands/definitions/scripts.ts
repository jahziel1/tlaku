import { openScriptsDialog } from '@/features/scripts/scriptsStore';
import type { CommandDef } from '../types';

/**
 * Scripts de diseño (ver `features/scripts`). Abrir el diálogo no ejecuta nada: solo «Vista previa» corre el
 * script, y su resultado es una propuesta que la persona aplica o descarta. Nunca toca la máquina.
 */
export const scriptsCommands: CommandDef[] = [{ id: 'scripts.open', label: 'scripts.cmd.open', category: 'tools', run: () => openScriptsDialog() }];
