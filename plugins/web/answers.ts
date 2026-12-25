const STATUS = {
  served: 200,
  elsewhere: 302,
  malformed: 400,
  withheld: 403,
  missing: 404,
  method: 405,
  misdirected: 421,
  unparsable: 422,
  failed: 500,
  apart: 501,
  broken: 503,
} as const;

const CLOSED = "default-src 'none'; frame-ancestors 'none'";

const TEXT = "text/plain; charset=utf-8";

const HEADERS = {
  "cross-origin-resource-policy": "same-origin",
  "x-content-type-options": "nosniff",
  "referrer-policy": "no-referrer",
  "content-security-policy": CLOSED,
  "cache-control": "no-store",
};

const sealed = (answer: Answer): Answer => ({
  ...answer,
  headers: { ...HEADERS, ...answer.headers },
});

const plain = (
  status: number,
  text: string,
  headers: Readonly<Record<string, string>> = {},
): Answer => ({
  status,
  headers: { "content-type": TEXT, ...headers },
  body: `${text}\n`,
  gzip: true,
});

const reason = (error: unknown): string => {
  if (error instanceof Error) {
    return error.message;
  }
  return String(error);
};

export { CLOSED, plain, reason, STATUS, sealed, TEXT };
