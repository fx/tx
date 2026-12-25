import { page } from "./page.ts";

const refused = (member: string, reason: string): Error =>
  new Error(`tx.${member} is refused: ${reason}`);

const demand = (capability: string): void => {
  if (!page.capabilities.includes(capability)) {
    throw refused(
      capability,
      `the plugin has not declared the ${capability} capability, or it was not approved`,
    );
  }
};

export { demand, refused };
