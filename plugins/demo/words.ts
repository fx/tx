const count = (_call: Call, text: string): number =>
  text.split(" ").filter((word) => word.length > 0).length;

const greet = (call: Call): string =>
  `words answers ${call.caller.plugin} of marketplace ${call.caller.marketplace}`;

tx.provide({ count, greet });
