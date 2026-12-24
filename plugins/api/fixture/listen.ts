const everything = async (request: Incoming): Promise<string> => {
  const { host } = request.headers;
  let text = `${request.method} ${request.url} ${host ?? ""}`;
  for await (const chunk of request.body) {
    text += chunk.text + String(chunk.bytes.length);
  }
  return text;
};

const events = async function* (request: Incoming): AsyncGenerator<string | Uint8Array> {
  yield "one";
  const how: "sent" | "left" | undefined = await Promise.race([request.wait(), waited()]);
  if (how !== "left") {
    yield new Uint8Array([1]);
  }
};

const waited = (): Promise<undefined> => tx.sleep(1).then(() => undefined);

const answer = async (request: Incoming): Promise<Answer> => {
  if (request.url === "/events") {
    return { body: events(request), gzip: true };
  }
  if (request.url === "/proxied") {
    const { status, headers, body } = await tx.fetch({ url: "https://example.com", stream: true });
    return { status, headers, body };
  }
  return {
    status: 201,
    headers: { "set-cookie": ["a=1", "b=2"] },
    body: await everything(request),
    gzip: request.method === "GET",
  };
};

const served = async (): Promise<string> => {
  const listener: Listener = await tx.listen({ address: "127.0.0.1:8080", answer });
  const empty: ListenRequest = { address: "[::1]:8080", answer: () => ({}) };
  (await tx.listen(empty)).close();
  await listener.wait();
  return listener.address;
};

export { served };
