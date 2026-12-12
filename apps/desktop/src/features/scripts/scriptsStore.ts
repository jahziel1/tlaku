import type { ScriptFailure, ScriptMeta, ScriptMineInfo, ScriptValue } from '@/api/types';
import { t } from '@/i18n';
import { create } from 'zustand';
import { reconcileValues, defaultValues, type ScriptValues } from './paramValues';

/** Lo último que calculó el script (se muestra al volver de la vista previa). */
export interface ScriptResult {
  ms: number;
  ops: number;
  notes: string[];
}

/**
 * Estado del diálogo «Scripts de diseño»: el código, el archivo, si está calculando, el último
 * resultado o error y el formulario de `params`. La lógica (abrir, guardar, leer los parámetros, calcular la vista
 * previa) vive en `scriptActions.ts`. El diálogo NUNCA corre `run` por sí solo: solo la acción «Vista previa» lo hace.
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
  /** Lo que declara el código `metaFor` (`script_inspect`); `null` mientras no se haya leído o si falló. */
  meta: ScriptMeta | null;
  /** El código del que salió `meta` (si es distinto de `source`, el formulario está desactualizado). */
  metaFor: string | null;
  inspecting: boolean;
  /** Por qué no se pudo leer la declaración (no es el error de «Vista previa»: mientras se escribe es normal). */
  inspectError: ScriptFailure | null;
  /** Leer la declaración sola, con retardo, al escribir. Un script que viene de un archivo espera a que la persona lo pida. */
  autoInspect: boolean;
  /** El formulario: valores actuales, por clave de parámetro. */
  values: ScriptValues;
  /** Valores recordados por script (por nombre) durante la sesión. */
  remembered: Record<string, ScriptValues>;
  /** El último código cargado o guardado: si `source` difiere, hay cambios que cargar un ejemplo perdería. */
  savedSource: string;
  /** Un ejemplo que espera la segunda pulsación para reemplazar un código con cambios. */
  pendingExample: string | null;
  /** «Ajustar» en la propuesta: al volver al diálogo, el foco va al formulario. */
  focusForm: boolean;
  /** «Mis scripts»: lo guardado en la carpeta de la app (solo nombres, fechas y tamaños: no se lee su código). */
  mine: ScriptMineInfo[];
  /** El nombre con el que el código del editor está en «Mis scripts» (si se abrió de ahí o se guardó ahí). */
  mineName: string | null;
  /** El nombre que se va a usar al pulsar «Guardar en Mis scripts». */
  mineDraft: string;
  /** Una acción de «Mis scripts» que espera la segunda pulsación: borrar, o reemplazar uno que ya existe. */
  minePending: { kind: 'delete' | 'overwrite'; name: string } | null;
}

/** El estado de partida del diálogo (también lo usan las pruebas para empezar limpias). */
export const initialScripts = (): ScriptsState => ({
  open: false,
  source: '',
  fileName: null,
  running: false,
  error: null,
  result: null,
  fromFile: false,
  meta: null,
  metaFor: null,
  inspecting: false,
  inspectError: null,
  autoInspect: true,
  values: {},
  remembered: {},
  savedSource: '',
  pendingExample: null,
  focusForm: false,
  mine: [],
  mineName: null,
  mineDraft: '',
  minePending: null,
});

export const useScripts = create<ScriptsState>()(initialScripts);

/** Abre el diálogo; la primera vez trae un script de ejemplo (en el idioma de la interfaz). */
export function openScriptsDialog(): void {
  useScripts.setState((s) => {
    const source = s.source === '' ? t('scripts.example') : s.source;
    return { open: true, source, savedSource: s.source === '' ? source : s.savedSource };
  });
}

export function closeScriptsDialog(): void {
  useScripts.setState({ open: false });
}

/** Cambia el código a mano: el error y el resultado anteriores ya no corresponden y el formulario se vuelve a leer. */
export function setScriptSource(source: string): void {
  useScripts.setState({ source, error: null, result: null, autoInspect: true, pendingExample: null });
}

/** Pone el código de un archivo en el editor **sin ejecutarlo** ni leer su declaración. */
export function loadScriptText(text: string, fileName: string | null): void {
  useScripts.setState({ open: true, source: text, savedSource: text, fileName, error: null, result: null, fromFile: true, autoInspect: false, pendingExample: null, inspectError: null, mineName: null, minePending: null });
}

/** Deja un script que la app trae (un ejemplo) en el editor. Los valores recordados de la sesión se conservan. */
export function loadBuiltInScript(text: string): void {
  useScripts.setState({ source: text, savedSource: text, fileName: null, error: null, result: null, fromFile: false, autoInspect: true, pendingExample: null, inspectError: null, mineName: null, minePending: null });
}

/** Lo que dejó la lectura de la declaración: el formulario con los valores que sirvan (los actuales, los recordados o los `default`). */
export function applyMeta(source: string, meta: ScriptMeta): void {
  useScripts.setState((s) => {
    const values = reconcileValues(meta.params, s.values, s.remembered[meta.name]);
    return { meta, metaFor: source, inspecting: false, inspectError: null, values, remembered: { ...s.remembered, [meta.name]: values } };
  });
}

/** Cambia el valor de un parámetro y lo recuerda para este script durante la sesión. */
export function setParamValue(key: string, value: ScriptValue): void {
  useScripts.setState((s) => {
    const values = { ...s.values, [key]: value };
    return { values, error: null, result: null, remembered: s.meta ? { ...s.remembered, [s.meta.name]: values } : s.remembered };
  });
}

/** Vuelve el formulario a los valores por omisión del script. */
export function resetParams(): void {
  useScripts.setState((s) => {
    if (!s.meta) return {};
    const values = defaultValues(s.meta.params);
    return { values, error: null, result: null, remembered: { ...s.remembered, [s.meta.name]: values } };
  });
}

/** «Ajustar» en la propuesta del script: el diálogo vuelve con los valores conservados y el foco en el formulario. */
export function requestAdjust(): void {
  useScripts.setState({ focusForm: true });
}
