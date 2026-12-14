const url = "https://api.example.com/answer";

const streamed = async (): Promise<string> => {
  const response: FetchStream = await tx.fetch({ url, stream: true });
  let text = `${response.status}`;
  for await (const chunk of response.body) {
    text += chunk.text;
    if (chunk.bytes.length === 0) {
      response.close();
    }
  }
  return text;
};

const whole = async (): Promise<string> => {
  const plain: FetchResponse = await tx.fetch({ url });
  const unstreamed: FetchResponse = await tx.fetch({ url, stream: false });
  return plain.text + unstreamed.text;
};

const either = async (stream: boolean): Promise<string> => {
  const response = await tx.fetch({ url, stream });
  if ("body" in response) {
    response.close();
    return `${response.status}`;
  }
  return response.text;
};

export { either, streamed, whole };
