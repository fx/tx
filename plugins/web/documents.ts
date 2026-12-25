import { CLOSED, STATUS } from "./answers.ts";
import type { Plugin } from "./installed.ts";

const LONGEST = 16_384;
const SPECIAL = /[&<>"']/gu;
const ORIGIN = /^https:\/\/[a-z\d.-]+(?::\d{1,5})?$/iu;

const escaped = (text: string): string =>
  text.replace(SPECIAL, (character) => `&#${character.charCodeAt(0)};`);

const html = (status: number, title: string, body: string, policy = CLOSED): Answer => ({
  status,
  headers: { "content-type": "text/html; charset=utf-8", "content-security-policy": policy },
  body: `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width">
<meta name="color-scheme" content="dark">
<title>${escaped(title)}</title>
</head>
<body>${body}</body>
</html>
`,
  gzip: true,
});

const refusal = (status: number, title: string, lines: readonly string[]): Answer =>
  html(status, title, lines.map((line) => `<p>${escaped(line)}</p>`).join(""));

const faces = (plugins: readonly Plugin[]): Answer => {
  if (plugins.length === 0) {
    return refusal(STATUS.served, "Faces", ["No installed plugin has a face."]);
  }
  const items = plugins.map(
    ({ name, description }) =>
      `<li><a href="/${escaped(name)}">${escaped(name)}</a> ${escaped(description)}</li>`,
  );
  return html(STATUS.served, "Faces", `<h1>Faces</h1><ul>${items.join("")}</ul>`);
};

const allowing = (images: readonly string[]): string => {
  const origins = images.filter((image) => image === "https:" || ORIGIN.test(image));
  return [
    "default-src 'none'",
    "script-src 'self'",
    "style-src 'self' 'unsafe-inline'",
    ["img-src 'self' data: blob:", ...new Set(origins)].join(" "),
    "font-src 'self' data:",
    "media-src 'self' blob:",
    "connect-src 'self'",
    "form-action 'self'",
    "base-uri 'none'",
    "frame-ancestors 'none'",
  ].join("; ");
};

const face = (plugin: string, chain: readonly Plugin[]): Answer => {
  const policy = allowing(chain.flatMap(({ images }) => images));
  if (policy.length > LONGEST) {
    return refusal(STATUS.failed, plugin, [
      `${plugin} and the plugins it uses declare too many image origins for one page.`,
    ]);
  }
  return html(STATUS.served, plugin, "", policy);
};

export { face, faces, refusal };
