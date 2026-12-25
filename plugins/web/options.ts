const ADDRESS = "127.0.0.1:7350";
const NAME = /^\w[\w-]*(?:\.\w[\w-]*)*$/u;

const USAGE = `usage: tx web [--listen <ip:port>] [--host <name>]...
       tx web credential set <origin> [--header <name>]
       tx web credential list
       tx web credential remove <origin>
       tx web hook set
       tx web hook remove
       tx web types [<plugin>]`;

interface Options {
  readonly address: string;
  readonly hosts: readonly string[];
}

const parsed = (args: readonly string[]): Options | { readonly problem: string } => {
  const hosts: string[] = [];
  let address: string | undefined;
  const rest = [...args];
  while (rest.length > 0) {
    const [option = "", value] = rest.splice(0, 2);
    if (option !== "--listen" && option !== "--host") {
      return { problem: `unknown argument ${option}` };
    }
    if (value === undefined) {
      return { problem: `${option} needs a value` };
    }
    if (option === "--listen") {
      if (address !== undefined) {
        return { problem: "--listen is given twice" };
      }
      address = value;
    } else if (NAME.test(value)) {
      hosts.push(value.toLowerCase());
    } else {
      return { problem: `--host needs a name with no scheme, port or path, not ${value}` };
    }
  }
  return { address: address ?? ADDRESS, hosts };
};

export { parsed, USAGE };
