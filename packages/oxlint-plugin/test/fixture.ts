type Pure<F> = F;

export const required: Pure<() => number> = () => 1;
export const free = () => 1;
