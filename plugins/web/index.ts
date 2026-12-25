import { read } from "./address.ts";
import { plain, reason, STATUS, sealed } from "./answers.ts";
import { check } from "./check.ts";
import { planned as credentials, type Planned } from "./credentials.ts";
import { faces as list, refusal } from "./documents.ts";
import { events } from "./events.ts";
import { served } from "./files.ts";
import { hook, planned as hooks } from "./hook.ts";
import { admitted } from "./host.ts";
import { faces, type Installed, type Listing, listing, serves, state } from "./installed.ts";
import { parsed, USAGE } from "./options.ts";
import { face } from "./page.ts";
import { relay } from "./relay.ts";
import { shell } from "./shell.ts";
import { planned as types } from "./types.ts";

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
    return face(installed, found.face, found.used, at);
  }
  return refusal(found.status, plugin, found.lines);
};

const methods = (kind: string): string => {
  if (kind === "fetch" || kind === "hook") {
    return "POST";
  }
  return "GET, HEAD";
};

const answered = async (
  request: Incoming,
  files: Files,
  installed: Listing,
  err: Invocation["err"],
): Promise<Answer> => {
  const address = read(request.url);
  const allow = methods(address.kind);
  if (!allow.split(", ").includes(request.method)) {
    const said = allow.replace(",", " and");
    return plain(STATUS.method, `this address answers only ${said}`, { allow });
  }
  switch (address.kind) {
    case "start":
      return start(await installed.latest());
    case "face":
      return page(await installed.latest(), address.plugin, (await files).at);
    case "file":
      if (serves(await installed.latest(), address.marketplace, address.revision)) {
        return served(address.marketplace, address.revision, address.path);
      }
      return plain(STATUS.missing, "no marketplace with a served face is at this address");
    case "check": {
      const [now, { at, updated }] = await Promise.all([installed.latest(), files]);
      return check(now, address.plugin, at, updated(now));
    }
    case "fetch":
      return relay(request, address.plugin, await installed.latest());
    case "hook":
      return hook(request, address.marketplace, err);
    case "events":
      return events(request, installed, err);
    case "shell":
      return (await files).answer(address.revision, address.path);
    case "malformed":
      return plain(STATUS.malformed, "the address does not decode to text");
    default:
      return plain(STATUS.missing, "nothing is at this address");
  }
};

const refused = ({ headers: { host } }: Incoming, hosts: readonly string[]): Answer | undefined => {
  if (!admitted(host, hosts)) {
    return plain(
      STATUS.misdirected,
      "tx web does not answer to this host name; start it with --host <name> to allow one",
    );
  }
  return undefined;
};

const misused = ({ err }: Invocation, problem: string): number => {
  err(`tx web: ${problem}\n${USAGE}\n`);
  return MALFORMED;
};

const serve = async (invocation: Invocation): Promise<number> => {
  const options = parsed(invocation.args);
  if ("problem" in options) {
    return misused(invocation, options.problem);
  }
  const installed = listing();
  const files = installed
    .latest()
    .then(shell)
    .catch((error: unknown) => {
      throw new Error(`the files of web cannot be read: ${reason(error)}`, { cause: error });
    });
  files.catch(() => undefined);
  const answer = async (request: Incoming): Promise<Answer> => {
    try {
      return sealed(
        refused(request, options.hosts) ??
          (await answered(request, files, installed, invocation.err)),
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
};

const keep = (invocation: Invocation, plan: Planned): number | Promise<number> => {
  if ("problem" in plan) {
    return misused(invocation, plan.problem);
  }
  return plan(invocation);
};

tx.command(async (invocation) => {
  const [first, ...rest] = invocation.args;
  try {
    if (first === "credential") {
      return await keep(invocation, credentials(rest));
    }
    if (first === "hook") {
      return await keep(invocation, hooks(rest));
    }
    if (first === "types") {
      return await keep(invocation, types(rest));
    }
    return await serve(invocation);
  } catch (error) {
    invocation.err(`tx web: ${reason(error)}\n`);
    if (error instanceof TypeError) {
      return MALFORMED;
    }
    return 1;
  }
});
