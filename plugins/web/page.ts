import { STATUS } from "./answers.ts";
import { html } from "./documents.ts";
import { type Plugin, revision } from "./installed.ts";
import { allowing } from "./policy.ts";
import { base64, digest } from "./sha256.ts";

const RESERVED = /[%?#\\\t\n\r]/gu;
const UNSAFE = /[<\u0080-\u{10ffff}]/gu;
const HEX = 16;
const DIGITS = 4;

const MODULES = {
  react: "react/react.js",
  "react/jsx-runtime": "react/jsx-runtime.js",
  "react-dom": "react/react-dom.js",
  "react-dom/client": "react/react-dom-client.js",
  "tx:web": "shell/web.tsx",
};

const CAPABILITIES = ["browse", "clipboard", "fetch", "plugins", "storage"];

const escaped = (character: string): string =>
  character
    .split("")
    .map((unit) => `\\u${unit.charCodeAt(0).toString(HEX).padStart(DIGITS, "0")}`)
    .join("");

const inert = (value: unknown): string => JSON.stringify(value).replace(UNSAFE, escaped);

const address = ({ marketplace }: Plugin, path: string): string =>
  `/-/m/${marketplace.name}/${revision(marketplace)}/${path.replace(RESERVED, encodeURIComponent)}`;

const inside = (shell: string, path: string): string => `/-/shell/${shell}/${path}`;

const offers = (
  plugin: Plugin,
  used: readonly Plugin[],
  shell: string,
): ReadonlyMap<string, string> => {
  const offered = used
    .filter(({ name, module }) => name !== plugin.name && module !== "")
    .map((provider) => [`tx:${provider.name}`, address(provider, provider.module)] as const);
  const modules = Object.entries(MODULES).map(
    ([name, path]) => [name, inside(shell, path)] as const,
  );
  return new Map([...offered, ...modules]);
};

const face = (plugin: Plugin, used: readonly Plugin[], shell: string): Answer => {
  const imports = inert({ imports: Object.fromEntries(offers(plugin, used, shell)) });
  const styles = used.flatMap((user) => user.styles.map((path) => address(user, path)));
  const page = {
    plugin: plugin.name,
    module: address(plugin, plugin.module),
    version: tx.version,
    capabilities: CAPABILITIES.filter(
      (name) =>
        plugin.capabilities.includes(name) ||
        (name === "fetch" && used.some(({ capabilities }) => capabilities.includes(name))),
    ),
    styles: [...new Set([inside(shell, "shell/shell.css"), ...styles])],
  };
  const hash = base64(digest(Uint8Array.from(imports, (character) => character.charCodeAt(0))));
  return html({
    status: STATUS.served,
    title: plugin.name,
    policy: allowing(
      used.flatMap(({ images }) => images),
      hash,
    ),
    head: `<script type="importmap">${imports}</script>
<script type="application/json" id="tx-page">${inert(page)}</script>
<script type="module" src="${inside(shell, "shell/main.tsx")}"></script>`,
    body: '<div id="tx-root"></div>',
  });
};

export { address, face, offers };
