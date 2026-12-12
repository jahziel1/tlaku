import { useStore } from '@/store';

/**
 * El ancho y el alto de la cama del perfil de máquina activo, para `tlaku.doc.bed_mm`, o `null` si no hay perfil
 * (o su cama no sirve). Son solo esos dos números: ni el nombre del perfil ni el puerto salen hacia el script.
 * En la tablet el perfil llega con el documento (`get_device`), así que es el mismo dato.
 */
export function activeBedMm(): [number, number] | null {
  const s = useStore.getState();
  const device = s.devices.find((d) => d.id === s.activeDeviceId) ?? s.devices[0];
  if (!device) return null;
  const [w, h] = device.bed;
  return Number.isFinite(w) && Number.isFinite(h) && w > 0 && h > 0 ? [w, h] : null;
}
