const answer = async (): Promise<string> => {
  const response = await tx.fetch({ url: "https://api.example.com/answer", stream: true });
  return response.text;
};

export { answer };
