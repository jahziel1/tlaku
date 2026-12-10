export function gitCommit(): string | null;
export function buildId(version: string, commit: string | null | undefined): string;
export function collectPrecache(distDir: string): string[];
export function swScript(): string;
export function renderSw(args: { build: string; precache: readonly string[] }): string;
export function generateSw(args: { distDir: string; version: string; commit: string | null }): {
  build: string;
  precache: string[];
};
