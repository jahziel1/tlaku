import circle from './examples/texto-en-circulo.tlakuscript?raw';
import plates from './examples/placas-con-nombres.tlakuscript?raw';
import grid from './examples/rejilla-numerada.tlakuscript?raw';
import type { I18nKey } from '@/i18n';

/**
 * Los tres scripts de ejemplo que trae la app (`docs/diseno-scripts.md`, sección 3.6). Son archivos `.tlakuscript`
 * normales; el motor de Rust corre cada uno en sus pruebas (`crates/tlaku-script/tests/examples.rs`).
 */
export interface ScriptExample {
  id: 'grid' | 'circle' | 'plates';
  title: I18nKey;
  source: string;
}

export const SCRIPT_EXAMPLES: readonly ScriptExample[] = [
  { id: 'grid', title: 'scripts.examples.grid', source: grid },
  { id: 'circle', title: 'scripts.examples.circle', source: circle },
  { id: 'plates', title: 'scripts.examples.plates', source: plates },
];
