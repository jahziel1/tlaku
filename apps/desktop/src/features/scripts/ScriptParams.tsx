import { useEffect, useId, useState } from 'react';
import type { ScriptParam } from '@/api/types';
import { getLanguage, t } from '@/i18n';
import { useStore, tabDoc } from '@/store';
import { clampNumber, paramLabel } from './paramValues';
import { inspectScript } from './scriptActions';
import { resetParams, setParamValue, useScripts } from './scriptsStore';

type NumberParam = Extract<ScriptParam, { type: 'number' | 'integer' }>;

/** Un número: el cuadro guarda lo que se teclea y el valor acotado se fija al salir del campo (Rust lo vuelve a acotar al ejecutar). */
function NumberField({ p, id }: { p: NumberParam; id: string }) {
  const value = useScripts((s) => s.values[p.key]);
  const [draft, setDraft] = useState(String(value ?? p.default));
  useEffect(() => {
    // El valor cambió desde fuera (valores originales, otro script): el cuadro lo sigue.
    setDraft((d) => (Number(d) === value && d.trim() !== '' ? d : String(value ?? p.default)));
  }, [value, p.default]);
  return (
    <input
      id={id}
      type="number"
      inputMode={p.type === 'integer' ? 'numeric' : 'decimal'}
      min={p.min}
      max={p.max}
      step={p.type === 'integer' ? 1 : (p.step ?? 'any')}
      value={draft}
      onChange={(e) => {
        setDraft(e.target.value);
        const n = e.target.valueAsNumber;
        if (Number.isFinite(n)) setParamValue(p.key, n);
      }}
      onBlur={() => {
        const n = Number(draft);
        const fixed = draft.trim() !== '' && Number.isFinite(n) ? clampNumber(p, n) : p.default;
        setDraft(String(fixed));
        setParamValue(p.key, fixed);
      }}
    />
  );
}

function Field({ p }: { p: ScriptParam }) {
  const id = useId();
  const hintId = useId();
  const listId = useId();
  const lang = getLanguage();
  const value = useScripts((s) => s.values[p.key]);
  const layers = useStore((s) => tabDoc(s, s.activeTabId)?.layers);
  const label = paramLabel(p, lang) + ('unit' in p && p.unit ? ` (${p.unit})` : '');

  if (p.type === 'bool') {
    return (
      <div className="scripts__field scripts__field--check">
        <input id={id} type="checkbox" checked={value === true} onChange={(e) => setParamValue(p.key, e.target.checked)} />
        <label htmlFor={id}>{label}</label>
      </div>
    );
  }
  if (p.type === 'list') {
    const lines = Array.isArray(value) ? value : p.default;
    const used = lines.filter((l) => l.trim() !== '').length;
    return (
      <div className="scripts__field scripts__field--wide">
        <label htmlFor={id}>{label}</label>
        <textarea id={id} aria-describedby={hintId} rows={Math.min(8, Math.max(3, lines.length + 1))} value={lines.join('\n')} spellCheck={false} onChange={(e) => setParamValue(p.key, e.target.value.split('\n'))} />
        <span id={hintId} className="hint">
          {t('scripts.params.count', { n: used, max: p.max_items })}
        </span>
      </div>
    );
  }
  return (
    <div className="scripts__field">
      <label htmlFor={id}>{label}</label>
      {(p.type === 'number' || p.type === 'integer') && <NumberField p={p} id={id} />}
      {p.type === 'text' && <input id={id} type="text" maxLength={p.max_length} value={typeof value === 'string' ? value : p.default} onChange={(e) => setParamValue(p.key, e.target.value)} />}
      {p.type === 'choice' && (
        <select id={id} value={typeof value === 'string' ? value : p.default} onChange={(e) => setParamValue(p.key, e.target.value)}>
          {p.options.map((o) => (
            <option key={o.value} value={o.value}>
              {lang === 'en' && o.label_en ? o.label_en : o.label}
            </option>
          ))}
        </select>
      )}
      {p.type === 'layer' && (
        <>
          <input id={id} type="text" list={listId} aria-describedby={hintId} maxLength={100} value={typeof value === 'string' ? value : p.default} onChange={(e) => setParamValue(p.key, e.target.value)} />
          <datalist id={listId}>
            {(layers ?? []).map((l) => (
              <option key={l.color} value={l.name} />
            ))}
          </datalist>
          <span id={hintId} className="hint">
            {t('scripts.params.layerHint')}
          </span>
        </>
      )}
    </div>
  );
}

/**
 * Formulario de `params`: se arma con la declaración que devolvió `script_inspect`. Un campo por parámetro (números,
 * texto, lista, casilla, opciones y capa). Los valores se recuerdan por script durante la sesión y Rust los vuelve a
 * validar y acotar al ejecutar.
 */
export function ScriptParams() {
  const { meta, metaFor, source, inspecting, inspectError, autoInspect } = useScripts();
  const stale = metaFor !== source;

  if (!meta || meta.params.length === 0) {
    if (inspectError) {
      return (
        <p className="hint hint--danger" role="status">
          {t('scripts.params.error', { message: inspectError.message })}
        </p>
      );
    }
    if (!autoInspect && stale) {
      // Un script de un archivo: leer su declaración lo evalúa en el motor aislado; se hace cuando la persona lo pide.
      return (
        <div className="scripts__params-foot">
          <button type="button" className="btn" onClick={() => void inspectScript()} disabled={inspecting}>
            {inspecting ? t('scripts.params.reading') : t('scripts.params.read')}
          </button>
          <span className="hint">{t('scripts.params.readHint')}</span>
        </div>
      );
    }
    return null;
  }

  return (
    <fieldset className="scripts__params" data-testid="script-params" aria-busy={inspecting || stale}>
      <legend>{t('scripts.params.title')}</legend>
      <div className="scripts__fields">
        {meta.params.map((p) => (
          <Field key={`${meta.name}/${p.key}/${p.type}`} p={p} />
        ))}
      </div>
      <div className="scripts__params-foot">
        <button type="button" className="btn" onClick={resetParams}>
          {t('scripts.params.reset')}
        </button>
        {inspectError && (
          <span className="hint hint--danger" role="status">
            {t('scripts.params.error', { message: inspectError.message })}
          </span>
        )}
      </div>
    </fieldset>
  );
}
