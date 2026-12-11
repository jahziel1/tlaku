import type { ScriptFailure } from '@/api/types';
import { t } from '@/i18n';
import { create } from 'zustand';

/** Lo último que calculó el script (se muestra al volver de la vista previa). */
export interface ScriptResult {
  ms: number;
  ops: number;
  notes: string[];
}

/**
 * Estado del diálogo «Scripts de diseño»: el código, el archivo, si está calculando y el último
 * resultado o error. La lógica (abrir, guardar, calcular la vista previa) vive en `scriptActions.ts`.
 * El diálogo NUNCA ejecuta nada por sí solo: solo la acción «Vista previa» lo hace.
 */
export interface ScriptsState {
  open: boolean;
  source: string;
  /** Nombre del archivo abierto o guardado (para mostrar), si lo hay. */
  fileName: string | null;
  running: boolean;
  error: ScriptFailure | null;
  result: ScriptResult | null;
  /** El código vino de un archivo: se recuerda revisarlo antes de ejecutarlo. */
  fromFile: boolean;
}

export const useScripts = create<ScriptsState>()(() => ({
  open: false,
  source: '',
  fileName: null,
  running: false,
  error: null,
  result: null,
  fromFile: false,
}));

/** Abre el diálogo; la primera vez trae un script de ejemplo (en el idioma de la interfaz). */
export function openScriptsDialog(): void {
  useScripts.setState((s) => ({ open: true, source: s.source === '' ? t('scripts.example') : s.source }));
}

export function closeScriptsDialog(): void {
  useScripts.setState({ open: false });
}

/** Cambia el código a mano: el error y el resultado anteriores ya no corresponden. */
export function setScriptSource(source: string): void {
  useScripts.setState({ source, error: null, result: null });
}

/** Pone el código de un archivo en el editor **sin ejecutarlo** ni inspeccionarlo. */
export function loadScriptText(text: string, fileName: string | null): void {
  useScripts.setState({ open: true, source: text, fileName, error: null, result: null, fromFile: true });
}
