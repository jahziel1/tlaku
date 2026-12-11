/**
 * Diccionario en inglés. Mismas claves que `es.ts`, un archivo por área en `en/`. Una clave que
 * falte aquí se muestra en español (ver `t()`); `i18n.test.ts` exige que no falte ninguna.
 */
import type { I18nKey } from './index';
import { base } from './en/base';
import { arrange } from './en/arrange';
import { design } from './en/design';
import { art } from './en/art';
import { camera } from './en/camera';
import { devices } from './en/devices';
import { fileio } from './en/fileio';
import { canvas } from './en/canvas';
import { catalog } from './en/catalog';
import { codes } from './en/codes';
import { help } from './en/help';
import { history } from './en/history';
import { layers } from './en/layers';
import { machine } from './en/machine';
import { mset } from './en/mset';
import { materials } from './en/materials';
import { nodes } from './en/nodes';
import { preview } from './en/preview';
import { prefs } from './en/prefs';
import { remote } from './en/remote';
import { live } from './en/live';
import { bundle } from './en/bundle';
import { text } from './en/text';
import { trace } from './en/trace';
import { variables } from './en/variables';
import { nest } from './en/nest';
import { printcut } from './en/printcut';
import { galvo } from './en/galvo';
import { lhymicro } from './en/lhymicro';
import { ruida } from './en/ruida';
import { shapes } from './en/shapes';
import { review } from './en/review';
import { tiling } from './en/tiling';
import { simple } from './en/simple';
import { a11y } from './en/a11y';
import { tabs } from './en/tabs';
import { silence } from './en/silence';
import { telemetry } from './en/telemetry';
import { parts } from './en/parts';
import { costs } from './en/costs';
import { versions } from './en/versions';
import { queue } from './en/queue';
import { scripts } from './en/scripts';
import { tablet } from './en/tablet';

export const en: { [K in I18nKey]?: string } = {
  ...base,
  ...arrange,
  ...art,
  ...design,
  ...camera,
  ...devices,
  ...fileio,
  ...canvas,
  ...catalog,
  ...codes,
  ...help,
  ...history,
  ...layers,
  ...machine,
  ...mset,
  ...materials,
  ...nodes,
  ...preview,
  ...prefs,
  ...remote,
  ...live,
  ...bundle,
  ...text,
  ...variables,
  ...trace,
  ...nest,
  ...printcut,
  ...ruida,
  ...lhymicro,
  ...galvo,
  ...shapes,
  ...tiling,
  ...review,
  ...simple,
  ...a11y,
  ...tabs,
  ...silence,
  ...parts,
  ...costs,
  ...versions,
  ...queue,
  ...scripts,
  ...tablet,
  ...telemetry,
};
