import { useEffect, useRef, useState } from 'react';
import { getApi } from '@/api';
import type { EdgeJointArgs, EdgeJointResult } from '@/api/types';
import { errorMessage } from '@/lib/errors';

export interface EdgeJointPreviewState {
  result: EdgeJointResult | null;
  loading: boolean;
  /** El motor no pudo responder (no es lo mismo que parámetros inválidos, que vienen en `result.error`). */
  failure: string | null;
}

/** Pide al motor el resultado cada vez que cambian los argumentos (con una pausa corta) y descarta respuestas viejas. */
export function useEdgeJointPreview(args: EdgeJointArgs | null, delayMs = 120): EdgeJointPreviewState {
  const [state, setState] = useState<EdgeJointPreviewState>({ result: null, loading: false, failure: null });
  const seq = useRef(0);
  const key = JSON.stringify(args);
  useEffect(() => {
    if (!args) {
      setState({ result: null, loading: false, failure: null });
      return;
    }
    const mine = ++seq.current;
    setState((s) => ({ ...s, loading: true }));
    const timer = setTimeout(() => {
      getApi()
        .applyEdgeJoint(args)
        .then((result) => {
          if (seq.current === mine) setState({ result, loading: false, failure: null });
        })
        .catch((e: unknown) => {
          if (seq.current === mine) setState({ result: null, loading: false, failure: errorMessage(e) });
        });
    }, delayMs);
    return () => clearTimeout(timer);
    // `key` resume los argumentos; `args` cambia de identidad aunque no cambie su contenido.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key, delayMs]);
  return state;
}
