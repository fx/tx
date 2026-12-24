import { sounds } from "./audio.ts";
import { type Ask, connect } from "./capabilities.ts";
import { Channel, record, type Scope, type Settled, watch } from "./channel.ts";
import { capped } from "./describe.ts";
import { fetching } from "./fetch.ts";
import { intrinsic } from "./intrinsic.ts";
import { invocations } from "./invocation.ts";
import { lockdown } from "./lockdown.ts";
import { carried, copied, stored } from "./plain.ts";
import { install, type Offer, type Offered } from "./prelude.ts";
import { programs } from "./programs.ts";
import { provision } from "./provided.ts";
import { requests } from "./requests.ts";
import { type Configuration, Runner, type Unit } from "./runner.ts";
import { judged, type Verdicts } from "./verdicts.ts";

type Host = ReturnType<typeof install>;

interface State {
  verdicts: Verdicts;
  browsed: boolean;
  readonly resting: Verdicts;
  readonly limit: number;
  evaluation: (() => Settled) | undefined;
}

interface Completed {
  readonly settle: string;
  readonly bytes: Uint8Array | undefined;
}

const UNFINISHED =
  "the entry module did not finish evaluating: it awaits something that never settles";
const OUTCOME = 3;

const asker =
  (channel: Channel, state: State): Ask =>
  (id, kind, json, bytes) => {
    let refused: string | undefined;
    const used = kind === "use" || kind === "reach";
    if (used || kind === "clipboard" || kind === "open" || kind === "browse") {
      refused = judged(state.verdicts, kind, json, state.browsed);
    }
    if (refused === undefined && kind === "browse") {
      state.browsed = true;
    }
    if (refused === undefined && !used && kind !== "opening") {
      channel.request(intrinsic.stringify([id, kind, json]), bytes);
    }
    return refused;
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
  const checked = host.copied(value) as {
    problem: string | undefined;
    copy: unknown;
  };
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

const answer = (channel: Channel, host: Host, outcomeOf: () => Settled, limit: number): void => {
  const unhandled = channel.unhandled();
  if (unhandled !== undefined) {
    channel.fail("exception", unhandled.reason);
    return;
  }
  const outcome = outcomeOf();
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

type Called = readonly [Offer, string, readonly unknown[], Verdicts];

type Request =
  | Called
  | readonly ["requests"]
  | readonly ["settle", number, boolean, unknown?]
  | readonly ["show", boolean];

const acknowledged = (channel: Channel, host: Host, kind: string, payload: string): void => {
  const unhandled = channel.unhandled();
  if (unhandled !== undefined) {
    channel.fail("exception", unhandled.reason);
    return;
  }
  if (registered(channel, host)) {
    channel.send(kind, payload);
  }
};

const complete = (channel: Channel, host: Host, state: State, data: Completed): void => {
  channel.forget();
  try {
    const [id, ok, json] = intrinsic.parse(data.settle) as [number, boolean, string];
    host.complete(id, ok, json, data.bytes);
  } catch (error) {
    channel.fail("exception", error);
    return;
  }
  channel.after(() => {
    if (state.evaluation === undefined) {
      acknowledged(channel, host, "settled", "true");
    } else {
      started(channel, host, state);
    }
  });
};

const isCompleted = (data: unknown): data is Completed =>
  typeof data === "object" && data !== null && typeof intrinsic.read(data, "settle") === "string";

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
  channel.after(() => acknowledged(channel, host, "reply", "null"));
};

const call = (channel: Channel, host: Host, state: State, request: Called): void => {
  let settled: () => Settled;
  try {
    state.verdicts = request[3];
    state.browsed = request[3].browsed;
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
  channel.after(() => {
    answer(channel, host, settled, state.limit);
    state.verdicts = state.resting;
    state.browsed = false;
  });
};

const exchange = (channel: Channel, host: Host, state: State, data: unknown): void => {
  state.verdicts = state.resting;
  state.browsed = false;
  if (isCompleted(data)) {
    complete(channel, host, state, data);
    return;
  }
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
    call(channel, host, state, request as Called);
  }
};

function started(channel: Channel, host: Host, state: State): void {
  const unhandled = channel.unhandled();
  if (unhandled !== undefined) {
    channel.fail("exception", unhandled.reason);
    return;
  }
  const outcome = state.evaluation?.() ?? { state: "pending" };
  if (outcome.state === "pending" && host.waiting()) {
    channel.send("loading", "true");
    return;
  }
  if (outcome.state === "pending" && host.refuse()) {
    channel.after(() => started(channel, host, state));
    return;
  }
  state.evaluation = undefined;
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
  const fields = record<Record<keyof Offered, unknown>>();
  fields.screen = offered.screen;
  fields.command = offered.command;
  fields.provider = offered.provider;
  fields.stopping = offered.stopping;
  channel.send("started", intrinsic.stringify(fields));
}

export function boot(units: readonly Unit[], settings: string): void {
  const scope = globalThis as unknown as Scope;
  const configuration = intrinsic.parse(settings) as Configuration;
  const runner = new Runner(units, configuration);
  const channel = new Channel(scope, runner);
  let host: Host | undefined;
  const state: State = {
    verdicts: configuration.verdicts as Verdicts,
    browsed: false,
    resting: configuration.verdicts as Verdicts,
    limit: configuration.limit,
    evaluation: undefined,
  };
  channel.receive((data: unknown): void => {
    if (host !== undefined) {
      exchange(channel, host, state, data);
    }
  });
  const kept = lockdown();
  if (kept !== undefined) {
    channel.problem("load", `the plugin's worker cannot remove ${kept} before the plugin runs`);
    return;
  }
  const installed = install(configuration.version, copied, {
    ask: requests,
    connection: connect(asker(channel, state), stored, { fetching, programs, sounds }),
    emit: (): undefined => undefined,
    provision: provision(carried),
    invocations: invocations(),
  });
  host = installed;
  channel.ready((): void => {
    try {
      state.evaluation = watch(runner.load(configuration.entry));
    } catch (error) {
      channel.fail("exception", error);
      return;
    }
    channel.after(() => started(channel, installed, state));
  });
}
