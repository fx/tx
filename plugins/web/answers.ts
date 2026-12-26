const STATUS = {
  served: 200,
  elsewhere: 302,
  malformed: 400,
  withheld: 403,
  missing: 404,
  method: 405,
  live: 409,
  large: 413,
  misdirected: 421,
  unparsable: 422,
  lengthy: 431,
  failed: 500,
  unsupported: 501,
  unreached: 502,
  broken: 503,
} as const;

const CLOSED = "default-src 'none'; frame-ancestors 'none'";

const TEXT = "text/plain; charset=utf-8";

const LARGEST = 49_152;

const HEADERS = {
  "cross-origin-resource-policy": "same-origin",
  "x-content-type-options": "nosniff",
  "referrer-policy": "no-referrer",
  "content-security-policy": CLOSED,
  "cache-control": "no-store",
};

const sealed = (answer: Answer): Answer => {
  const headers = { ...HEADERS, ...answer.headers };
  if (Object.values(headers).join("").length > LARGEST) {
    throw new Error("the headers of an answer are too long to send");
  }
  return { ...answer, headers };
};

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

const json = (status: number, value: unknown): Answer => ({
  status,
  headers: { "content-type": "application/json" },
  body: JSON.stringify(value),
  gzip: true,
});

const reason = (error: unknown): string => {
  if (error instanceof Error) {
    return error.message;
  }
  return String(error);
};

export { CLOSED, json, plain, reason, STATUS, sealed, TEXT };
