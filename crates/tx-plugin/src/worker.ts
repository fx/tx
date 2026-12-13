import { Channel, record, type Scope } from "./channel.ts";
import { capped } from "./describe.ts";
import { intrinsic } from "./intrinsic.ts";
import { lockdown } from "./lockdown.ts";
import { copied } from "./plain.ts";
import { install } from "./prelude.ts";
import { requests } from "./requests.ts";
import { type Configuration, Runner, type Unit } from "./runner.ts";

type Host = ReturnType<typeof install>;

type Settled =
  | { readonly state: "pending" }
  | { readonly state: "fulfilled"; readonly value: unknown }
  | { readonly state: "rejected"; readonly reason: unknown };

const UNFINISHED =
  "the entry module did not finish evaluating: it awaits something that never settles";
const OUTCOME = 3;
const discard = (): undefined => undefined;
const NOTHING = "the plugin offers nothing: its entry module must call tx.mount or tx.command";

const watch = (promise: Promise<unknown>): (() => Settled) => {
  let settled: Settled = { state: "pending" };
  promise.then(
    (value: unknown) => {
      settled = { state: "fulfilled", value };
    },
    (reason: unknown) => {
      settled = { state: "rejected", reason };
    },
  );
  return () => settled;
};

const registered = (channel: Channel, host: Host): boolean => {
  const problem = host.problem();
  if (problem !== undefined) {
    channel.problem("registration", problem);
    return false;
  }
  return true;
};

const deliver = (channel: Channel, host: Host, value: unknown, limit: number): void => {
  const checked = host.copied(value) as { problem: string | undefined; copy: unknown };
  if (checked.problem !== undefined) {
    const problem = capped(checked.problem);
    channel.unlessRejected(() =>
      channel.problem(
        "exception",
        `the plugin returned a value that is not plain data: ${problem}`,
      ),
    );
    return;
  }
  const text: string = intrinsic.stringify(checked.copy) ?? "null";
  const length = host.length(text);
  channel.unlessRejected(() => {
    if (length > limit) {
      channel.problem(
        "exception",
        `the plugin returned more than ${limit} bytes of data, a sixteenth of the memory bound`,
      );
      return;
    }
    channel.send("reply", text);
  });
};

const answer = (channel: Channel, host: Host, settled: () => Settled, limit: number): void => {
  const unhandled = channel.unhandled();
  if (unhandled !== undefined) {
    channel.fail("exception", unhandled.reason);
    return;
  }
  const outcome = settled();
  if (!registered(channel, host)) {
    return;
  }
  if (outcome.state === "pending") {
    channel.send("waiting", "true");
  } else if (outcome.state === "rejected") {
    channel.fail("exception", outcome.reason);
  } else {
    try {
      deliver(channel, host, outcome.value, limit);
    } catch (error) {
      channel.fail("exception", error);
    }
  }
};

type Called = readonly ["screen" | "command", string, readonly unknown[]];

type Request =
  | Called
  | readonly ["requests"]
  | readonly ["settle", number, boolean, unknown?]
  | readonly ["show", boolean];

const acknowledged = (channel: Channel, host: Host): void => {
  const unhandled = channel.unhandled();
  if (unhandled !== undefined) {
    channel.fail("exception", unhandled.reason);
    return;
  }
  if (registered(channel, host)) {
    channel.send("reply", "null");
  }
};

const settle = (channel: Channel, host: Host, request: Request): void => {
  let outcome: unknown;
  if (request.length > OUTCOME) {
    outcome = request[OUTCOME];
  }
  try {
    host.settle(request[1] as number, request[2] as boolean, outcome);
  } catch (error) {
    channel.fail("exception", error);
    return;
  }
  channel.after(() => acknowledged(channel, host));
};

const call = (channel: Channel, host: Host, request: Called, limit: number): void => {
  let settled: () => Settled;
  try {
    const result = host.call(request[0], request[1], request[2]);
    if (result instanceof intrinsic.promise) {
      settled = watch(result);
    } else {
      settled = (): Settled => ({ state: "fulfilled", value: result });
    }
  } catch (error) {
    channel.fail("exception", error);
    return;
  }
  channel.after(() => answer(channel, host, settled, limit));
};

const exchange = (channel: Channel, host: Host, data: unknown, limit: number): void => {
  channel.forget();
  if (typeof data !== "string") {
    channel.problem("exception", "the host sent the plugin a message that is not text");
    return;
  }
  let request: Request;
  try {
    request = intrinsic.parse(data) as Request;
  } catch (error) {
    channel.fail("exception", error);
    return;
  }
  const kind: unknown = intrinsic.read(request, 0);
  if (kind === "requests") {
    const taken = host.taken();
    channel.after(() => channel.send("reply", taken));
  } else if (kind === "settle") {
    settle(channel, host, request);
  } else if (kind === "show") {
    host.show(request[1] as boolean);
    channel.after(() => channel.send("reply", "null"));
  } else {
    call(channel, host, request as Called, limit);
  }
};

const started = (channel: Channel, host: Host, evaluation: () => Settled): void => {
  const unhandled = channel.unhandled();
  if (unhandled !== undefined) {
    channel.fail("exception", unhandled.reason);
    return;
  }
  const outcome = evaluation();
  if (outcome.state === "rejected") {
    channel.fail("exception", outcome.reason);
    return;
  }
  if (outcome.state === "pending") {
    channel.problem("load", UNFINISHED);
    return;
  }
  host.seal();
  if (!registered(channel, host)) {
    return;
  }
  const offered = host.offered();
  if (!(offered.screen || offered.command)) {
    channel.problem("registration", NOTHING);
    return;
  }
  const fields = record<{ screen: unknown; command: unknown }>();
  fields.screen = offered.screen;
  fields.command = offered.command;
  channel.send("started", intrinsic.stringify(fields));
};

export function boot(units: readonly Unit[], settings: string): void {
  const scope = globalThis as unknown as Scope;
  const configuration = intrinsic.parse(settings) as Configuration;
  const runner = new Runner(units, configuration);
  const channel = new Channel(scope, runner);
  let host: Host | undefined;
  channel.receive((data: unknown): void => {
    if (host !== undefined) {
      exchange(channel, host, data, configuration.limit);
    }
  });
  const kept = lockdown();
  if (kept !== undefined) {
    channel.problem("load", `the plugin's worker cannot remove ${kept} before the plugin runs`);
    return;
  }
  const installed = install(configuration.version, copied, requests, discard);
  host = installed;
  let evaluation: () => Settled;
  try {
    evaluation = watch(runner.load(configuration.entry));
  } catch (error) {
    channel.fail("exception", error);
    return;
  }
  channel.after(() => started(channel, installed, evaluation));
}
