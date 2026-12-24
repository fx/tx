interface Place {
  textContent: string | null;
}

const WIDTH = 2;

const padded = (value: number): string => String(value).padStart(WIDTH, "0");

export const show = (place: Place, now: Date): void => {
  place.textContent = `${padded(now.getHours())}:${padded(now.getMinutes())}`;
};
