const ADDRESS = "127.0.0.1:7358";
const SECOND = 1000;
const TICKS = 10;

const PAGE = `<!doctype html>
<meta charset="utf-8">
<title>tx serve</title>
<h1>Served by a plugin</h1>
<pre id="ticks"></pre>
<script type="module">
  const { body } = await fetch("/ticks");
  const shown = document.querySelector("#ticks");
  for await (const text of body.pipeThrough(new TextDecoderStream())) {
    shown.append(text);
  }
</script>
`;

const ticking = async function* (request: Incoming, tick: number): AsyncGenerator<string> {
  yield `tick ${tick} of ${TICKS}\n`;
  if (tick === TICKS) {
    return;
  }
  const left = await Promise.race([tx.sleep(SECOND), request.wait()]);
  if (left !== "left") {
    yield* ticking(request, tick + 1);
  }
};

const served = (request: Incoming): Answer => {
  if (request.url === "/") {
    return { headers: { "content-type": "text/html" }, body: PAGE };
  }
  if (request.url === "/ticks") {
    return { headers: { "content-type": "text/plain" }, body: ticking(request, 1) };
  }
  return { status: 404, headers: { "content-type": "text/plain" }, body: "not here\n" };
};

tx.command(async (invocation) => {
  const [address = ADDRESS] = invocation.args;
  const listener = await tx.listen({ address, answer: served });
  invocation.out(`open http://${listener.address}/ in a browser; stop with Ctrl-C\n`);
  await listener.wait();
});
