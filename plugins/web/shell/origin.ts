const HIGHEST_PORT = 65_535;
const ORIGIN =
  /^https?:\/\/(?<host>[A-Za-z\d](?:[A-Za-z\d.-]*[A-Za-z\d])?|\[[\dA-Fa-f:.]+\])(?::(?<port>\d{1,5}))?$/u;

const isOrigin = (text: string): boolean => {
  const { port = "1" } = ORIGIN.exec(text)?.groups ?? { port: "0" };
  return Number(port) > 0 && Number(port) <= HIGHEST_PORT;
};

export { HIGHEST_PORT, isOrigin, ORIGIN };
