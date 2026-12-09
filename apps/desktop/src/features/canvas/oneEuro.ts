/**
 * Filtro 1€ (Casiez, Roussel y Vogel, 2012): suaviza el temblor de la mano con un corte bajo cuando
 * el trazo va lento y lo sube con la velocidad para no arrastrar los trazos rápidos. Código propio.
 * Cada eje lleva su propio filtro; el tiempo va en milisegundos y las coordenadas, en píxeles de
 * pantalla (los parámetros están pensados para esa escala).
 */
export interface OneEuroOptions {
  /** Frecuencia de corte mínima (Hz): más baja = más suave y más retraso al ir lento. */
  minCutoff: number;
  /** Cuánto sube el corte con la velocidad: más alta = menos retraso en trazos rápidos. */
  beta: number;
  /** Corte (Hz) del filtro de la derivada. */
  dCutoff: number;
}

export const DEFAULT_ONE_EURO: OneEuroOptions = { minCutoff: 1.2, beta: 0.01, dCutoff: 1 };

/** Coeficiente del filtro de paso bajo exponencial para un corte `cutoff` (Hz) y un paso `dt` (s). */
const alpha = (cutoff: number, dt: number): number => 1 / (1 + 1 / (2 * Math.PI * cutoff * dt));

class Axis {
  private x: number | null = null;
  private dx = 0;

  filter(value: number, dt: number, o: OneEuroOptions): number {
    if (this.x === null) {
      this.x = value;
      return value;
    }
    const rate = (value - this.x) / dt;
    this.dx += alpha(o.dCutoff, dt) * (rate - this.dx);
    const cutoff = o.minCutoff + o.beta * Math.abs(this.dx);
    this.x += alpha(cutoff, dt) * (value - this.x);
    return this.x;
  }
}

export interface OneEuro2D {
  /** Punto filtrado para la muestra `(x, y)` tomada en `tMs`. La primera pasa sin cambios. */
  filter(x: number, y: number, tMs: number): [number, number];
  reset(): void;
}

export function createOneEuro(options: Partial<OneEuroOptions> = {}): OneEuro2D {
  const o = { ...DEFAULT_ONE_EURO, ...options };
  let ax = new Axis();
  let ay = new Axis();
  let last: number | null = null;
  return {
    filter(x, y, tMs) {
      // Dos muestras con el mismo instante (eventos fusionados) no deben dividir entre cero.
      const dt = last === null ? 1 / 60 : Math.max((tMs - last) / 1000, 1e-3);
      last = tMs;
      return [ax.filter(x, dt, o), ay.filter(y, dt, o)];
    },
    reset() {
      ax = new Axis();
      ay = new Axis();
      last = null;
    },
  };
}
