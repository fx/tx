const answer = async (stream: boolean): Promise<string> => {
  const response = await tx.fetch({ url: "https://api.example.com/answer", stream });
  return response.text;
};

export { answer };
