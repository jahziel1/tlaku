/**
 * Ajustes propios de la tablet. Se recuerdan en el navegador de la tablet (`localStorage`): no viajan a la
 * computadora, porque cada tablet y cada mano son distintas.
 */
import { create } from 'zustand';
import { readPref, writePref } from '@/lib/platform';

interface TabletSettings {
  /** Barra para zurdos: deshacer y rehacer pasan al lado derecho. */
  leftHanded: boolean;
  setLeftHanded: (v: boolean) => void;
}

export const useTabletSettings = create<TabletSettings>()((set) => ({
  leftHanded: readPref('tablet.leftHanded') === '1',
  setLeftHanded: (v) => {
    writePref('tablet.leftHanded', v ? '1' : '0');
    set({ leftHanded: v });
  },
}));
