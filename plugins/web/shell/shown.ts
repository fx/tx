const shown = (): boolean => !document.hidden;

const watching = (changed: () => void): (() => void) => {
  document.addEventListener("visibilitychange", changed);
  return () => document.removeEventListener("visibilitychange", changed);
};

export { shown, watching };
