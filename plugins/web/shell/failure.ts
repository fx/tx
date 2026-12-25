export const said = (error: unknown): string => {
  try {
    return String(error);
  } catch {
    return "What was thrown cannot be shown as text.";
  }
};
