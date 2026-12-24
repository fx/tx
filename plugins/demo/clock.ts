import { padded } from "./digits.ts";

interface Place {
  textContent: string | null;
}

export const show = (place: Place, now: Date): void => {
  place.textContent = `${padded(now.getHours())}:${padded(now.getMinutes())}`;
};
