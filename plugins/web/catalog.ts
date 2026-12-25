import { STATUS } from "./answers.ts";
import { type Installed, type Plugin, revision, sound, state } from "./installed.ts";
import type { Entry, Face } from "./shell/wire.ts";

const RESERVED = /[%?#\\\t\n\r]/gu;

const address = ({ marketplace }: Plugin, path: string): string =>
  `/-/m/${marketplace.name}/${revision(marketplace)}/${path.replace(RESERVED, encodeURIComponent)}`;

const served = (installed: Installed, plugin: Plugin): Face | undefined => {
  if (state(installed, plugin.name).status !== STATUS.served) {
    return undefined;
  }
  return {
    module: address(plugin, plugin.module),
    styles: plugin.styles.map((path) => address(plugin, path)),
  };
};

const catalog = (installed: Installed): readonly Entry[] =>
  sound(installed).map((plugin) => {
    const face = served(installed, plugin);
    return {
      name: plugin.name,
      marketplace: plugin.marketplace.name,
      ...(plugin.description !== undefined && { description: plugin.description }),
      entry: plugin.entry !== "",
      home: plugin.home,
      ...(face !== undefined && { face }),
    };
  });

export { address, catalog, served };
