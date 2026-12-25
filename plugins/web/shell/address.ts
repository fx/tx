const FORBIDDEN_HOST = /[%<>^|]/u;

export const located = (text: string): URL | undefined => {
  const address = URL.parse(text);
  if (address === null || FORBIDDEN_HOST.test(address.hostname)) {
    return undefined;
  }
  return address;
};
