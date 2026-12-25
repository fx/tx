const PORT = /:\d*$/u;
const BYTE = "(?:25[0-5]|2[0-4]\\d|1\\d\\d|[1-9]?\\d)";
const ADDRESS = new RegExp(`^(?:${BYTE}(?:\\.${BYTE}){3}|\\[[\\da-f:.]+\\])$`, "u");

export const admitted = (host: string | undefined, names: readonly string[]): boolean => {
  const name = (host ?? "").toLowerCase().replace(PORT, "");
  return name === "localhost" || names.includes(name) || ADDRESS.test(name);
};
