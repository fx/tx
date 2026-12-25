import { read } from "./address.ts";
import { json, plain, reason, STATUS, sealed } from "./answers.ts";
import { check } from "./check.ts";
import { faces as list, refusal } from "./documents.ts";
import { served } from "./files.ts";
import { admitted } from "./host.ts";
import { directory, faces, type Installed, listing, serves, state } from "./installed.ts";
import { parsed, USAGE } from "./options.ts";
import { face } from "./page.ts";
import { shell } from "./shell.ts";

const MALFORMED = 2;

type Files = ReturnType<typeof shell>;

const start = (installed: Installed): Answer => {
  const plugins = faces(installed);
  const home = plugins.find((plugin) => plugin.home);
  if (home === undefined) {
    return list(plugins);
  }
  return plain(STATUS.elsewhere, `see /${home.name}`, { location: `/${home.name}` });
};

const page = (installed: Installed, plugin: string, at: string): Answer => {
  const found = state(installed, plugin);
  if (found.status === STATUS.served) {
    return face(found.face, found.used, at);
  }
  return refusal(found.status, plugin, found.lines);
};

const answered = async (
  url: string,
  files: Files,
  installed: () => Promise<Installed>,
): Promise<Answer> => {
  const address = read(url);
  switch (address.kind) {
    case "start":
      return start(await installed());
    case "face":
      return page(await installed(), address.plugin, (await files).at);
    case "file":
      if (serves(await installed(), address.marketplace, address.revision)) {
        return served(address.marketplace, address.revision, address.path);
      }
      return plain(STATUS.missing, "no marketplace with a served face is at this address");
    case "check": {
      const [now, { at, updated }] = await Promise.all([installed(), files]);
      return check(now, address.plugin, at, updated(now));
    }
    case "plugins":
      return json(STATUS.served, directory(await installed()));
    case "shell":
      return (await files).answer(address.revision, address.path);
    case "malformed":
      return plain(STATUS.malformed, "the address does not decode to text");
    default:
      return plain(STATUS.missing, "nothing is at this address");
  }
};

const refused = (
  { headers: { host }, method }: Incoming,
  hosts: readonly string[],
): Answer | undefined => {
  if (!admitted(host, hosts)) {
    return plain(
      STATUS.misdirected,
      "tx web does not answer to this host name; start it with --host <name> to allow one",
    );
  }
  if (method !== "GET" && method !== "HEAD") {
    return plain(STATUS.method, "only GET and HEAD are answered", { allow: "GET, HEAD" });
  }
  return undefined;
};

tx.command(async (invocation) => {
  const options = parsed(invocation.args);
  if ("problem" in options) {
    invocation.err(`tx web: ${options.problem}\n${USAGE}\n`);
    return MALFORMED;
  }
  try {
    const installed = listing();
    const files = installed()
      .then(shell)
      .catch((error: unknown) => {
        throw new Error(`the files of web cannot be read: ${reason(error)}`, { cause: error });
      });
    files.catch(() => undefined);
    const answer = async (request: Incoming): Promise<Answer> => {
      try {
        return sealed(
          refused(request, options.hosts) ?? (await answered(request.url, files, installed)),
        );
      } catch (error) {
        invocation.err(`tx web: ${reason(error)}\n`);
        return sealed(plain(STATUS.failed, "tx web failed to answer; its error output says why"));
      }
    };
    const listener = await tx.listen({ address: options.address, answer });
    await files;
    invocation.out(`open http://${listener.address}/ in a browser; stop with Ctrl-C\n`);
    await listener.wait();
    return 0;
  } catch (error) {
    invocation.err(`tx web: ${reason(error)}\n`);
    if (error instanceof TypeError) {
      return MALFORMED;
    }
    return 1;
  }
});
