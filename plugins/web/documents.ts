import { CLOSED, STATUS } from "./answers.ts";
import type { Plugin } from "./installed.ts";

interface Page {
  readonly status: number;
  readonly title: string;
  readonly body: string;
  readonly head?: string;
  readonly policy?: string;
}

const SPECIAL = /[&<>"']/gu;

const escaped = (text: string): string =>
  text.replace(SPECIAL, (character) => `&#${character.charCodeAt(0)};`);

const html = ({ status, title, body, head = "", policy = CLOSED }: Page): Answer => ({
  status,
  headers: { "content-type": "text/html; charset=utf-8", "content-security-policy": policy },
  body: `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width">
<meta name="color-scheme" content="dark">
<title>${escaped(title)}</title>
${head}
</head>
<body>${body}</body>
</html>
`,
  gzip: true,
});

const refusal = (status: number, title: string, lines: readonly string[]): Answer =>
  html({ status, title, body: lines.map((line) => `<p>${escaped(line)}</p>`).join("") });

const faces = (plugins: readonly Plugin[]): Answer => {
  if (plugins.length === 0) {
    return refusal(STATUS.served, "Faces", ["No installed plugin has a face."]);
  }
  const items = plugins.map(
    ({ name, description }) =>
      `<li><a href="/${escaped(name)}">${escaped(name)}</a> ${escaped(description ?? "")}</li>`,
  );
  return html({
    status: STATUS.served,
    title: "Faces",
    body: `<h1>Faces</h1><ul>${items.join("")}</ul>`,
  });
};

export { faces, html, refusal };
