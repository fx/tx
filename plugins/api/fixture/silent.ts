export const silent: Command = (invocation: Invocation): void => {
  invocation.out(invocation.cwd);
};
