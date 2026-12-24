const WIDTH = 2;

export const padded = (value: number): string => String(value).padStart(WIDTH, "0");
