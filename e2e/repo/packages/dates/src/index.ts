export const dayOf = (time: number): number => Math.floor(time / 86_400_000);
export const today = (): number => dayOf(Date.now());
